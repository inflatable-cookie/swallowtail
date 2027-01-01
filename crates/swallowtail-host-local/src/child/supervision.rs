use super::{LocalProcessHandle, LocalProcessParts, SharedChild, StdinCoordinator};
use crate::limits::LocalProcessLimits;
use crate::output::{OutputState, failure};
use crate::process_exit::{ExitState, ReaderSupervision, cleanup_owned_process, supervise_child};
use crate::process_reader::{ReaderControl, reader_panicked_failure, spawn_reader};
use std::io;
use std::process::Child;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{CleanupOutcome, ProcessOutputStream, RuntimeFailure};

impl LocalProcessHandle {
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(crate) fn supervise(
        process: LocalProcessParts,
        limits: LocalProcessLimits,
    ) -> Result<Self, RuntimeFailure> {
        let LocalProcessParts {
            mut child,
            mut group_owner,
            #[cfg(unix)]
            store,
            stdin,
            stdout,
            stderr,
        } = process;
        let output = Arc::new(OutputState::default());
        let reader_control = Arc::new(ReaderControl::default());
        let stdout_reader = start_task("swallowtail-stdout", |name| {
            spawn_reader(
                name,
                stdout,
                limits.stdout_bytes(),
                ProcessOutputStream::Stdout,
                Arc::clone(&output),
                Arc::clone(&reader_control),
            )
        });
        let stderr_reader = start_task("swallowtail-stderr", |name| {
            spawn_reader(
                name,
                stderr,
                limits.stderr_bytes(),
                ProcessOutputStream::Stderr,
                Arc::clone(&output),
                Arc::clone(&reader_control),
            )
        });
        let (stdout_reader, stderr_reader) = match (stdout_reader, stderr_reader) {
            (Ok(stdout_reader), Ok(stderr_reader)) => (stdout_reader, stderr_reader),
            (stdout_reader, stderr_reader) => {
                let cleanup = rollback_startup(
                    &mut child,
                    &mut group_owner,
                    &reader_control,
                    [stdout_reader.ok(), stderr_reader.ok()],
                );
                #[cfg(unix)]
                let cleanup = release_rolled_back_store(store, &mut child, cleanup);
                return Err(failure(
                    "swallowtail.local_process.reader_start_failed",
                    "Local process output supervision could not start",
                )
                .with_cleanup(cleanup));
            }
        };

        let stdin_coordinator = StdinCoordinator::new(stdin, limits.stdin_bytes());
        let exit = Arc::new(ExitState::default());
        let (commands, command_receiver) = mpsc::channel();
        let supervisor_exit = Arc::clone(&exit);
        let supervisor_output = Arc::clone(&output);
        let supervisor_stdin = Arc::clone(&stdin_coordinator);
        let supervision_slot = Arc::new(Mutex::new(Some((
            child,
            group_owner,
            ReaderSupervision {
                stdout: stdout_reader,
                stderr: stderr_reader,
                control: Arc::clone(&reader_control),
            },
            #[cfg(unix)]
            store,
        ))));
        let supervisor_parts = Arc::clone(&supervision_slot);
        let event_sender = commands.clone();
        let supervisor = start_task("swallowtail-process", |name| {
            thread::Builder::new().name(name.to_owned()).spawn(move || {
                let parts = supervisor_parts
                    .lock_unpoisoned()
                    .take()
                    .expect("local process supervision parts must be present");
                #[cfg(unix)]
                let (mut child, mut group_owner, readers, store) = parts;
                #[cfg(not(unix))]
                let (mut child, mut group_owner, readers) = parts;
                supervise_child(
                    (&mut child, &mut group_owner),
                    (command_receiver, event_sender),
                    readers,
                    &supervisor_stdin,
                    &supervisor_output,
                    &supervisor_exit,
                    #[cfg(unix)]
                    store,
                );
            })
        });
        if supervisor.is_err() {
            stdin_coordinator.shutdown_and_join();
            let parts = supervision_slot
                .lock_unpoisoned()
                .take()
                .expect("failed thread spawn leaves local process supervision parts in the slot");
            #[cfg(unix)]
            let (mut child, mut group_owner, readers, store) = parts;
            #[cfg(not(unix))]
            let (mut child, mut group_owner, readers) = parts;
            let cleanup = rollback_startup(
                &mut child,
                &mut group_owner,
                &readers.control,
                [Some(readers.stdout), Some(readers.stderr)],
            );
            #[cfg(unix)]
            let cleanup = release_rolled_back_store(store, &mut child, cleanup);
            return Err(failure(
                "swallowtail.local_process.supervisor_start_failed",
                "Local process supervision could not start",
            )
            .with_cleanup(cleanup));
        }

        Ok(Self {
            shared: Arc::new(SharedChild {
                stdin: stdin_coordinator,
                output,
                exit,
                commands,
                stop_requested: AtomicBool::new(false),
                force_requested: AtomicBool::new(false),
            }),
        })
    }
}

#[cfg(unix)]
fn release_rolled_back_store(
    store: Option<crate::durable_store::StoreCustody>,
    child: &mut Child,
    cleanup: CleanupOutcome,
) -> CleanupOutcome {
    if let Some(store) = store
        && let Err(error) = store.release_after_wait(child)
        && matches!(cleanup, CleanupOutcome::Clean)
    {
        return CleanupOutcome::Failed(error.diagnostic().clone());
    }
    cleanup
}

fn rollback_startup(
    child: &mut Child,
    group_owner: &mut Option<crate::process_exit::GroupOwner>,
    control: &ReaderControl,
    readers: [Option<thread::JoinHandle<()>>; 2],
) -> CleanupOutcome {
    control.cancel();
    let mut failure = cleanup_owned_process(child, group_owner).err();
    for reader in readers.into_iter().flatten() {
        if reader.join().is_err() {
            failure.get_or_insert_with(reader_panicked_failure);
        }
    }
    failure.map_or(CleanupOutcome::Clean, |error| {
        CleanupOutcome::Failed(error.diagnostic().clone())
    })
}

fn start_task(
    name: &str,
    start: impl FnOnce(&str) -> io::Result<thread::JoinHandle<()>>,
) -> io::Result<thread::JoinHandle<()>> {
    #[cfg(all(unix, test))]
    if let Some(result) = tests::startup_fault(name) {
        return result;
    }
    start(name)
}

#[cfg(all(unix, test))]
mod tests;
