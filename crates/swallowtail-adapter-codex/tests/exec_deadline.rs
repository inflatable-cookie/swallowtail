use crate::support;

use futures_executor::block_on;
use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use support::{FakeProcessService, host_services, host_services_with, plan_with, working_resource};
use swallowtail_adapter_codex::CodexExecDriver;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityRequirement, ExecutionHostId, HostServiceKind,
    SafeDiagnostic,
};
use swallowtail_runtime::{
    AttachmentDescriptor, AttachmentRef, AttachmentRole, BoxFuture, CleanupOutcome, Deadline,
    DeadlineObservation, EnvironmentRef, MonotonicInstant, OneShotSignal, OperationContent,
    ProcessHandle, ProcessRequest, ProcessService, RequestId, RuntimeFailure, SchemaDocument,
    ScopeId, StructuredOutputDescriptor, StructuredRunDriver, StructuredRunRequest, TerminalStatus,
    TimeService,
};
use swallowtail_testkit::{
    FakeClock, FakeTaskService, RecordedHostCall, RecordingHostServices, ScriptedProcess,
    ScriptedProcessService,
};

#[test]
fn expired_deadline_prevents_start_and_prompt_delivery() {
    let (process, state) = FakeProcessService::completed(COMPLETED_JSONL);
    let services = host_services(process).with_time(Arc::new(FakeClock::at(10)));
    let result = block_on(driver().start_run(
        plan_with([], [HostServiceKind::Time]),
        request("already-expired").with_deadline(Deadline::at(MonotonicInstant::from_ticks(10))),
        services,
    ));
    assert!(!state.started());
    assert!(state.stdin().is_empty());
    let Err(error) = result else {
        panic!("expired request must fail before start")
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.exec.start_timed_out"
    );
}

#[test]
fn deadline_interrupts_pending_prompt_and_reaps_the_child() {
    let process = ScriptedProcess::new().with_write_stdin_pending();
    let clock = Arc::new(FakeClock::at(0));
    let services = host_services(Arc::new(ScriptedProcessService::with_process(
        process.clone(),
    )))
    .with_time(clock.clone());
    let driver = driver();
    let mut start = driver.start_run(
        plan_with([], [HostServiceKind::Time]),
        request("blocked-prompt").with_deadline(Deadline::at(MonotonicInstant::from_ticks(10))),
        services,
    );
    let mut context = Context::from_waker(std::task::Waker::noop());
    assert!(start.as_mut().poll(&mut context).is_pending());
    assert_eq!(process.written_stdin().len(), 1);
    clock.advance_to(10);
    let Poll::Ready(Err(error)) = start.as_mut().poll(&mut context) else {
        panic!("deadline must end the stalled prompt write");
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.exec.start_timed_out"
    );
    assert_eq!(process.force_stop_calls(), 1);
    assert_eq!(process.wait_calls(), 1);
}

#[test]
fn failed_prompt_preserves_the_write_error_and_cleanup_failure() {
    let process = ScriptedProcess::new()
        .with_write_stdin_error(RuntimeFailure::new(SafeDiagnostic::new(
            "test.write_refused",
            "Write refused",
        )))
        .with_force_stop_error(RuntimeFailure::new(SafeDiagnostic::new(
            "test.stop_refused",
            "Stop refused",
        )));
    let services = host_services(Arc::new(ScriptedProcessService::with_process(
        process.clone(),
    )))
    .with_time(Arc::new(FakeClock::default()));
    let Err(error) =
        block_on(driver().start_run(plan_with([], []), request("write-refused"), services))
    else {
        panic!("refused write must fail the start");
    };
    assert_eq!(error.diagnostic().code(), "test.write_refused");
    assert!(matches!(
        error.cleanup(),
        Some(CleanupOutcome::Failed(diagnostic)) if diagnostic.code() == "swallowtail.codex.exec.process_cleanup_failed"
    ));
    assert_eq!(process.force_stop_calls(), 1);
    assert_eq!(process.wait_calls(), 1);
}

const COMPLETED_JSONL: &str = concat!(
    "{\"type\":\"thread.started\",\"thread_id\":\"private-thread\"}\n",
    "{\"type\":\"turn.started\"}\n",
    "{\"type\":\"item.completed\",\"item\":{\"id\":\"message-1\",\"type\":\"agent_message\",\"text\":\"finished\"}}\n",
    "{\"type\":\"turn.completed\"}\n"
);

#[test]
fn deadline_expiry_force_stops_releases_and_reports_timeout() {
    let (process, state) = FakeProcessService::held_open();
    let recording = RecordingHostServices::default();
    let attachment = AttachmentDescriptor::new(
        AttachmentRef::new("screenshot.timeout").expect("attachment reference is valid"),
        "image/png",
        AttachmentRole::Input,
    )
    .expect("attachment descriptor is valid")
    .with_known_length(512);
    let request = request("request-timeout")
        .with_deadline(Deadline::at(MonotonicInstant::from_ticks(10)))
        .with_attachments([attachment]);
    let attachment_capability = CapabilityRequirement::new(
        Capability::Attachments,
        [
            CapabilityConstraint::attachment_media_type("image/png").expect("media type is valid"),
            CapabilityConstraint::AttachmentMaximumBytes(1024),
            CapabilityConstraint::AttachmentMaximumCount(1),
        ],
    );
    let services = [HostServiceKind::Time, HostServiceKind::Attachment];
    let clock = Arc::new(FakeClock::at(0));
    let mut handle = block_on(driver().start_run(
        plan_with([attachment_capability], services),
        request,
        host_services_with(process, &recording, services).with_time(clock.clone()),
    ))
    .expect("deadline-bound run starts");
    clock.advance_to(10);
    let terminal = block_on(
        handle
            .take_terminal_outcome()
            .expect("terminal outcome is available"),
    );

    assert_eq!(terminal.status(), &TerminalStatus::TimedOut);
    assert_eq!(block_on(handle.close()), CleanupOutcome::Clean);
    assert!(state.force_stopped());
    assert!(state.waited());
    assert_eq!(recording.count(RecordedHostCall::AttachmentFileRelease), 1);
}

