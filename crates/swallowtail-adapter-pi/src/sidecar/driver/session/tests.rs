use super::settle_deadline_and_attachment;
use crate::sidecar::driver::guardian::{CleanupGuardian, OwnedProcess};
use swallowtail_host_local::{LocalHostServices, LocalProcessHost};
use swallowtail_runtime::{HostServices, ScopeId};

/// A binding for the handle to carry; these tests never attach with it.
fn test_binding(session: &str) -> swallowtail_runtime::SessionResumeBinding {
    swallowtail_runtime::SessionResumeBinding::new(
        &swallowtail_testkit::ConsumerRouteProjectionFixture::canonical().plan(),
        swallowtail_core::SessionRef::new(session).expect("session ref"),
        swallowtail_runtime::WorkingResourceRef::new("workspace.main").expect("resource"),
        swallowtail_core::SessionAccessPolicy::read_only(),
    )
}

fn test_guardian(
    services: &HostServices,
    active: &super::ActiveSlot,
    process: Option<OwnedProcess>,
) -> (CleanupGuardian, LocalHostServices) {
    let local = LocalProcessHost::builder(Default::default())
        .build_services(services.execution_host_id().clone());
    let guardian_services = services.clone().with_task(local.task_service().clone());
    let mut guardian = CleanupGuardian::arm(
        &guardian_services,
        ScopeId::new("pi.fixture.guardian").expect("fixture scope is valid"),
    )
    .expect("local guardian arms");
    guardian.owned.active = Some(active.clone());
    guardian.owned.process = process;
    guardian.owned.native_close = true;
    (guardian, local)
}
use crate::sidecar::driver::input::SharedAttachmentMaterialization;
use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::{BoxFuture, CleanupOutcome, JoinedTask, RuntimeFailure};

/// Deadline task whose join reports a failure.
struct FailingJoin;

impl JoinedTask for FailingJoin {
    fn join(self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        Box::pin(async {
            Err(RuntimeFailure::new(SafeDiagnostic::new(
                "fixture.join_failed",
                "fixture deadline task failed to join",
            )))
        })
    }
}

#[test]
fn a_sidecar_deadline_task_that_fails_to_join_is_reported_at_session_close() {
    let cleanup = futures_executor::block_on(settle_deadline_and_attachment(
        Some(Box::new(FailingJoin)),
        SharedAttachmentMaterialization::default(),
    ));

    assert!(
        matches!(&cleanup, CleanupOutcome::Failed(diagnostic) if diagnostic.code() == "swallowtail.pi.sdk-sidecar.deadline_join_failed"),
        "a deadline task that does not join is a cleanup failure, got {cleanup:?}"
    );
}

#[test]
fn a_sidecar_session_without_a_deadline_task_settles_clean() {
    assert_eq!(
        futures_executor::block_on(settle_deadline_and_attachment(
            None,
            SharedAttachmentMaterialization::default(),
        )),
        CleanupOutcome::NotApplicable
    );
}

#[test]
fn sidecar_spawn_deadline_escalates_failed_abort_to_close_and_force_stop() {
    use super::spawn_deadline;
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::turn::SidecarActiveTurn;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{
        Deadline, HostServices, MonotonicInstant, ProcessHandle, RuntimeTurnId, TerminalStatus,
    };

    let process = Arc::new(
        swallowtail_testkit::ScriptedProcess::new().with_write_stdin_error(RuntimeFailure::new(
            SafeDiagnostic::new("fixture.abort_write_failed", "abort write failed"),
        )),
    );
    let services = HostServices::new(
        ExecutionHostId::new("pi.sidecar.deadline-escalate").expect("host id is valid"),
    )
    .with_task(Arc::new(swallowtail_testkit::FakeTaskService::inline()))
    .with_time(Arc::new(swallowtail_testkit::FakeClock::immediate_at(0)));
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );
    let (turn, _events, terminal) = SidecarActiveTurn::new(
        RuntimeTurnId::new("sidecar-deadline-escalate").expect("turn id is valid"),
        Arc::new(AtomicU32::new(0)),
    )
    .expect("sidecar turn constructs");
    connection
        .set_active_turn(Arc::clone(&turn))
        .expect("turn attaches");

    let (arm_tx, arm_rx) = futures_channel::oneshot::channel();
    let _ = arm_tx.send(());
    let task = spawn_deadline(
        &services,
        Arc::clone(&connection),
        Arc::clone(&turn),
        Deadline::at(MonotonicInstant::from_ticks(1)),
        arm_rx,
    )
    .expect("deadline task spawns");
    futures_executor::block_on(task.join()).expect("deadline task joins");

    assert_eq!(
        process.force_stop_calls(),
        1,
        "failed sidecar deadline abort must escalate to force_stop"
    );
    assert!(
        turn.is_finished(),
        "sidecar turn must finish after deadline abort escalation"
    );
    let outcome = futures_executor::block_on(terminal);
    assert_eq!(outcome.status(), &TerminalStatus::TimedOut);
}

#[test]
fn sidecar_unacknowledged_prompt_and_abort_do_not_hang_and_invalidate_connection() {
    use super::{PiSdkSidecarSessionHandle, spawn_deadline};
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::driver::handle::SessionCancellation;
    use crate::sidecar::turn::SidecarActiveTurn;
    use std::sync::atomic::AtomicU32;
    use std::sync::{Arc, Mutex};
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{
        Deadline, HostServices, InteractiveSessionHandle, MonotonicInstant, OperationContent,
        ProcessHandle, RequestId, RuntimeSessionId, RuntimeTurnId, TerminalStatus, TurnRequest,
    };

    let host = ExecutionHostId::new("pi.sidecar.unack-prompt").expect("host id");
    let process = Arc::new(swallowtail_testkit::ScriptedProcess::new().with_open_output());
    let services = HostServices::new(host.clone())
        .with_task(Arc::new(swallowtail_testkit::FakeTaskService::inline()))
        .with_time(Arc::new(swallowtail_testkit::FakeClock::immediate_at(0)));
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );
    let active: super::ActiveSlot = Arc::new(Mutex::new(None));
    let binding = test_binding("sidecar-session-1");
    let (guardian, _task_host) = test_guardian(&services, &active, None);
    let mut session = PiSdkSidecarSessionHandle {
        request_id: RequestId::new("req-sidecar-unack").expect("req id"),
        runtime_id: RuntimeSessionId::new("pi-sdk-sidecar:unack").expect("session id"),
        execution_host_id: host,
        binding,
        connection: Arc::clone(&connection),
        cancellation: SessionCancellation::new(Arc::clone(&connection), Arc::clone(&active)),
        guardian,
        active,
        completed_prompts: Arc::new(AtomicU32::new(0)),
        image_attachments: false,
        reasoning_mode: None,
    };
    let req = TurnRequest::new(
        RuntimeTurnId::new("sidecar-unack-1").expect("turn id"),
        OperationContent::new("hello").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(1)));
    let err = futures_executor::block_on(session.start_turn(req, services.clone()))
        .err()
        .expect("unacknowledged sidecar prompt must time out");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_timed_out"
    );
    assert_eq!(process.written_stdin().len(), 1, "prompt write succeeded");
    assert_eq!(
        process.force_stop_calls(),
        1,
        "timed-out sidecar prompt must force-stop the uncertain process"
    );
    let req2 = TurnRequest::new(
        RuntimeTurnId::new("sidecar-unack-2").expect("turn id"),
        OperationContent::new("next").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(1)));
    let err2 = futures_executor::block_on(session.start_turn(req2, services.clone()))
        .err()
        .expect("subsequent turn must be rejected on invalidated sidecar connection");
    assert_eq!(
        err2.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_timed_out"
    );

    // Active sidecar turn deadline fires, abort write succeeds but is never
    // acknowledged: spawn_deadline bounds the wait, closes, and force-stops.
    let process2 = Arc::new(swallowtail_testkit::ScriptedProcess::new().with_open_output());
    let connection2 = SidecarConnection::new(
        Arc::clone(&process2) as Arc<dyn ProcessHandle>,
        services.clone(),
    );
    let (turn2, _events2, terminal2) = SidecarActiveTurn::new(
        RuntimeTurnId::new("sidecar-unack-abort").expect("turn id"),
        Arc::new(AtomicU32::new(0)),
    )
    .expect("sidecar turn constructs");
    connection2
        .set_active_turn(Arc::clone(&turn2))
        .expect("turn attaches");
    let (arm_tx, arm_rx) = futures_channel::oneshot::channel();
    let _ = arm_tx.send(());
    let task = spawn_deadline(
        &services,
        Arc::clone(&connection2),
        Arc::clone(&turn2),
        Deadline::at(MonotonicInstant::from_ticks(1)),
        arm_rx,
    )
    .expect("deadline task spawns");
    futures_executor::block_on(task.join()).expect("deadline task joins without hanging");
    assert_eq!(process2.written_stdin().len(), 1, "abort write succeeded");
    assert_eq!(
        process2.force_stop_calls(),
        1,
        "unacknowledged sidecar deadline abort must escalate to force_stop"
    );
    assert_eq!(
        futures_executor::block_on(terminal2).status(),
        &TerminalStatus::TimedOut
    );
}

