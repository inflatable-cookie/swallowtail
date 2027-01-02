use crate::child::StdinCoordinator;
use crate::output::{OutputState, failure};
use crate::process_reader::{ReaderControl, reader_panicked_failure};
use std::process::{Child, ExitStatus};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};
use swallowtail_runtime::ProcessExit;

use super::{ExitState, GroupOwner, terminate_process_tree};

/// Bound for joining the output reader threads after the child exits.
pub(crate) const READER_JOIN_BOUND: Duration = Duration::from_secs(2);
/// Grace period between a close-stdin request and process-tree termination.
pub(crate) const GRACEFUL_STOP_BOUND: Duration = Duration::from_secs(1);
/// Poll-interval for bounded reader joins.
const JOIN_POLL_INTERVAL: Duration = Duration::from_millis(10);
/// Bound for noticing selected-owner exit even while the root is idle.
#[cfg(target_os = "macos")]
const OWNER_POLL_INTERVAL: Duration = Duration::from_millis(50);
/// Consecutive failed kill attempts before a requested force stop is
/// reported as failed.
const MAX_FORCE_KILL_ATTEMPTS: u32 = 100;

/// Commands sent from a process handle to its supervisor.
pub(crate) enum ChildCommand {
    RequestStop,
    ForceStop,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    RootExited(bool),
}

/// Reader tasks and their shared cancellation control.
pub(crate) struct ReaderSupervision {
    pub(crate) stdout: thread::JoinHandle<()>,
    pub(crate) stderr: thread::JoinHandle<()>,
    pub(crate) control: Arc<ReaderControl>,
}

/// Outcome of joining one output reader thread under a bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum JoinOutcome {
    Completed,
    TimedOut,
    Panicked,
}

/// Joins one output reader thread, cancelling it if the bound elapses.
#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn join_with_bound(
    handle: thread::JoinHandle<()>,
    control: &ReaderControl,
    bound: Duration,
) -> JoinOutcome {
    let deadline = Instant::now()
        .checked_add(bound)
        .expect("reader join deadline is representable");
    loop {
        if handle.is_finished() {
            return match handle.join() {
                Ok(()) => JoinOutcome::Completed,
                Err(_) => JoinOutcome::Panicked,
            };
        }
        let now = Instant::now();
        if now >= deadline {
            control.cancel();
            return match handle.join() {
                Ok(()) => JoinOutcome::TimedOut,
                Err(_) => JoinOutcome::Panicked,
            };
        }
        thread::sleep((deadline - now).min(JOIN_POLL_INTERVAL));
    }
}