#[test]
fn process_completion_cancels_the_outstanding_deadline_wait() {
    let (process, state) = FakeProcessService::completed(COMPLETED_JSONL);
    let dropped = Arc::new(AtomicBool::new(false));
    let time = Arc::new(PendingTimeService {
        dropped: Arc::clone(&dropped),
    });
    let services = host_services(process).with_time(time);
    let request = request("request-before-deadline")
        .with_deadline(Deadline::at(MonotonicInstant::from_ticks(1_000)));
    let mut handle =
        block_on(driver().start_run(plan_with([], [HostServiceKind::Time]), request, services))
            .expect("deadline-bound run starts");
    let terminal = block_on(
        handle
            .take_terminal_outcome()
            .expect("terminal outcome is available"),
    );

    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(block_on(handle.close()), CleanupOutcome::Clean);
    assert!(state.waited());
    assert!(!state.force_stopped());
    assert!(dropped.load(Ordering::SeqCst));
}

fn request(id: &str) -> StructuredRunRequest {
    StructuredRunRequest::new(
        RequestId::new(id).expect("request id is valid"),
        OperationContent::new("wait if needed").expect("content is valid"),
        support::current_exec_policy(),
    )
    .with_working_resource(working_resource())
}

fn driver() -> CodexExecDriver {
    CodexExecDriver::new(EnvironmentRef::new("codex-saved-login").expect("environment is valid"))
}

struct PendingTimeService {
    dropped: Arc<AtomicBool>,
}

impl TimeService for PendingTimeService {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant::from_ticks(0)
    }

    fn wait_until(&self, _deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
        Box::pin(PendingDeadline {
            dropped: Arc::clone(&self.dropped),
        })
    }
}

struct PendingDeadline {
    dropped: Arc<AtomicBool>,
}

impl Future for PendingDeadline {
    type Output = DeadlineObservation;

    fn poll(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}

impl Drop for PendingDeadline {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

struct PendingStartProcess {
    start_entered: Arc<OneShotSignal>,
}

impl ProcessService for PendingStartProcess {
    fn bind_executable(
        &self,
        _scope: ScopeId,
        executable: swallowtail_runtime::ExecutableRef,
    ) -> BoxFuture<'static, Result<swallowtail_runtime::ExecutableRef, RuntimeFailure>> {
        Box::pin(async move { Ok(executable) })
    }

    fn start(
        &self,
        _scope: ScopeId,
        _request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        self.start_entered.trigger();
        Box::pin(std::future::pending())
    }
}

#[test]
fn dropping_start_run_during_process_startup_releases_materialized_leases() {
    let recording = RecordingHostServices::default();
    let host_id = ExecutionHostId::new("host.local").expect("host id is valid");
    let tasks = Arc::new(FakeTaskService::threaded().with_execution_host(host_id));
    let start_entered = OneShotSignal::new();
    let process = Arc::new(PendingStartProcess {
        start_entered: Arc::clone(&start_entered),
    });
    let optional_services = [HostServiceKind::Attachment, HostServiceKind::Schema];
    let services =
        host_services_with(process, &recording, optional_services).with_task(tasks.clone());
    let capabilities = [
        CapabilityRequirement::new(
            Capability::Attachments,
            [
                CapabilityConstraint::attachment_media_type("image/png")
                    .expect("media type is valid"),
                CapabilityConstraint::AttachmentMaximumBytes(1024),
                CapabilityConstraint::AttachmentMaximumCount(1),
            ],
        ),
        CapabilityRequirement::new(
            Capability::StructuredOutput,
            [CapabilityConstraint::schema_dialect("json-schema-2020-12")
                .expect("schema dialect is valid")],
        ),
    ];
    let attachment = AttachmentDescriptor::new(
        AttachmentRef::new("screenshot.drop").expect("attachment reference is valid"),
        "image/png",
        AttachmentRole::Input,
    )
    .expect("attachment descriptor is valid")
    .with_known_length(512);
    let schema = StructuredOutputDescriptor::new(
        SchemaDocument::inline(br#"{"type":"object"}"#.to_vec(), 1024).expect("schema is bounded"),
        "application/schema+json",
        "json-schema-2020-12",
    )
    .expect("structured output is valid");
    let request = request("drop-during-process-start")
        .with_attachments([attachment])
        .with_structured_output(schema);
    let driver = driver();

    let mut start = driver.start_run(
        plan_with(capabilities, optional_services),
        request,
        services,
    );
    let mut started = pin!(start_entered.future());
    block_on(poll_fn(|context| {
        let _ = start.as_mut().poll(context);
        if started.as_mut().poll(context).is_ready() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }));
    assert_eq!(
        recording.count(RecordedHostCall::AttachmentMaterializeFile),
        1
    );
    assert_eq!(recording.count(RecordedHostCall::SchemaMaterializeFile), 1);

    drop(start);
    tasks.reap_wait_all();
    // A guardian can release its lease and finish before the task handoff.
    assert_eq!(recording.count(RecordedHostCall::AttachmentFileRelease), 1);
    assert_eq!(recording.count(RecordedHostCall::SchemaFileRelease), 1);
}
