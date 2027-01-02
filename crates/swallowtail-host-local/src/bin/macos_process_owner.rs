//! Bundled process-group owner for an explicitly opted-in macOS local host.

#[cfg(target_os = "macos")]
#[path = "../process_exit/macos_owner/protocol.rs"]
mod protocol;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::{Pid, getpgrp, getpid};

    if getpgrp() != getpid() || watch_parent().is_err() {
        return std::process::ExitCode::FAILURE;
    }
    // Zero names this process's own group in the kernel. The owner stays in
    // the group for its entire life and never accepts a signal target.
    let _ = killpg(Pid::from_raw(0), Signal::SIGKILL);
    std::process::ExitCode::FAILURE
}

#[cfg(target_os = "macos")]
fn watch_parent() -> Result<(), Box<dyn std::error::Error>> {
    use nix::errno::Errno;
    use nix::sys::event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue};
    use nix::unistd::getppid;
    use std::io::{self, Write};

    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() != Some(std::ffi::OsStr::new(protocol::MODE)) {
        return Err("invalid owner protocol".into());
    }
    let expected_parent = arguments
        .next()
        .and_then(|pid| pid.to_str()?.parse::<i32>().ok())
        .filter(|pid| *pid > 1)
        .ok_or("invalid parent identity")?;
    if arguments.next().is_some() || getppid().as_raw() != expected_parent {
        return Err("owner lost its parent before registration".into());
    }
    let event = KEvent::new(
        usize::try_from(expected_parent)?,
        EventFilter::EVFILT_PROC,
        EvFlags::EV_ADD | EvFlags::EV_ONESHOT,
        FilterFlag::NOTE_EXIT,
        0,
        0,
    );
    let queue = Kqueue::new()?;
    queue.kevent(&[event], &mut [], None)?;
    // Registration resolves the live process in the kernel. Recheck the
    // actual relationship in case exit/reparenting raced that lookup.
    if getppid().as_raw() != expected_parent {
        return Err("owner lost its parent during registration".into());
    }
    io::stdout().lock().write_all(&[protocol::READY])?;
    io::stdout().lock().flush()?;

    // NOTE_EXIT arrives after the parent's launch threads are gone. The
    // enrolled payload has already joined via synchronous posix_spawn, even
    // if the parent died before receiving the new child's PID.
    let mut events = [event];
    loop {
        match queue.kevent(&[], &mut events, None) {
            Err(Errno::EINTR) => continue,
            Ok(1)
                if events[0].ident() == event.ident()
                    && events[0].fflags().contains(FilterFlag::NOTE_EXIT)
                    && !events[0].flags().contains(EvFlags::EV_ERROR) =>
            {
                return Ok(());
            }
            _ => return Err("parent exit notification failed".into()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