#[test]
fn sidecar_dropping_pending_start_turn_on_join_on_drop_host_finishes_cleanup_without_deadlock() {
    use super::PiSdkSidecarSessionHandle;
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::driver::handle::SessionCancellation;
    use std::sync::atomic::AtomicU32;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{
        Deadline, HostServices, InteractiveSessionHandle, MonotonicInstant, OperationContent,
        ProcessHandle, RequestId, RuntimeSessionId, RuntimeTurnId, SessionCleanupRequest,
        TurnRequest,
    };

    let host = ExecutionHostId::new("pi.sidecar.drop-pending-start").expect("host id");
    let process = Arc::new(swallowtail_testkit::ScriptedProcess::new().with_open_output());
    let services = HostServices::new(host.clone())
        .with_task(Arc::new(
            swallowtail_testkit::FakeTaskService::threaded().with_join_on_drop(),
        ))
        .with_time(Arc::new(swallowtail_testkit::FakeClock::default()));
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );
    let active: super::ActiveSlot = Arc::new(Mutex::new(None));
    let binding = test_binding("sidecar-session-drop");
    let (guardian, _task_host) = test_guardian(&services, &active, None);
    let mut session = PiSdkSidecarSessionHandle {
        request_id: RequestId::new("req-sidecar-drop").expect("req id"),
        runtime_id: RuntimeSessionId::new("pi-sdk-sidecar:drop").expect("session id"),
        execution_host_id: host,
        binding,
        connection: Arc::clone(&connection),
        cancellation: SessionCancellation::new(Arc::clone(&connection), Arc::clone(&active)),
        guardian,
        active,
        completed_prompts: Arc::new(AtomicU32::new(0)),
        image_attachments: false,
        reasoning_mode: None,
    };

    {
        let req = TurnRequest::new(
            RuntimeTurnId::new("sidecar-drop-pending").expect("turn id"),
            OperationContent::new("hello").expect("content"),
        )
        .with_deadline(Deadline::at(MonotonicInstant::from_ticks(10)));
        let mut fut = session.start_turn(req, services.clone());
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
        assert_eq!(process.written_stdin().len(), 1);
    }

    let cleanup = futures_executor::block_on(Box::new(session).close(
        SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(100))),
        services,
    ));
    assert_eq!(cleanup, CleanupOutcome::Clean);
}

#[test]
fn sidecar_already_expired_prompt_deadline_makes_zero_writes_and_keeps_session_usable() {
    use super::PiSdkSidecarSessionHandle;
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::driver::handle::SessionCancellation;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{
        Deadline, HostServices, InteractiveSessionHandle, MonotonicInstant, OperationContent,
        ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream,
        RequestId, RuntimeSessionId, RuntimeTurnId, TurnRequest,
    };

    struct RespondingProcess {
        writes: AtomicUsize,
        force_stops: AtomicUsize,
        output: Mutex<(bool, Option<Vec<u8>>)>,
        written: std::sync::Condvar,
    }
    impl ProcessHandle for RespondingProcess {
        fn write_stdin(&self, _: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            let mut state = self.output.lock().expect("output lock");
            state.0 = true;
            self.written.notify_all();
            Box::pin(async { Ok(()) })
        }
        fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }
        fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
            let mut state = self.output.lock().expect("output lock");
            while !state.0 {
                state = self.written.wait(state).expect("output lock");
            }
            let line = state.1.take();
            Box::pin(async move {
                Ok(line.map(|bytes| ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes)))
            })
        }
        fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }
        fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            self.force_stops.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
        fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
            Box::pin(async { Ok(ProcessExit::new(true, Some(0))) })
        }
    }

    let host = ExecutionHostId::new("pi.sidecar.expired-deadline").expect("host id");
    let process = Arc::new(RespondingProcess {
        writes: AtomicUsize::new(0),
        force_stops: AtomicUsize::new(0),
        output: Mutex::new((
            false,
            Some(
                b"{\"type\":\"response\",\"id\":\"prompt:w-1\",\"command\":\"prompt\",\"success\":true}\n"
                    .to_vec(),
            ),
        )),
        written: std::sync::Condvar::new(),
    });
    let services = HostServices::new(host.clone())
        .with_task(Arc::new(swallowtail_testkit::FakeTaskService::inline()))
        .with_time(Arc::new(swallowtail_testkit::FakeClock::at(10)));
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );
    let active: super::ActiveSlot = Arc::new(Mutex::new(None));
    let binding = test_binding("sidecar-session-expired");
    let (guardian, _task_host) = test_guardian(&services, &active, None);
    let mut session = PiSdkSidecarSessionHandle {
        request_id: RequestId::new("req-sidecar-expired").expect("req id"),
        runtime_id: RuntimeSessionId::new("pi-sdk-sidecar:expired").expect("session id"),
        execution_host_id: host,
        binding,
        connection: Arc::clone(&connection),
        cancellation: SessionCancellation::new(Arc::clone(&connection), Arc::clone(&active)),
        guardian,
        active,
        completed_prompts: Arc::new(AtomicU32::new(0)),
        image_attachments: false,
        reasoning_mode: None,
    };

    let expired_req = TurnRequest::new(
        RuntimeTurnId::new("sidecar-expired").expect("turn id"),
        OperationContent::new("too late").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(5)));
    let err = futures_executor::block_on(session.start_turn(expired_req, services.clone()))
        .err()
        .expect("expired deadline must fail");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_timed_out"
    );
    assert_eq!(process.writes.load(Ordering::SeqCst), 0);
    assert_eq!(process.force_stops.load(Ordering::SeqCst), 0);

    let pump_conn = Arc::clone(&connection);
    let pump_thread = std::thread::spawn(move || futures_executor::block_on(pump_conn.pump()));
    let valid_req = TurnRequest::new(
        RuntimeTurnId::new("sidecar-valid").expect("turn id"),
        OperationContent::new("valid").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(50)));
    let turn = futures_executor::block_on(session.start_turn(valid_req, services))
        .expect("sidecar session must still accept a valid turn after pre-dispatch timeout");
    assert_eq!(process.writes.load(Ordering::SeqCst), 1);
    assert_eq!(process.force_stops.load(Ordering::SeqCst), 0);
    drop(turn);
    pump_thread.join().expect("pump joins");
}

