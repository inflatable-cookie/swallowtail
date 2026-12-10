use super::{deadline, driver, make_host_id};
use crate::support::{
    CleanupEvent, SidecarFixtureHost, SidecarScenario, close_session, sidecar_open_request,
    sidecar_selection, sidecar_selection_with_attachments, turn_request,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use swallowtail_adapter_pi::PiSdkSidecarDriver;
use swallowtail_core::CredentialRef;
use swallowtail_runtime::{
    AttachmentDescriptor, AttachmentRef, AttachmentRole, CancellationAcknowledgement,
    CleanupOutcome, EnvironmentRef, HostServices, InteractiveSessionDriver, TerminalStatus,
};

#[test]
fn turn_rejects_missing_host_ports_without_panicking() {
    let host_id = make_host_id("pi.fixture.sdk-sidecar.turn-ports");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete);
    let selected = sidecar_selection(host_id.clone());
    let services = fixture.services(host_id.clone());
    let mut session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-session-ports", selected.resource),
        services.clone(),
    ))
    .expect("sidecar session opens");
    let result = block_on(session.start_turn(
        turn_request("sidecar-turn-ports", deadline()),
        HostServices::new(host_id),
    ));
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("missing ports must be rejected"),
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.request_plan_mismatch"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn native_abort_is_idempotent_and_resolves_cancelled() {
    let host_id = make_host_id("pi.fixture.sdk-sidecar.cancel");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Hold);
    let selected = sidecar_selection(host_id.clone());
    let services = fixture.services(host_id);
    let mut session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-session-cancel", selected.resource),
        services.clone(),
    ))
    .expect("sidecar session opens");
    let mut turn = block_on(session.start_turn(
        turn_request("sidecar-turn-cancel", deadline()),
        services.clone(),
    ))
    .expect("sidecar turn starts");

    assert_eq!(
        block_on(turn.cancellation().request()).expect("abort request succeeds"),
        CancellationAcknowledgement::Requested
    );
    assert_eq!(
        block_on(turn.cancellation().request()).expect("repeat abort is classified"),
        CancellationAcknowledgement::AlreadyRequested
    );
    let terminal = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    fixture.release_hold();
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert!(
        fixture
            .inputs()
            .iter()
            .any(|value| value["command"] == "abort")
    );
}

#[test]
fn host_deadline_uses_native_abort_and_resolves_timed_out() {
    let host_id = make_host_id("pi.fixture.sdk-sidecar.deadline");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Hold);
    let selected = sidecar_selection(host_id.clone());
    let services = fixture.services(host_id);
    let mut session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-session-timeout", selected.resource),
        services.clone(),
    ))
    .expect("sidecar session opens");
    let mut turn = block_on(session.start_turn(
        turn_request("sidecar-turn-timeout", deadline()),
        services.clone(),
    ))
    .expect("sidecar turn starts");
    let mut events = turn.take_events().expect("event stream exists");
    block_on(events.next())
        .expect("agent-start observation arrives")
        .expect("agent-start observation is valid");
    fixture.advance_time(deadline().instant().ticks());

    let terminal = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    let status = terminal.status().clone();
    let abort_sent = fixture
        .inputs()
        .iter()
        .any(|value| value["command"] == "abort");
    let turn_cleanup = block_on(turn.close());
    fixture.fire_all_deadlines();
    let cleanup = block_on(close_session(session, services));
    let cleanup_code = cleanup
        .diagnostic()
        .map(swallowtail_core::SafeDiagnostic::code)
        .map(str::to_owned);
    fixture.release_hold();
    fixture.wait_for_process_exit();
    drop(events);
    assert_eq!(status, TerminalStatus::TimedOut);
    assert!(abort_sent);
    assert_eq!(turn_cleanup, CleanupOutcome::NotApplicable);
    assert_eq!(
        cleanup_code.as_deref(),
        Some("swallowtail.session_cleanup.deadline_expired")
    );
}

