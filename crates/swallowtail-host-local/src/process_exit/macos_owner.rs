//! Darwin group anchors and the host side of the parent-aware handshake.

mod protocol;

use crate::LocalTrustedRuntime;
use crate::output::failure;
use nix::errno::Errno;
use nix::spawn::{PosixSpawnAttr, PosixSpawnFileActions, PosixSpawnFlags, posix_spawn};
use nix::sys::signal::{SigSet, Signal, kill, killpg};
use nix::sys::wait::{WaitStatus, waitpid};
use nix::unistd::{Pid, getpid};
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read};
use std::net::Shutdown;
use std::os::fd::{AsRawFd as _, RawFd};
use std::os::unix::fs::{FileExt as _, MetadataExt as _};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
use swallowtail_runtime::{CleanupOutcome, RuntimeFailure};

const READY_BOUND: Duration = Duration::from_secs(2);

/// The private child whose unreaped PID also reserves the group identity.
pub(crate) struct GroupOwner {
    pid: Pid,
    parent_aware: bool,
}

impl GroupOwner {
    pub(crate) fn spawn() -> io::Result<Self> {
        let program = c"/bin/sleep";
        spawn_owner(program, &[program, c"86400"], None)
    }

    pub(crate) fn spawn_parent_aware(
        approval: &LocalTrustedRuntime,
    ) -> Result<Self, RuntimeFailure> {
        let (mut ready, sender) = UnixStream::pair().map_err(|_| owner_spawn_failed())?;
        ready
            .shutdown(Shutdown::Write)
            .map_err(|_| owner_spawn_failed())?;
        let out = rustix::io::fcntl_dupfd_cloexec(sender, 3).map_err(|_| owner_spawn_failed())?;
        let owner = {
            let held = approval
                .acquire_custody()
                .map_err(|_| owner_not_approved())?;
            let metadata = held.metadata().map_err(|_| owner_not_approved())?;
            if metadata.mode() & 0o6000 != 0 {
                return Err(owner_not_approved());
            }
            let mut magic = [0; 4];
            held.read_exact_at(&mut magic, 0)
                .map_err(|_| owner_not_approved())?;
            // Only launch a native image. In particular, the kernel must not
            // invoke a script interpreter as an implicit second executable.
            if !matches!(
                u32::from_be_bytes(magic),
                0xfeed_facf | 0xcffa_edfe | 0xcafe_babe | 0xbeba_feca | 0xcafe_babf | 0xbfba_feca
            ) {
                return Err(owner_not_approved());
            }
            let program = CString::new(approval.executable_path().as_os_str().as_encoded_bytes())
                .map_err(|_| owner_spawn_failed())?;
            let mode = CString::new(protocol::MODE).map_err(|_| owner_spawn_failed())?;
            let parent = CString::new(getpid().to_string()).map_err(|_| owner_spawn_failed())?;
            spawn_owner(&program, &[&program, &mode, &parent], Some(out.as_raw_fd()))
                .map_err(|_| owner_spawn_failed())?
        };
        drop(out);

        let ready_result = read_ready(&mut ready);
        let _ = ready.shutdown(Shutdown::Both);
        if ready_result.is_err() || owner.unexpected_exit() {
            return Err(failure(
                "swallowtail.local_process.tree_owner_not_ready",
                "Local process tree owner did not become ready",
            )
            .with_cleanup(owner.discard()));
        }
        Ok(owner)
    }

    pub(crate) fn group_id(&self) -> i32 {
        self.pid.as_raw()
    }

    pub(crate) fn is_parent_aware(&self) -> bool {
        self.parent_aware
    }

    pub(crate) fn unexpected_exit(&self) -> bool {
        self.parent_aware && !matches!(self.observe_exit(), Ok(false))
    }

    fn observe_exit(&self) -> nix::Result<bool> {
        use rustix::process::{WaitId, WaitIdOptions, waitid};

        let pid = rustix::process::Pid::from_raw(self.group_id()).ok_or(Errno::EINVAL)?;
        loop {
            match waitid(
                WaitId::Pid(pid),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG,
            ) {
                Ok(status) => return Ok(status.is_some()),
                Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(Errno::from_raw(error.raw_os_error())),
            }
        }
    }