#[test]
fn sidecar_deadline_abort_after_deferred_settlement_resolves_timed_out() {
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::turn::SidecarActiveTurn;
    use crate::sidecar::wire::PiSdkSidecarEvent;
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicU32;
    use std::sync::{Arc, Condvar, Mutex};
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{
        BoxFuture, Deadline, DeadlineObservation, HostServices, MonotonicInstant, ProcessExit,
        ProcessHandle, ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream, RuntimeFailure,
        RuntimeTurnId, ScopedTaskService, TerminalStatus, TimeService,
    };

    struct HeldAbortProcess {
        state: Mutex<(VecDeque<Vec<u8>>, bool)>,
        changed: Condvar,
    }
    impl HeldAbortProcess {
        fn push_line(&self, line: Vec<u8>) {
            let mut state = self.state.lock().expect("process lock");
            state.0.push_back(line);
            self.changed.notify_all();
        }
        fn close_stdout(&self) {
            let mut state = self.state.lock().expect("process lock");
            state.1 = true;
            self.changed.notify_all();
        }
    }
    impl ProcessHandle for HeldAbortProcess {
        fn write_stdin(
            &self,
            chunk: ProcessInputChunk,
        ) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            let text = String::from_utf8_lossy(chunk.bytes());
            if text.contains("deadline-abort:w-1") {
                self.push_line(
                    b"{\"type\":\"response\",\"id\":\"deadline-abort:w-1\",\"command\":\"abort\",\"success\":true}\n"
                        .to_vec(),
                );
            }
            Box::pin(async { Ok(()) })
        }
        fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }
        fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
            let mut state = self.state.lock().expect("process lock");
            loop {
                if let Some(line) = state.0.pop_front() {
                    return Box::pin(async move {
                        Ok(Some(ProcessOutputChunk::new(
                            ProcessOutputStream::Stdout,
                            line,
                        )))
                    });
                }
                if state.1 {
                    return Box::pin(async { Ok(None) });
                }
                state = self.changed.wait(state).expect("process lock");
            }
        }
        fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            self.close_stdout();
            Box::pin(async { Ok(()) })
        }
        fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            self.close_stdout();
            Box::pin(async { Ok(()) })
        }
        fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
            Box::pin(async { Ok(ProcessExit::new(true, Some(0))) })
        }
    }

    struct TriggeredTime {
        fire_rx: Mutex<Option<futures_channel::oneshot::Receiver<()>>>,
    }
    impl TimeService for TriggeredTime {
        fn now(&self) -> MonotonicInstant {
            MonotonicInstant::from_ticks(10)
        }
        fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
            let rx = self.fire_rx.lock().expect("time lock").take();
            Box::pin(async move {
                match rx {
                    Some(rx) => {
                        let _ = rx.await;
                        DeadlineObservation::new(deadline, MonotonicInstant::from_ticks(10))
                    }
                    None => std::future::pending().await,
                }
            })
        }
    }

    let (fire_tx, fire_rx) = futures_channel::oneshot::channel();
    let time: Arc<dyn TimeService> = Arc::new(TriggeredTime {
        fire_rx: Mutex::new(Some(fire_rx)),
    });
    let task_service: Arc<dyn ScopedTaskService> =
        Arc::new(swallowtail_testkit::FakeTaskService::threaded());
    let host = ExecutionHostId::new("pi.sidecar.deferred-deadline").expect("host id");
    let services = HostServices::new(host)
        .with_task(task_service)
        .with_time(time);
    let process = Arc::new(HeldAbortProcess {
        state: Mutex::new((VecDeque::new(), false)),
        changed: Condvar::new(),
    });
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );
    let (turn, _events, terminal_fut) = SidecarActiveTurn::new(
        RuntimeTurnId::new("sidecar-deferred-deadline").expect("turn id"),
        Arc::new(AtomicU32::new(0)),
    )
    .expect("turn constructs");
    connection
        .set_active_turn(Arc::clone(&turn))
        .expect("turn attaches");

    let (arm_tx, arm_rx) = futures_channel::oneshot::channel();
    let deadline_task = super::spawn_deadline(
        &services,
        Arc::clone(&connection),
        Arc::clone(&turn),
        Deadline::at(MonotonicInstant::from_ticks(10)),
        arm_rx,
    )
    .expect("deadline task spawns");
    arm_tx.send(()).expect("arm deadline task");

    let pump_conn = Arc::clone(&connection);
    let pump_thread = std::thread::spawn(move || futures_executor::block_on(pump_conn.pump()));

    turn.mark_abort_in_flight();
    let mut manual_abort = Box::pin(connection.abort_command(
        "abort:sidecar-deferred-deadline".to_owned(),
        serde_json::json!({}),
        Arc::clone(&turn),
    ));
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    assert!(matches!(
        manual_abort.as_mut().poll(&mut cx),
        std::task::Poll::Pending
    ));
    turn.handle_event(PiSdkSidecarEvent::Settled)
        .expect("sidecar settlement defers cleanly");
    assert!(!turn.is_finished());

    fire_tx.send(()).expect("fire deadline");
    let outcome = futures_executor::block_on(terminal_fut);
    assert_eq!(outcome.status(), &TerminalStatus::TimedOut);
    let manual_result = futures_executor::block_on(manual_abort)
        .expect("superseded manual sidecar abort waiter must wake on deadline abort");
    assert!(manual_result.success);

    process.push_line(
        b"{\"type\":\"response\",\"id\":\"abort:sidecar-deferred-deadline\",\"command\":\"abort\",\"success\":true}\n"
            .to_vec(),
    );

    futures_executor::block_on(deadline_task.join()).expect("deadline task joins");
    process.close_stdout();
    pump_thread.join().expect("pump joins");
}

