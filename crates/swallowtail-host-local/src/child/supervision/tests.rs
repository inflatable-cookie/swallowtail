#![allow(clippy::expect_used, reason = "tests assert by panicking")]

use std::cell::Cell;
use std::{io, thread};
use swallowtail_runtime::{
    CleanupOutcome, ExecutableRef, ProcessRequest, ProcessService, RuntimeFailure, ScopeId,
    WorkingResourceRef,
};
use swallowtail_testkit::ScratchDir;

use crate::{LocalProcessHost, LocalProcessLimits};

#[derive(Clone, Copy)]
struct StartupFault {
    failed_task: &'static str,
    panic_stdout: bool,
}

thread_local! {
    static STARTUP_FAULT: Cell<Option<StartupFault>> = const { Cell::new(None) };
}

pub(super) fn startup_fault(name: &str) -> Option<io::Result<thread::JoinHandle<()>>> {
    let fault = STARTUP_FAULT.get()?;
    if name == fault.failed_task {
        return Some(Err(io::Error::other("fixture denies thread startup")));
    }
    if fault.panic_stdout && name == "swallowtail-stdout" {
        return Some(thread::Builder::new().spawn(|| panic!("fixture reader panics")));
    }
    None
}

fn start_with_fault(failed_task: &'static str, panic_stdout: bool) -> RuntimeFailure {
    let directory = ScratchDir::new("supervision-start-failure");
    let executable = ExecutableRef::new("startup-fixture").expect("valid executable");
    let resource = WorkingResourceRef::new("startup-fixture").expect("valid resource");
    let scope = ScopeId::new("startup-fixture").expect("valid scope");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable.clone(), "/bin/sleep")
        .approve_working_resource(resource.clone(), directory.path())
        .build();
    let request = ProcessRequest::new(executable)
        .with_arguments(["30".to_owned()])
        .with_working_resource(resource);

    STARTUP_FAULT.set(Some(StartupFault {
        failed_task,
        panic_stdout,
    }));
    let result = futures_executor::block_on(host.start(scope, request));
    STARTUP_FAULT.set(None);
    result.err().expect("fixture must fail after spawning")
}

#[test]
fn partial_supervision_start_reports_clean_rollback() {
    for (task, code) in [
        (
            "swallowtail-stdout",
            "swallowtail.local_process.reader_start_failed",
        ),
        (
            "swallowtail-stderr",
            "swallowtail.local_process.reader_start_failed",
        ),
        (
            "swallowtail-process",
            "swallowtail.local_process.supervisor_start_failed",
        ),
    ] {
        let error = start_with_fault(task, false);
        assert_eq!(error.diagnostic().code(), code);
        assert_eq!(error.cleanup(), Some(&CleanupOutcome::Clean), "{task}");
    }
}

#[test]
fn partial_supervision_start_preserves_both_diagnostics_on_failed_rollback() {
    let error = start_with_fault("swallowtail-stderr", true);
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.local_process.reader_start_failed"
    );
    let Some(CleanupOutcome::Failed(diagnostic)) = error.cleanup() else {
        panic!("reader panic must be carried as failed cleanup: {error:?}");
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.local_process.reader_panicked"
    );
    assert!(!format!("{error:?}").contains("fixture reader panics"));
}