    pub(crate) fn signal_group(&self, signal: Signal) -> nix::Result<()> {
        if self.parent_aware {
            // Even a dead owner reserves this number as long as it is still
            // our unreaped child. A failed observation grants no signal target.
            self.observe_exit()?;
        }
        killpg(self.pid, signal)
    }

    pub(crate) fn kill(&mut self) -> nix::Result<()> {
        if self.parent_aware && self.observe_exit()? {
            return Ok(());
        }
        kill(self.pid, Signal::SIGKILL)
    }

    pub(crate) fn discard(mut self) -> CleanupOutcome {
        let _ = self.kill();
        match self.wait() {
            Ok(()) => CleanupOutcome::Clean,
            Err(_) => CleanupOutcome::Failed(
                failure(
                    "swallowtail.local_process.tree_join_failed",
                    "Local process tree owner could not be joined",
                )
                .diagnostic()
                .clone(),
            ),
        }
    }

    pub(crate) fn wait(self) -> nix::Result<()> {
        loop {
            match waitpid(self.pid, None) {
                Ok(WaitStatus::Exited(..) | WaitStatus::Signaled(..)) => return Ok(()),
                Ok(_) | Err(Errno::EINTR) => {}
                Err(error) => return Err(error),
            }
        }
    }
}

fn read_ready(socket: &mut UnixStream) -> io::Result<()> {
    let deadline = Instant::now() + READY_BOUND;
    let mut byte = [0];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        socket.set_read_timeout(Some(remaining))?;
        match socket.read(&mut byte) {
            Ok(1) if byte[0] == protocol::READY => return Ok(()),
            Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

fn owner_spawn_failed() -> RuntimeFailure {
    failure(
        "swallowtail.local_process.tree_owner_spawn_failed",
        "Local process tree owner could not be started",
    )
}

fn owner_not_approved() -> RuntimeFailure {
    failure(
        "swallowtail.local_process.tree_owner_not_approved",
        "Local process tree owner custody could not be verified",
    )
}

fn spawn_owner(
    program: &CStr,
    arguments: &[&CStr],
    readiness: Option<RawFd>,
) -> io::Result<GroupOwner> {
    let mut attributes = PosixSpawnAttr::init()?;
    let mut defaults = SigSet::empty();
    defaults.add(Signal::SIGPIPE);
    attributes.set_sigdefault(&defaults)?;
    attributes.set_pgroup(Pid::from_raw(0))?;
    // The child descriptor allowlist cannot race concurrent parent opens.
    let close_by_default =
        PosixSpawnFlags::from_bits_retain(nix::libc::POSIX_SPAWN_CLOEXEC_DEFAULT);
    let mut flags = close_by_default
        | PosixSpawnFlags::POSIX_SPAWN_SETPGROUP
        | PosixSpawnFlags::POSIX_SPAWN_SETSIGDEF;
    if readiness.is_some() {
        // A graceful stop and the SIGHUP sent to an orphaned group with
        // stopped members both apply to the payload. Keep the observer alive
        // through either signal so it can still clean up.
        let mut blocked = SigSet::empty();
        blocked.add(Signal::SIGTERM);
        blocked.add(Signal::SIGHUP);
        attributes.set_sigmask(&blocked)?;
        flags |= PosixSpawnFlags::POSIX_SPAWN_SETSIGMASK;
    }
    attributes.set_flags(flags)?;

    let null = File::options().read(true).write(true).open("/dev/null")?;
    let mut file_actions = PosixSpawnFileActions::init()?;
    // Map stdout last in case opening /dev/null obtained descriptor 1.
    for (source, target) in [
        (null.as_raw_fd(), 0),
        (null.as_raw_fd(), 2),
        (readiness.unwrap_or(null.as_raw_fd()), 1),
    ] {
        file_actions.add_dup2(source, target)?;
    }
    let environment: [&CStr; 0] = [];
    let pid = posix_spawn(program, &file_actions, &attributes, arguments, &environment)?;
    Ok(GroupOwner {
        pid,
        parent_aware: readiness.is_some(),
    })
}