#[test]
fn close_force_stops_an_unresponsive_sidecar_child_and_releases_leases() {
    use crate::driver::close_tests::shutdown::{Pump, WedgedShutdown};
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::driver::guardian::CleanupWork;
    use std::sync::Arc;
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{Deadline, MonotonicInstant};

    let host = ExecutionHostId::new("pi.sidecar.wedged-close").expect("host id is valid");
    let fixture = Arc::new(WedgedShutdown::new(host));
    let services = fixture.services();
    let connection = SidecarConnection::new(fixture.clone(), services.clone());
    let (resource, credential) = WedgedShutdown::leases();
    let work = CleanupWork {
        process: Some(OwnedProcess::Pumping(
            Arc::clone(&connection),
            Box::new(Pump(Box::pin(connection.pump()))),
        )),
        resource,
        credential,
        native_close: true,
        hard_deadline: Some(Deadline::at(MonotonicInstant::from_ticks(1000))),
        ..CleanupWork::default()
    };
    fixture.assert_escalation(work.run(&services));
}

#[test]
fn sidecar_reap_finished_releases_attachment_lease_when_deadline_join_fails() {
    use super::{ActiveSlot, ActiveTask, reap_finished};
    use crate::sidecar::turn::SidecarActiveTurn;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use swallowtail_runtime::{
        AttachmentDescriptor, AttachmentFileLease, AttachmentRef, AttachmentService,
        MaterializedFileRef, RuntimeTurnId, ScopeId,
    };

    struct TrackingAttachmentService {
        releases: AtomicUsize,
    }
    impl AttachmentService for TrackingAttachmentService {
        fn materialize_file(
            &self,
            _scope: ScopeId,
            _descriptor: AttachmentDescriptor,
        ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
            Box::pin(async {
                Err(RuntimeFailure::new(SafeDiagnostic::new(
                    "fixture.unused",
                    "unused",
                )))
            })
        }
        fn release_file(&self, _lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
            self.releases.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { CleanupOutcome::Clean })
        }
    }

    let (turn, _events, _terminal) = SidecarActiveTurn::new(
        RuntimeTurnId::new("sidecar-reap-turn").expect("turn id"),
        Arc::new(AtomicU32::new(0)),
    )
    .expect("sidecar turn constructs");
    turn.fail_connection(SafeDiagnostic::new("fixture.done", "finished"));
    let attachment_service = Arc::new(TrackingAttachmentService {
        releases: AtomicUsize::new(0),
    });
    let lease = AttachmentFileLease::operation_scoped(
        ScopeId::new("pi-sdk-sidecar:reap-test").expect("scope id"),
        AttachmentRef::new("att-sidecar-reap-1").expect("attachment ref"),
        MaterializedFileRef::new("/fixture/sidecar-reap-test.png").expect("file ref"),
    );
    let slot: ActiveSlot = Arc::new(Mutex::new(Some(ActiveTask {
        turn,
        deadline_task: Some(Box::new(FailingJoin)),
        attachment: SharedAttachmentMaterialization::new(
            Arc::clone(&attachment_service) as Arc<dyn AttachmentService>,
            lease,
        ),
    })));

    let error = futures_executor::block_on(reap_finished(&slot))
        .expect_err("sidecar deadline join failure must be returned");
    assert_eq!(error.diagnostic().code(), "fixture.join_failed");
    assert_eq!(
        attachment_service.releases.load(Ordering::SeqCst),
        1,
        "sidecar reap_finished must release the attachment lease even when deadline_task.join() fails"
    );
}