#[test]
fn prompt_bounds_hold_without_reclassification() {
    let host_id = make_host_id("pi.fixture.sdk-sidecar.bounds");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Hold);
    let selected = sidecar_selection(host_id.clone());
    let services = fixture.services(host_id);
    let mut session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-busy-session", selected.resource),
        services.clone(),
    ))
    .expect("sidecar session opens");
    let turn = block_on(session.start_turn(
        turn_request("sidecar-busy-turn-1", deadline()),
        services.clone(),
    ))
    .expect("first sidecar turn starts");
    let error = block_on(session.start_turn(
        turn_request("sidecar-busy-turn-2", deadline()),
        services.clone(),
    ))
    .err()
    .expect("parallel prompt fails");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.turn_active"
    );
    assert!(block_on(turn.close()) == CleanupOutcome::NotApplicable);
    fixture.release_hold();
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );

    let host_id = make_host_id("pi.fixture.sdk-sidecar.limit");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete);
    let selected = sidecar_selection(host_id.clone());
    let services = fixture.services(host_id);
    let mut session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-limit-session", selected.resource),
        services.clone(),
    ))
    .expect("sidecar limit session opens");
    for index in 0..2 {
        let mut turn = block_on(session.start_turn(
            turn_request(&format!("sidecar-limit-turn-{index}"), deadline()),
            services.clone(),
        ))
        .expect("bounded sidecar turn starts");
        let terminal = block_on(turn.take_terminal_outcome().expect("terminal outcome"));
        assert_eq!(terminal.status(), &TerminalStatus::Completed);
        assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    }
    let error = block_on(session.start_turn(
        turn_request("sidecar-limit-turn-overflow", deadline()),
        services.clone(),
    ))
    .err()
    .expect("third completed prompt fails");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_limit_reached"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn preflight_mismatch_has_no_effect_and_process_cleanup_failure_surfaces() {
    let host_id = make_host_id("pi.fixture.sdk-sidecar.preflight");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete);
    let selected = sidecar_selection(host_id.clone());
    let wrong_driver = PiSdkSidecarDriver::new(
        EnvironmentRef::new("pi.fixture.environment").expect("valid environment"),
        CredentialRef::new("pi.fixture.wrong").expect("valid credential"),
    );
    let error = block_on(wrong_driver.open_session(
        selected.plan,
        sidecar_open_request("sidecar-preflight-fail", selected.resource),
        fixture.services(host_id),
    ))
    .err()
    .expect("credential mismatch fails");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.request_plan_mismatch"
    );
    assert_eq!(fixture.credential_acquisitions(), 0);
    assert!(!fixture.process_started());

    let host_id = make_host_id("pi.fixture.sdk-sidecar.cleanup");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete).with_process_wait_failure();
    let selected = sidecar_selection(host_id.clone());
    let services = fixture.services(host_id);
    let mut session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-cleanup-session", selected.resource),
        services.clone(),
    ))
    .expect("sidecar cleanup session opens");
    let mut turn = block_on(session.start_turn(
        turn_request("sidecar-cleanup-turn", deadline()),
        services.clone(),
    ))
    .expect("sidecar cleanup turn starts");
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal outcome"));
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    let cleanup = block_on(close_session(session, services));
    assert!(matches!(cleanup, CleanupOutcome::Failed(ref diagnostic)
        if diagnostic.code() == "swallowtail.pi.sdk-sidecar.process_cleanup_failed"));

    let host_id = make_host_id("pi.fixture.sdk-sidecar.nonzero-exit");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete).with_process_exit_failure();
    let selected = sidecar_selection(host_id.clone());
    let services = fixture.services(host_id);
    let session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-nonzero-session", selected.resource),
        services.clone(),
    ))
    .expect("sidecar non-zero session opens");
    let cleanup = block_on(close_session(session, services));
    assert!(matches!(cleanup, CleanupOutcome::Failed(ref diagnostic)
        if diagnostic.code() == "swallowtail.pi.sdk-sidecar.process_cleanup_failed"));
}