pub(crate) fn supervise_child(
    process: (&mut Child, &mut Option<GroupOwner>),
    commands: (
        Receiver<ChildCommand>,
        std::sync::mpsc::Sender<ChildCommand>,
    ),
    readers: ReaderSupervision,
    stdin: &StdinCoordinator,
    output: &OutputState,
    exit: &ExitState,
    #[cfg(unix)] store: Option<crate::durable_store::StoreCustody>,
) {
    let (child, group_owner) = process;
    let (commands, event_sender) = commands;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = event_sender;
    let ReaderSupervision {
        stdout: stdout_reader,
        stderr: stderr_reader,
        control: reader_control,
    } = readers;
    let root_process_id = child.id();
    // Observe exit without reaping: on Linux the zombie pins the group identity
    // until cleanup has signalled the group and the root is joined.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let exit_notifier = thread::Builder::new()
        .name("swallowtail-exit".to_owned())
        .spawn(move || {
            use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
            let observed = i32::try_from(root_process_id)
                .ok()
                .and_then(Pid::from_raw)
                .is_some_and(|pid| {
                    loop {
                        match waitid(
                            WaitId::Pid(pid),
                            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
                        ) {
                            Ok(Some(_)) => break true,
                            Err(rustix::io::Errno::INTR) => continue,
                            _ => break false,
                        }
                    }
                });
            let _ = event_sender.send(ChildCommand::RootExited(observed));
        });
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let exit_notifier = match exit_notifier {
        Ok(handle) => handle,
        Err(_) => {
            let _ = super::cleanup_owned_process(child, group_owner);
            #[cfg(unix)]
            if let Some(store) = store {
                let _ = store.release_after_wait(child);
            }
            reader_control.cancel();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            output.fail_supervision();
            let pending = stdin
                .shutdown_and_join_bounded(READER_JOIN_BOUND)
                .err()
                .and_then(|(_, handle)| handle);
            exit.complete(Err(failure(
                "swallowtail.local_process.wait_failed",
                "Local process exit could not be observed",
            )));
            if let Some(handle) = pending {
                let _ = handle.join();
            }
            return;
        }
    };
    let mut graceful_requested = false;
    let mut graceful_signal_sent = false;
    let mut graceful_deadline: Option<Instant> = None;
    let mut force_deadline: Option<Instant> = None;
    let mut force_seen = false;
    let mut force_signal_sent = false;
    let mut failed_kills = 0_u32;
    let mut tree_error = None;
    let mut graceful_tree_termination_succeeded = false;
    #[cfg(target_os = "macos")]
    let parent_aware = group_owner
        .as_ref()
        .is_some_and(GroupOwner::is_parent_aware);
    let status = loop {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let retry_deadline = (force_seen && !force_signal_sent && failed_kills > 0)
            .then(|| Instant::now() + Duration::from_millis(10));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let command_deadline = retry_deadline.or_else(|| {
            graceful_deadline
                .filter(|_| !graceful_signal_sent)
                .or(force_deadline.filter(|_| !force_seen))
        });
        #[cfg(target_os = "macos")]
        let command_deadline = if parent_aware && !force_signal_sent {
            let poll = Instant::now() + OWNER_POLL_INTERVAL;
            Some(command_deadline.map_or(poll, |deadline| deadline.min(poll)))
        } else {
            command_deadline
        };
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let command = match command_deadline {
            Some(deadline) => {
                commands.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => commands
                .recv()
                .map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected),
        };
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let command = commands.recv_timeout(Duration::from_millis(10));
        match command {
            Ok(ChildCommand::RequestStop) => {
                if !graceful_requested {
                    graceful_requested = true;
                    graceful_deadline = Instant::now().checked_add(GRACEFUL_STOP_BOUND);
                }
            }
            Ok(ChildCommand::ForceStop) => force_seen = true,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            Ok(ChildCommand::RootExited(observed)) => {
                if !observed {
                    break Err(failure(
                        "swallowtail.local_process.wait_failed",
                        "Local process exit could not be observed",
                    ));
                }
                // Group cleanup must precede the reaping wait below.
                break Ok(());
            }
            Err(_) => {}
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        match child.try_wait() {
            Ok(Some(_status)) => break Ok(()),
            Ok(None) => {}
            Err(_) => {
                break Err(failure(
                    "swallowtail.local_process.wait_failed",
                    "Local process exit could not be observed",
                ));
            }
        }
        #[cfg(target_os = "macos")]
        if !force_signal_sent
            && group_owner
                .as_ref()
                .is_some_and(GroupOwner::unexpected_exit)
        {
            tree_error.get_or_insert_with(super::owner_lost);
            force_seen = true;
        }
        if graceful_requested
            && !graceful_signal_sent
            && graceful_deadline.is_some_and(|deadline| Instant::now() >= deadline)
        {
            graceful_signal_sent = true;
            force_deadline = Instant::now().checked_add(GRACEFUL_STOP_BOUND);
            match terminate_process_tree(group_owner.as_ref(), root_process_id, false) {
                Ok(()) => graceful_tree_termination_succeeded = true,
                Err(error) => {
                    tree_error.get_or_insert(error);
                    force_seen = true;
                    let _ = child.kill();
                }
            }
        } else if graceful_signal_sent
            && !force_seen
            && force_deadline.is_some_and(|deadline| Instant::now() >= deadline)
        {
            force_seen = true;
        }
        if force_seen && !force_signal_sent {
            match terminate_process_tree(group_owner.as_ref(), root_process_id, true) {
                Ok(()) => {
                    failed_kills = 0;
                    force_signal_sent = true;
                    #[cfg(target_os = "macos")]
                    if parent_aware {
                        let _ = child.kill();
                    }
                }
                Err(error) => {
                    tree_error.get_or_insert(error);
                    failed_kills = failed_kills.saturating_add(1);
                    let _ = child.kill();
                    if failed_kills >= MAX_FORCE_KILL_ATTEMPTS {
                        break Err(failure(
                            "swallowtail.local_process.force_stop_failed",
                            "Local process could not be force-stopped",
                        ));
                    }
                }
            }
        }
    };

    // The group remains anchored by the unreaped root on Linux and by the
    // separate owner elsewhere. Clean up before releasing either identity.
    #[cfg(target_os = "macos")]
    if !force_signal_sent
        && group_owner
            .as_ref()
            .is_some_and(GroupOwner::unexpected_exit)
    {
        tree_error.get_or_insert_with(super::owner_lost);
    }
    if (cfg!(target_os = "linux") || group_owner.is_some())
        && !force_signal_sent
        && let Err(error) = terminate_process_tree(group_owner.as_ref(), root_process_id, true)
        && !graceful_tree_termination_succeeded
    {
        tree_error.get_or_insert(error);
    }
    if status.is_err() {
        let _ = child.kill();
        if child.wait().is_err() {
            tree_error.get_or_insert(failure(
                "swallowtail.local_process.wait_failed",
                "Local process exit could not be observed",
            ));
        }
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let _ = exit_notifier.join();
    let status = status.and_then(|()| {
        child.wait().map_err(|_| {
            failure(
                "swallowtail.local_process.wait_failed",
                "Local process exit could not be observed",
            )
        })
    });
    if let Some(mut owner) = group_owner.take() {
        if tree_error.is_some() {
            let _ = owner.kill();
        }
        if owner.wait().is_err() {
            tree_error.get_or_insert(failure(
                "swallowtail.local_process.tree_join_failed",
                "Local process tree owner could not be joined",
            ));
        }
    }

    let stdout_outcome = join_with_bound(stdout_reader, &reader_control, READER_JOIN_BOUND);
    let stderr_outcome = join_with_bound(stderr_reader, &reader_control, READER_JOIN_BOUND);
    let reader_error = if matches!(stdout_outcome, JoinOutcome::Panicked)
        || matches!(stderr_outcome, JoinOutcome::Panicked)
    {
        Some(reader_panicked_failure())
    } else if matches!(stdout_outcome, JoinOutcome::TimedOut)
        || matches!(stderr_outcome, JoinOutcome::TimedOut)
    {
        Some(failure(
            "swallowtail.local_process.reader_join_failed",
            "Local process output readers could not be joined",
        ))
    } else {
        None
    };
    if reader_error.is_some() {
        output.fail_supervision();
    } else {
        output.complete_supervision();
    }

    let (stdin_error, pending_stdin_actor) =
        match stdin.shutdown_and_join_bounded(READER_JOIN_BOUND) {
            Ok(()) => (None, None),
            Err((error, pending)) => (Some(error), pending),
        };

    let cleanup_error = tree_error.or(reader_error).or(stdin_error);
    #[cfg(unix)]
    let cleanup_error = {
        let release_error = store.and_then(|store| store.release_after_wait(child).err());
        cleanup_error.or(release_error)
    };
    exit.complete(match cleanup_error {
        Some(error) => Err(error),
        None => status.map(exit_record),
    });

    // If a blocking stdin actor outlived READER_JOIN_BOUND, the supervisor
    // keeps ownership of its JoinHandle after publishing the bounded failure
    // and joins it once the writer eventually unblocks.
    if let Some(handle) = pending_stdin_actor {
        let _ = handle.join();
    }
}

/// Records the root exit as root-only evidence.
///
/// The local host proves descendant *enrollment* and *termination*: every
/// descendant is spawned into the owned process group, and cleanup signals
/// that group while its identity remains anchored. Neither proves the group
/// is *empty* afterwards, and this host does not claim it.
///
/// On platforms with a separate group owner, that owner is itself a member,
/// so a group-directed liveness probe cannot distinguish an empty group from a
/// surviving member. Reaping the anchor before probing releases the identity,
/// allowing its numeric process group to be reused.
///
/// Card 059 asked whether the operator-authorized `unsafe`/dependency boundary
/// lets this host observe emptiness soundly. The candidate primitives were
/// falsified natively (see the `attestation` integration tests); each is
/// insufficient:
///
/// - an inherited liveness descriptor installed through `CommandExt::pre_exec`
///   reaches end-of-file when a live descendant closes or does not inherit it,
///   so its EOF is not tree emptiness;
/// - process-group enumeration through `sysctl` or a procfs walk cannot see a
///   `setsid` descendant that has left the owned group, and observing the group
///   empty would require probing a released, reusable group number;
/// - an ancestry walk loses a descendant that is reparented to `launchd` after
///   its intermediate parent exits, because macOS has no child-subreaper.
///
/// No sound owned-tree observation was found and validated within the current
/// ordinary host-local authority (`forbid(unsafe_code)`, no privileged
/// capability, no system extension). A sound one would require a kernel-enforced
/// owned-tree container with exclusive host ownership and denied migration, such
/// as a PID namespace or a delegated cgroup v2 subtree the provider cannot write
/// itself out of; entitlement or system-extension facilities are outside this
/// bounded lane, not proved nonexistent. This host therefore keeps reporting
/// [`ProcessTreeCompletion::RootOnly`] on every platform, including exits where
/// termination succeeded, rather than publishing a best-effort tree claim.
///
/// [`ProcessTreeCompletion::RootOnly`]: swallowtail_runtime::ProcessTreeCompletion::RootOnly
fn exit_record(status: ExitStatus) -> ProcessExit {
    ProcessExit::new(status.success(), status.code())
}