#[test]
fn sidecar_long_caller_ids_produce_bounded_wire_command_ids() {
    use super::{PiSdkSidecarSessionHandle, spawn_deadline};
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::driver::handle::SessionCancellation;
    use crate::sidecar::turn::SidecarActiveTurn;
    use crate::sidecar::wire::{MAXIMUM_COMMAND_ID_BYTES, PiSdkSidecarRecord, decode_record};
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicU32;
    use std::sync::{Arc, Condvar, Mutex};
    use swallowtail_core::{ExecutionHostId, HarnessMessageClass};
    use swallowtail_runtime::{
        Deadline, HarnessCommandAcknowledgement, HarnessCommandId, HarnessScheduledMessage,
        HostServices, InteractiveSessionHandle, MonotonicInstant, OperationContent, ProcessExit,
        ProcessHandle, ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream, RequestId,
        RuntimeSessionId, RuntimeTurnId, ScopedTaskService, SessionCleanupRequest, TurnRequest,
    };

    struct EchoingWireProcess {
        state: Mutex<(Vec<serde_json::Value>, VecDeque<Vec<u8>>, bool)>,
        changed: Condvar,
    }
    impl EchoingWireProcess {
        fn new() -> Self {
            Self {
                state: Mutex::new((Vec::new(), VecDeque::new(), false)),
                changed: Condvar::new(),
            }
        }
        fn recorded_ids(&self) -> Vec<(String, String)> {
            self.state
                .lock()
                .expect("process lock")
                .0
                .iter()
                .map(|value| {
                    (
                        value["command"].as_str().expect("command").to_owned(),
                        value["id"].as_str().expect("id").to_owned(),
                    )
                })
                .collect()
        }
    }
    impl ProcessHandle for EchoingWireProcess {
        fn write_stdin(
            &self,
            chunk: ProcessInputChunk,
        ) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            let parsed: serde_json::Value =
                serde_json::from_slice(chunk.bytes()).expect("outbound command is valid JSON");
            let id = parsed["id"].as_str().expect("id").to_owned();
            let command = parsed["command"].as_str().expect("command").to_owned();
            let mut reply = serde_json::to_vec(&serde_json::json!({
                "type": "response",
                "id": id,
                "command": command,
                "success": true,
            }))
            .expect("serialize reply");
            // Verify the wire decoder itself accepts the echoed response ID.
            assert!(
                matches!(decode_record(&reply), Ok(PiSdkSidecarRecord::Response(_))),
                "wire response for command {command:?} with id {id:?} (len {}) must decode within MAXIMUM_COMMAND_ID_BYTES",
                id.len()
            );
            reply.push(b'\n');
            let mut state = self.state.lock().expect("process lock");
            state.0.push(parsed);
            state.1.push_back(reply);
            self.changed.notify_all();
            Box::pin(async { Ok(()) })
        }
        fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            let mut state = self.state.lock().expect("process lock");
            state.2 = true;
            self.changed.notify_all();
            Box::pin(async { Ok(()) })
        }
        fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
            let mut state = self.state.lock().expect("process lock");
            loop {
                if let Some(line) = state.1.pop_front() {
                    return Box::pin(async move {
                        Ok(Some(ProcessOutputChunk::new(
                            ProcessOutputStream::Stdout,
                            line,
                        )))
                    });
                }
                if state.2 {
                    return Box::pin(async { Ok(None) });
                }
                state = self.changed.wait(state).expect("process lock");
            }
        }
        fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }
        fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            let mut state = self.state.lock().expect("process lock");
            state.2 = true;
            self.changed.notify_all();
            Box::pin(async { Ok(()) })
        }
        fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
            Box::pin(async { Ok(ProcessExit::new(true, Some(0))) })
        }
    }

    let long_request_id = "r".repeat(160);
    let long_turn_id = "t".repeat(160);
    let long_steer_id = "s".repeat(160);
    let long_follow_up_id = "f".repeat(160);

    let host = ExecutionHostId::new("pi.sidecar.long-ids").expect("host id");
    let process = Arc::new(EchoingWireProcess::new());
    let task_service = Arc::new(swallowtail_testkit::FakeTaskService::threaded());
    let services = HostServices::new(host.clone())
        .with_task(task_service.clone())
        .with_time(Arc::new(swallowtail_testkit::FakeClock::default()));
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );
    let pump_conn = Arc::clone(&connection);
    let pump_task = task_service
        .spawn(
            ScopeId::new("pi.sidecar.long-ids.pump").expect("scope"),
            Box::pin(async move {
                pump_conn.pump().await;
            }),
        )
        .expect("pump task spawns");

    let active: super::ActiveSlot = Arc::new(Mutex::new(None));
    let binding = test_binding("sidecar-long-ids");
    let (guardian, _task_host) = test_guardian(
        &services,
        &active,
        Some(OwnedProcess::Pumping(Arc::clone(&connection), pump_task)),
    );
    let mut session = PiSdkSidecarSessionHandle {
        request_id: RequestId::new(long_request_id).expect("long request id"),
        runtime_id: RuntimeSessionId::new("pi-sdk-sidecar:long-ids").expect("session id"),
        execution_host_id: host.clone(),
        binding,
        connection: Arc::clone(&connection),
        cancellation: SessionCancellation::new(Arc::clone(&connection), Arc::clone(&active)),
        guardian,
        active,
        completed_prompts: Arc::new(AtomicU32::new(0)),
        image_attachments: false,
        reasoning_mode: None,
    };

    // 1. Prompt, steer, follow_up, abort, and close with >128-byte caller IDs.
    let turn_req = TurnRequest::new(
        RuntimeTurnId::new(long_turn_id.clone()).expect("long turn id"),
        OperationContent::new("hello").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100)));
    let mut turn = futures_executor::block_on(session.start_turn(turn_req, services.clone()))
        .expect("prompt with >128-byte turn id succeeds");

    let steer_cmd_id = HarnessCommandId::new(long_steer_id).expect("long steer id");
    let steer_resp =
        futures_executor::block_on(turn.schedule_harness_message(HarnessScheduledMessage::new(
            steer_cmd_id.clone(),
            HarnessMessageClass::Steering,
            OperationContent::new("steer").expect("content"),
        )))
        .expect("steer with >128-byte command id succeeds");
    assert_eq!(steer_resp.command_id(), &steer_cmd_id);
    assert_eq!(
        steer_resp.acknowledgement(),
        HarnessCommandAcknowledgement::Accepted
    );

    let follow_cmd_id = HarnessCommandId::new(long_follow_up_id).expect("long follow-up id");
    let follow_resp =
        futures_executor::block_on(turn.schedule_harness_message(HarnessScheduledMessage::new(
            follow_cmd_id.clone(),
            HarnessMessageClass::FollowUp,
            OperationContent::new("follow").expect("content"),
        )))
        .expect("follow_up with >128-byte command id succeeds");
    assert_eq!(follow_resp.command_id(), &follow_cmd_id);
    assert_eq!(
        follow_resp.acknowledgement(),
        HarnessCommandAcknowledgement::Accepted
    );

    futures_executor::block_on(turn.cancellation().request())
        .expect("abort with >128-byte turn id succeeds");
    drop(turn);

    let cleanup = futures_executor::block_on(Box::new(session).close(
        SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(200))),
        services,
    ));
    assert_eq!(cleanup, CleanupOutcome::Clean);

    // 2. Also exercise `deadline-abort` with a >128-byte turn ID.
    let deadline_process = Arc::new(EchoingWireProcess::new());
    let deadline_services = HostServices::new(host)
        .with_task(task_service.clone())
        .with_time(Arc::new(swallowtail_testkit::FakeClock::immediate_at(0)));
    let deadline_conn = SidecarConnection::new(
        Arc::clone(&deadline_process) as Arc<dyn ProcessHandle>,
        deadline_services.clone(),
    );
    let pump_deadline_conn = Arc::clone(&deadline_conn);
    let pump_deadline = std::thread::spawn(move || {
        futures_executor::block_on(pump_deadline_conn.pump());
    });
    let (deadline_turn, _events, _terminal) = SidecarActiveTurn::new(
        RuntimeTurnId::new(long_turn_id).expect("long turn id"),
        Arc::new(AtomicU32::new(0)),
    )
    .expect("turn constructs");
    deadline_conn
        .set_active_turn(Arc::clone(&deadline_turn))
        .expect("turn attaches");
    let (arm_tx, arm_rx) = futures_channel::oneshot::channel();
    let _ = arm_tx.send(());
    let deadline_task = spawn_deadline(
        &deadline_services,
        Arc::clone(&deadline_conn),
        deadline_turn,
        Deadline::at(MonotonicInstant::from_ticks(1)),
        arm_rx,
    )
    .expect("deadline task spawns");
    futures_executor::block_on(deadline_task.join()).expect("deadline task joins");
    futures_executor::block_on(deadline_conn.begin_close());
    pump_deadline.join().expect("deadline pump joins");

    let mut all_ids = process.recorded_ids();
    all_ids.extend(deadline_process.recorded_ids());
    for command in ["prompt", "steer", "follow_up", "abort", "close"] {
        assert!(
            all_ids.iter().any(|(cmd, _)| cmd == command),
            "expected command {command:?} to be recorded, got {all_ids:?}"
        );
    }
    assert!(
        deadline_process
            .recorded_ids()
            .iter()
            .any(|(cmd, _)| cmd == "abort"),
        "expected deadline-abort command to be recorded"
    );
    for (command, wire_id) in &all_ids {
        assert!(
            !wire_id.is_empty() && wire_id.len() <= MAXIMUM_COMMAND_ID_BYTES,
            "outbound command {command:?} wire id {wire_id:?} exceeded MAXIMUM_COMMAND_ID_BYTES ({})",
            wire_id.len()
        );
    }

    // 3. Mixed short/long caller IDs must never collide with connection-owned
    // wire IDs or block native abort:
    // - Short turn ID `"w-1"` followed by an oversized (>128-byte) turn ID;
    // - Steer command with caller ID `"abort:w-4"` (matching the generated wire
    //   ID format);
    // - Duplicate caller command ID still fails with `command_id_reused`;
    // - Native `abort` still dispatches and succeeds on the wire.
    let mixed_host = ExecutionHostId::new("pi.sidecar.mixed-ids").expect("host id");
    let mixed_process = Arc::new(EchoingWireProcess::new());
    let mixed_services = HostServices::new(mixed_host.clone())
        .with_task(task_service.clone())
        .with_time(Arc::new(swallowtail_testkit::FakeClock::default()));
    let mixed_conn = SidecarConnection::new(
        Arc::clone(&mixed_process) as Arc<dyn ProcessHandle>,
        mixed_services.clone(),
    );
    let pump_mixed_conn = Arc::clone(&mixed_conn);
    let mixed_pump_task = task_service
        .spawn(
            ScopeId::new("pi.sidecar.mixed-ids.pump").expect("scope"),
            Box::pin(async move {
                pump_mixed_conn.pump().await;
            }),
        )
        .expect("mixed pump task spawns");
    let mixed_active: super::ActiveSlot = Arc::new(Mutex::new(None));
    let mixed_binding = test_binding("sidecar-mixed-ids");
    let (guardian, _mixed_task_host) = test_guardian(
        &mixed_services,
        &mixed_active,
        Some(OwnedProcess::Pumping(
            Arc::clone(&mixed_conn),
            mixed_pump_task,
        )),
    );
    let mut mixed_session = PiSdkSidecarSessionHandle {
        request_id: RequestId::new("w-1").expect("short request id"),
        runtime_id: RuntimeSessionId::new("pi-sdk-sidecar:mixed-ids").expect("session id"),
        execution_host_id: mixed_host,
        binding: mixed_binding,
        connection: Arc::clone(&mixed_conn),
        cancellation: SessionCancellation::new(Arc::clone(&mixed_conn), Arc::clone(&mixed_active)),
        guardian,
        active: mixed_active,
        completed_prompts: Arc::new(AtomicU32::new(0)),
        image_attachments: false,
        reasoning_mode: None,
    };

    // Short turn `"w-1"` first fails local startup (`spawn_deadline` refused),
    // which must NOT consume its caller turn ID; retrying `"w-1"` once local
    // startup succeeds must dispatch and finish cleanly.
    let failing_startup_services = HostServices::new(mixed_session.execution_host_id.clone())
        .with_task(Arc::new(swallowtail_testkit::FakeTaskService::failing(
            RuntimeFailure::new(SafeDiagnostic::new(
                "fixture.spawn_refused",
                "fixture refuses deadline task spawn",
            )),
        )))
        .with_time(Arc::new(swallowtail_testkit::FakeClock::default()));
    let failed_short_req = TurnRequest::new(
        RuntimeTurnId::new("w-1").expect("short turn id"),
        OperationContent::new("short").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100)));
    let startup_err = futures_executor::block_on(
        mixed_session.start_turn(failed_short_req, failing_startup_services),
    )
    .err()
    .expect("refused deadline spawn must fail locally before dispatch");
    assert_eq!(startup_err.diagnostic().code(), "fixture.spawn_refused");
    assert!(
        mixed_process.recorded_ids().is_empty(),
        "local startup failure must not write a prompt to the sidecar"
    );

    // If the deadline elapses during local preparation (before `run_before_deadline`
    // polls the prompt command), the caller turn ID must still remain unconsumed.
    let expiring_services = HostServices::new(mixed_session.execution_host_id.clone())
        .with_task(task_service)
        .with_time(Arc::new(swallowtail_testkit::FakeClock::stepping(0, 100)));
    let expiring_req = TurnRequest::new(
        RuntimeTurnId::new("w-1").expect("short turn id"),
        OperationContent::new("short").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(50)));
    let expire_err =
        futures_executor::block_on(mixed_session.start_turn(expiring_req, expiring_services))
            .err()
            .expect("deadline elapsed during local preparation must time out before dispatch");
    assert_eq!(
        expire_err.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_timed_out"
    );
    assert!(
        mixed_process.recorded_ids().is_empty(),
        "pre-poll deadline expiry must not write a prompt to the sidecar"
    );

    // Retry with the exact same turn ID `"w-1"` succeeds and finishes via native abort.
    let short_req = TurnRequest::new(
        RuntimeTurnId::new("w-1").expect("short turn id"),
        OperationContent::new("short").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(100)));
    let short_turn =
        futures_executor::block_on(mixed_session.start_turn(short_req, mixed_services.clone()))
            .expect("retry of turn id 'w-1' after local startup failure succeeds");
    assert_eq!(
        futures_executor::block_on(short_turn.cancellation().request())
            .expect("short turn aborts cleanly"),
        swallowtail_runtime::CancellationAcknowledgement::Requested
    );
    // Mark the short turn finished so a second turn can start on the same session.
    {
        let slot = mixed_session.active.lock().expect("active lock");
        slot.as_ref()
            .expect("active turn present")
            .turn
            .handle_event(crate::sidecar::wire::PiSdkSidecarEvent::Settled)
            .expect("short turn settles as cancelled");
    }
    drop(short_turn);

    // Repeating a settled turn ID must be rejected before dispatch with no
    // second prompt write on the wire.
    let prompt_writes_before = mixed_process
        .recorded_ids()
        .iter()
        .filter(|(cmd, _)| cmd == "prompt")
        .count();
    let duplicate_turn_req = TurnRequest::new(
        RuntimeTurnId::new("w-1").expect("duplicate turn id"),
        OperationContent::new("duplicate prompt").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(150)));
    let duplicate_turn_err = futures_executor::block_on(
        mixed_session.start_turn(duplicate_turn_req, mixed_services.clone()),
    )
    .err()
    .expect("repeating a settled turn ID must be rejected before dispatch");
    assert_eq!(
        duplicate_turn_err.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.command_id_reused"
    );
    assert_eq!(
        mixed_process
            .recorded_ids()
            .iter()
            .filter(|(cmd, _)| cmd == "prompt")
            .count(),
        prompt_writes_before,
        "repeating a settled turn ID must not write a second prompt to the sidecar"
    );

    // Oversized turn on the same connection must not collide with `"w-1"`.
    let oversized_req = TurnRequest::new(
        RuntimeTurnId::new("x".repeat(160)).expect("long turn id"),
        OperationContent::new("long").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(200)));
    let mut oversized_turn =
        futures_executor::block_on(mixed_session.start_turn(oversized_req, mixed_services.clone()))
            .expect("oversized turn starts after short turn 'w-1' without wire ID collision");

    // A short steer caller ID matching the next generated abort wire ID must
    // not collide with wire IDs or block native cancellation.
    let colliding_caller_id = HarnessCommandId::new("abort:w-5").expect("command id");
    let steer_resp = futures_executor::block_on(oversized_turn.schedule_harness_message(
        HarnessScheduledMessage::new(
            colliding_caller_id.clone(),
            HarnessMessageClass::Steering,
            OperationContent::new("steer").expect("content"),
        ),
    ))
    .expect("steer with caller id 'abort:w-5' succeeds");
    assert_eq!(steer_resp.command_id(), &colliding_caller_id);
    assert_eq!(
        steer_resp.acknowledgement(),
        HarnessCommandAcknowledgement::Accepted
    );

    // Reusing the same caller command ID for follow-up is still rejected.
    let duplicate_err = futures_executor::block_on(oversized_turn.schedule_harness_message(
        HarnessScheduledMessage::new(
            colliding_caller_id,
            HarnessMessageClass::FollowUp,
            OperationContent::new("duplicate").expect("content"),
        ),
    ))
    .expect_err("duplicate caller command id must still be rejected");
    assert_eq!(
        duplicate_err.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.command_id_reused"
    );

    // Native abort still dispatches cleanly without colliding with steer's caller ID.
    assert_eq!(
        futures_executor::block_on(oversized_turn.cancellation().request())
            .expect("native abort must succeed after colliding caller steer ID"),
        swallowtail_runtime::CancellationAcknowledgement::Requested
    );
    drop(oversized_turn);

    let mixed_cleanup = futures_executor::block_on(Box::new(mixed_session).close(
        SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(300))),
        mixed_services,
    ));
    assert_eq!(mixed_cleanup, CleanupOutcome::Clean);
    let mixed_ids = mixed_process.recorded_ids();
    assert_eq!(
        mixed_ids.iter().filter(|(cmd, _)| cmd == "abort").count(),
        2,
        "both short and oversized turns must reach native abort on the wire: {mixed_ids:?}"
    );
}