#[test]
fn deadline_during_attachment_read_hands_off_cleanup_without_dispatching() {
    use futures_channel::oneshot;
    use std::sync::{Arc, Mutex, mpsc};
    use std::task::Poll;
    use std::time::Duration;
    use swallowtail_runtime::{
        BlockingJob, BlockingWorkService, BoxFuture, Deadline, RuntimeFailure, ScopeId,
        SessionCleanupRequest,
    };

    struct PausedRead {
        started: mpsc::Sender<()>,
        resume: Mutex<Option<oneshot::Receiver<()>>>,
    }

    impl BlockingWorkService for PausedRead {
        fn run(
            &self,
            _: ScopeId,
            job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            let resume = self
                .resume
                .lock()
                .expect("read gate lock")
                .take()
                .expect("one read");
            self.started.send(()).expect("read is observed");
            Box::pin(async move {
                let _ = resume.await;
                job()
            })
        }
    }

    let host_id = make_host_id("pi.fixture.sdk-sidecar.attachment-deadline");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete);
    let selected = sidecar_selection_with_attachments(host_id.clone());
    let services = fixture.services(host_id);
    let mut session = block_on(driver(selected.credential).open_session(
        selected.plan,
        sidecar_open_request("sidecar-attachment-deadline", selected.resource),
        services.clone(),
    ))
    .expect("sidecar session opens");
    let writes_before_turn = fixture.inputs().len();
    let (started, reading) = mpsc::channel();
    let (resume, paused) = oneshot::channel();
    let turn_services = services.clone().with_blocking_work(Arc::new(PausedRead {
        started,
        resume: Mutex::new(Some(paused)),
    }));
    let attachment = AttachmentDescriptor::new(
        AttachmentRef::new("pi.fixture.deadline-image").expect("valid attachment"),
        "image/png",
        AttachmentRole::Input,
    )
    .expect("valid descriptor");
    let mut start = session.start_turn(
        turn_request("sidecar-attachment-deadline-turn", deadline()).with_attachments([attachment]),
        turn_services,
    );

    assert!(block_on(async { futures_util::poll!(&mut start) }).is_pending());
    reading
        .recv_timeout(Duration::from_secs(5))
        .expect("lease is acquired and the read is pending");
    fixture.advance_time(deadline().instant().ticks());
    let result = block_on(async { futures_util::poll!(&mut start) });
    drop(start);
    let Poll::Ready(Err(error)) = result else {
        panic!("deadline must finish start_turn while the read is pending");
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_timed_out"
    );
    assert_eq!(fixture.guardian_transfers(), 1);
    assert!(
        !fixture
            .cleanup_events()
            .contains(&CleanupEvent::AttachmentRelease)
    );
    assert_eq!(fixture.inputs().len(), writes_before_turn);

    resume.send(()).expect("host still owns the pending read");
    let close_deadline = Deadline::at(
        deadline()
            .instant()
            .saturating_add_duration(Duration::from_secs(1)),
    );
    assert_eq!(
        block_on(session.close(SessionCleanupRequest::new(close_deadline), services)),
        CleanupOutcome::Clean
    );
    fixture.shutdown_task_reapers();
    assert_eq!(
        fixture
            .cleanup_events()
            .iter()
            .filter(|event| **event == CleanupEvent::AttachmentRelease)
            .count(),
        1,
        "host releases the lease after the pending read finishes"
    );
}

#[test]
fn deadline_task_spawn_failure_clears_turn_and_releases_attachment() {
    let host_id = make_host_id("pi.fixture.sdk-sidecar.deadline-spawn");
    let fixture =
        SidecarFixtureHost::new(SidecarScenario::Complete).with_deadline_task_spawn_failure();
    let selected = sidecar_selection_with_attachments(host_id.clone());
    let services = fixture.services(host_id);
    let mut session = block_on(driver(selected.credential.clone()).open_session(
        selected.plan,
        sidecar_open_request("sidecar-deadline-spawn-session", selected.resource),
        services.clone(),
    ))
    .expect("sidecar session opens");
    let attachment = AttachmentDescriptor::new(
        AttachmentRef::new("pi.fixture.deadline-spawn-image").expect("valid attachment"),
        "image/png",
        AttachmentRole::Input,
    )
    .expect("valid descriptor")
    .with_known_length(8);
    let error = block_on(session.start_turn(
        turn_request("sidecar-deadline-spawn-fail", deadline()).with_attachments([attachment]),
        services.clone(),
    ))
    .err()
    .expect("deadline task spawn fails");
    assert_eq!(error.diagnostic().code(), "fixture.pi_sdk_sidecar.failed");
    assert_eq!(
        fixture
            .cleanup_events()
            .iter()
            .filter(|event| **event == CleanupEvent::AttachmentRelease)
            .count(),
        1
    );

    let mut turn = block_on(session.start_turn(
        turn_request("sidecar-deadline-spawn-retry", deadline()),
        services.clone(),
    ))
    .expect("rolled-back session accepts a later turn");
    assert_eq!(
        block_on(turn.take_terminal_outcome().expect("terminal outcome")).status(),
        &TerminalStatus::Completed
    );
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}
