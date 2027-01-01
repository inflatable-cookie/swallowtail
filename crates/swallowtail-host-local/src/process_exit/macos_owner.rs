//! The Darwin group anchor has its own descriptor allowlist.

use nix::errno::Errno;
use nix::spawn::{PosixSpawnAttr, PosixSpawnFileActions, PosixSpawnFlags, posix_spawn};
use nix::sys::signal::{SigSet, Signal, kill};
use nix::sys::wait::{WaitStatus, waitpid};
use nix::unistd::Pid;
use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd as _;

/// The unreaped private child whose PID also names the owned process group.
pub(crate) struct GroupOwner(Pid);

impl GroupOwner {
    pub(crate) fn spawn() -> io::Result<Self> {
        let mut attributes = PosixSpawnAttr::init()?;
        let mut defaults = SigSet::empty();
        defaults.add(Signal::SIGPIPE);
        attributes.set_sigdefault(&defaults)?;
        attributes.set_pgroup(Pid::from_raw(0))?;
        // Darwin preserves only descriptors explicitly named by file actions.
        // This runs in the child at spawn and cannot race concurrent opens in
        // the parent or change what an approved payload inherits.
        let close_by_default =
            PosixSpawnFlags::from_bits_retain(nix::libc::POSIX_SPAWN_CLOEXEC_DEFAULT);
        attributes.set_flags(
            close_by_default
                | PosixSpawnFlags::POSIX_SPAWN_SETPGROUP
                | PosixSpawnFlags::POSIX_SPAWN_SETSIGDEF,
        )?;

        let null = File::options().read(true).write(true).open("/dev/null")?;
        let mut file_actions = PosixSpawnFileActions::init()?;
        for fd in [0, 1, 2] {
            file_actions.add_dup2(null.as_raw_fd(), fd)?;
        }
        let environment: [&CStr; 0] = [];
        let program = c"/bin/sleep";
        let child = posix_spawn(
            program,
            &file_actions,
            &attributes,
            &[program, c"86400"],
            &environment,
        )?;
        Ok(Self(child))
    }

    pub(crate) fn group_id(&self) -> i32 {
        self.0.as_raw()
    }

    pub(crate) fn kill(&mut self) -> nix::Result<()> {
        kill(self.0, Signal::SIGKILL)
    }

    pub(crate) fn wait(self) -> nix::Result<()> {
        loop {
            match waitpid(self.0, None) {
                Ok(WaitStatus::Exited(..) | WaitStatus::Signaled(..)) => return Ok(()),
                Ok(_) | Err(Errno::EINTR) => {}
                Err(error) => return Err(error),
            }
        }
    }
}