#[test]
fn sidecar_next_turn_times_out_before_paused_watcher_and_keeps_it() {
    use super::{ActiveTask, PiSdkSidecarSessionHandle, reap_finished};
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::driver::handle::SessionCancellation;
    use crate::sidecar::turn::SidecarActiveTurn;
    use std::future::poll_fn;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{
        AttachmentDescriptor, AttachmentFileLease, AttachmentRef, AttachmentService, Deadline,
        HostServices, InteractiveSessionHandle, MaterializedFileRef, MonotonicInstant,
        OperationContent, ProcessHandle, RequestId, RuntimeSessionId, RuntimeTurnId, ScopeId,
        TurnRequest,
    };

    /// Previous turn's deadline watcher paused in force-stop: the turn is
    /// terminal but the task never reports finished until the test lets it.
    struct PausedWatcher {
        finished: Arc<AtomicBool>,
        waker: Arc<Mutex<Option<Waker>>>,
        joins: Arc<AtomicUsize>,
    }
    impl JoinedTask for PausedWatcher {
        fn join(self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            self.joins.fetch_add(1, Ordering::SeqCst);
            let finished = Arc::clone(&self.finished);
            Box::pin(poll_fn(move |_| {
                if finished.load(Ordering::SeqCst) {
                    Poll::Ready(Ok(()))
                } else {
                    Poll::Pending
                }
            }))
        }
        fn is_finished(&self) -> bool {
            self.finished.load(Ordering::SeqCst)
        }
        fn register_waker(&self, waker: &Waker) {
            *self.waker.lock().expect("watcher waker lock") = Some(waker.clone());
        }
    }

    struct TrackingAttachmentService {
        releases: AtomicUsize,
    }
    impl AttachmentService for TrackingAttachmentService {
        fn materialize_file(
            &self,
            _scope: ScopeId,
            _descriptor: AttachmentDescriptor,
        ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
            Box::pin(async {
                Err(RuntimeFailure::new(SafeDiagnostic::new(
                    "fixture.unused",
                    "unused",
                )))
            })
        }
        fn release_file(&self, _lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
            self.releases.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { CleanupOutcome::Clean })
        }
    }

    let host = ExecutionHostId::new("pi.sidecar.paused-watcher").expect("host id");
    let process = Arc::new(swallowtail_testkit::ScriptedProcess::new().with_open_output());
    let services = HostServices::new(host.clone())
        .with_task(Arc::new(swallowtail_testkit::FakeTaskService::inline()))
        .with_time(Arc::new(swallowtail_testkit::FakeClock::immediate_at(0)));
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );

    let (previous_turn, _events, _terminal) = SidecarActiveTurn::new(
        RuntimeTurnId::new("sidecar-paused-previous").expect("turn id"),
        Arc::new(std::sync::atomic::AtomicU32::new(0)),
    )
    .expect("previous turn constructs");
    previous_turn.fail_connection(SafeDiagnostic::new("fixture.done", "finished"));
    assert!(previous_turn.is_finished());

    let watcher_finished = Arc::new(AtomicBool::new(false));
    let watcher_waker: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
    let watcher_joins = Arc::new(AtomicUsize::new(0));
    let attachment_service = Arc::new(TrackingAttachmentService {
        releases: AtomicUsize::new(0),
    });
    let lease = AttachmentFileLease::operation_scoped(
        ScopeId::new("pi-sdk-sidecar:paused-watcher-test").expect("scope id"),
        AttachmentRef::new("att-sidecar-paused-1").expect("attachment ref"),
        MaterializedFileRef::new("/fixture/sidecar-paused-test.png").expect("file ref"),
    );
    let active: super::ActiveSlot = Arc::new(Mutex::new(Some(ActiveTask {
        turn: Arc::clone(&previous_turn),
        deadline_task: Some(Box::new(PausedWatcher {
            finished: Arc::clone(&watcher_finished),
            waker: Arc::clone(&watcher_waker),
            joins: Arc::clone(&watcher_joins),
        })),
        attachment: SharedAttachmentMaterialization::new(
            Arc::clone(&attachment_service) as Arc<dyn AttachmentService>,
            lease,
        ),
    })));
    let binding = test_binding("sidecar-paused-session");
    let (guardian, _task_host) = test_guardian(&services, &active, None);
    let mut session = PiSdkSidecarSessionHandle {
        request_id: RequestId::new("req-sidecar-paused").expect("req id"),
        runtime_id: RuntimeSessionId::new("pi-sdk-sidecar:paused").expect("session id"),
        execution_host_id: host,
        binding,
        connection: Arc::clone(&connection),
        cancellation: SessionCancellation::new(Arc::clone(&connection), Arc::clone(&active)),
        guardian,
        active: Arc::clone(&active),
        completed_prompts: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        image_attachments: false,
        reasoning_mode: None,
    };

    let req = TurnRequest::new(
        RuntimeTurnId::new("sidecar-paused-next").expect("turn id"),
        OperationContent::new("hello").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(50)));
    let err = futures_executor::block_on(session.start_turn(req, services.clone()))
        .err()
        .expect("next turn must time out on the paused watcher reap");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_timed_out"
    );
    assert!(
        process.written_stdin().is_empty(),
        "no prompt may be dispatched while the previous watcher is kept"
    );
    assert_eq!(
        watcher_joins.load(Ordering::SeqCst),
        0,
        "the bounded reap must not poll the blocking join"
    );
    assert_eq!(
        attachment_service.releases.load(Ordering::SeqCst),
        0,
        "the kept watcher keeps its attachment lease"
    );
    {
        let slot = active.lock().expect("active lock");
        let kept = slot.as_ref().expect("paused watcher is kept in the slot");
        assert!(
            Arc::ptr_eq(&kept.turn, &previous_turn),
            "the previous terminal turn is kept with its watcher"
        );
        assert!(kept.deadline_task.is_some(), "the watcher itself is kept");
    }

    // Once the watcher finishes, a later reap joins it and releases the lease.
    watcher_finished.store(true, Ordering::SeqCst);
    if let Some(waker) = watcher_waker.lock().expect("watcher waker lock").take() {
        waker.wake();
    }
    futures_executor::block_on(reap_finished(&active)).expect("kept watcher reaps cleanly");
    assert_eq!(watcher_joins.load(Ordering::SeqCst), 1);
    assert_eq!(attachment_service.releases.load(Ordering::SeqCst), 1);
    assert!(active.lock().expect("active lock").is_none());
}

#[test]
fn sidecar_dropping_start_turn_mid_reap_keeps_paused_watcher_in_slot() {
    use super::{ActiveTask, PiSdkSidecarSessionHandle, reap_finished};
    use crate::sidecar::connection::SidecarConnection;
    use crate::sidecar::driver::handle::SessionCancellation;
    use crate::sidecar::turn::SidecarActiveTurn;
    use std::future::poll_fn;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};
    use swallowtail_core::ExecutionHostId;
    use swallowtail_runtime::{
        AttachmentDescriptor, AttachmentFileLease, AttachmentRef, AttachmentService, Deadline,
        HostServices, InteractiveSessionHandle, MaterializedFileRef, MonotonicInstant,
        OperationContent, ProcessHandle, RequestId, RuntimeSessionId, RuntimeTurnId, ScopeId,
        TurnRequest,
    };

    /// Previous turn's deadline watcher paused in force-stop, as in the
    /// timeout test above.
    struct PausedWatcher {
        finished: Arc<AtomicBool>,
        joins: Arc<AtomicUsize>,
    }
    impl JoinedTask for PausedWatcher {
        fn join(self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            self.joins.fetch_add(1, Ordering::SeqCst);
            let finished = Arc::clone(&self.finished);
            Box::pin(poll_fn(move |_| {
                if finished.load(Ordering::SeqCst) {
                    Poll::Ready(Ok(()))
                } else {
                    Poll::Pending
                }
            }))
        }
        fn is_finished(&self) -> bool {
            self.finished.load(Ordering::SeqCst)
        }
    }

    struct TrackingAttachmentService {
        releases: AtomicUsize,
    }
    impl AttachmentService for TrackingAttachmentService {
        fn materialize_file(
            &self,
            _scope: ScopeId,
            _descriptor: AttachmentDescriptor,
        ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
            Box::pin(async {
                Err(RuntimeFailure::new(SafeDiagnostic::new(
                    "fixture.unused",
                    "unused",
                )))
            })
        }
        fn release_file(&self, _lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
            self.releases.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { CleanupOutcome::Clean })
        }
    }

    let host = ExecutionHostId::new("pi.sidecar.drop-mid-reap").expect("host id");
    let process = Arc::new(swallowtail_testkit::ScriptedProcess::new().with_open_output());
    // An open clock: no deadline fires on its own, so only dropping the
    // `start_turn` future can end the reap wait.
    let services = HostServices::new(host.clone())
        .with_task(Arc::new(swallowtail_testkit::FakeTaskService::inline()))
        .with_time(Arc::new(swallowtail_testkit::FakeClock::default()));
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        services.clone(),
    );

    let (previous_turn, _events, _terminal) = SidecarActiveTurn::new(
        RuntimeTurnId::new("sidecar-drop-previous").expect("turn id"),
        Arc::new(std::sync::atomic::AtomicU32::new(0)),
    )
    .expect("previous turn constructs");
    previous_turn.fail_connection(SafeDiagnostic::new("fixture.done", "finished"));
    assert!(previous_turn.is_finished());

    let watcher_finished = Arc::new(AtomicBool::new(false));
    let watcher_joins = Arc::new(AtomicUsize::new(0));
    let attachment_service = Arc::new(TrackingAttachmentService {
        releases: AtomicUsize::new(0),
    });
    let lease = AttachmentFileLease::operation_scoped(
        ScopeId::new("pi-sdk-sidecar:drop-mid-reap-test").expect("scope id"),
        AttachmentRef::new("att-sidecar-drop-1").expect("attachment ref"),
        MaterializedFileRef::new("/fixture/sidecar-drop-test.png").expect("file ref"),
    );
    let active: super::ActiveSlot = Arc::new(Mutex::new(Some(ActiveTask {
        turn: Arc::clone(&previous_turn),
        deadline_task: Some(Box::new(PausedWatcher {
            finished: Arc::clone(&watcher_finished),
            joins: Arc::clone(&watcher_joins),
        })),
        attachment: SharedAttachmentMaterialization::new(
            Arc::clone(&attachment_service) as Arc<dyn AttachmentService>,
            lease,
        ),
    })));
    let binding = test_binding("sidecar-drop-session");
    let (guardian, _task_host) = test_guardian(&services, &active, None);
    let mut session = PiSdkSidecarSessionHandle {
        request_id: RequestId::new("req-sidecar-drop-reap").expect("req id"),
        runtime_id: RuntimeSessionId::new("pi-sdk-sidecar:drop-reap").expect("session id"),
        execution_host_id: host,
        binding,
        connection: Arc::clone(&connection),
        cancellation: SessionCancellation::new(Arc::clone(&connection), Arc::clone(&active)),
        guardian,
        active: Arc::clone(&active),
        completed_prompts: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        image_attachments: false,
        reasoning_mode: None,
    };

    let req = TurnRequest::new(
        RuntimeTurnId::new("sidecar-drop-next").expect("turn id"),
        OperationContent::new("hello").expect("content"),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(50)));
    let mut start = session.start_turn(req, services.clone());
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    assert!(
        matches!(start.as_mut().poll(&mut context), Poll::Pending),
        "start_turn parks in the bounded reap against the open clock"
    );
    assert_slot_keeps_paused_watcher(&active, &previous_turn, &watcher_joins, &process);
    assert_eq!(attachment_service.releases.load(Ordering::SeqCst), 0);

    drop(start);
    assert_slot_keeps_paused_watcher(&active, &previous_turn, &watcher_joins, &process);
    assert_eq!(
        attachment_service.releases.load(Ordering::SeqCst),
        0,
        "dropping start_turn mid-reap must not release the kept attachment lease"
    );

    // The kept watcher still reaps cleanly once it finishes.
    watcher_finished.store(true, Ordering::SeqCst);
    futures_executor::block_on(reap_finished(&active)).expect("kept watcher reaps cleanly");
    assert_eq!(watcher_joins.load(Ordering::SeqCst), 1);
    assert_eq!(attachment_service.releases.load(Ordering::SeqCst), 1);
    assert!(active.lock().expect("active lock").is_none());
}

fn assert_slot_keeps_paused_watcher(
    active: &super::ActiveSlot,
    previous_turn: &std::sync::Arc<crate::sidecar::turn::SidecarActiveTurn>,
    watcher_joins: &std::sync::atomic::AtomicUsize,
    process: &std::sync::Arc<swallowtail_testkit::ScriptedProcess>,
) {
    let slot = active.lock().expect("active lock");
    let kept = slot
        .as_ref()
        .expect("dropping start_turn must keep the previous ActiveTask in the slot");
    assert!(
        std::sync::Arc::ptr_eq(&kept.turn, previous_turn),
        "the previous terminal turn stays in the slot"
    );
    assert!(
        kept.deadline_task.is_some(),
        "the watcher stays in the slot"
    );
    drop(slot);
    assert_eq!(
        watcher_joins.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the watcher was never joined"
    );
    assert!(
        process.written_stdin().is_empty(),
        "no prompt was dispatched"
    );
}
