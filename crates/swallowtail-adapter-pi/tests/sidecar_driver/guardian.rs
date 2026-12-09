use super::{deadline, driver, make_host_id};
use crate::support::{
    CleanupEvent, SidecarFixtureHost, SidecarScenario, close_session, sidecar_open_request,
    sidecar_selection, turn_request,
};
use futures_executor::block_on;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use swallowtail_host_local::LocalScopedTaskService;
use swallowtail_runtime::{CleanupOutcome, InteractiveSessionDriver, TerminalStatus};

const JOINED: [CleanupEvent; 3] = [
    CleanupEvent::ProcessWait,
    CleanupEvent::ResourceRelease,
    CleanupEvent::CredentialRelease,
];

#[test]
fn opening_without_reap_authority_refuses_before_any_effect() {
    let host = make_host_id("pi.fixture.sdk-sidecar.no-reap");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete);
    let selected = sidecar_selection(host.clone());
    let services = fixture
        .services(host.clone())
        .with_task(Arc::new(LocalScopedTaskService::new(host)));
    let Err(error) = block_on(driver(selected.credential).open_session(
        selected.plan,
        sidecar_open_request("no-reap", selected.resource),
        services,
    )) else {
        panic!("Pi opened without a task reap reservation");
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.local_task.reap_reservation_unsupported"
    );
    assert_eq!(fixture.credential_acquisitions(), 0);
    assert!(!fixture.process_started());
}

#[test]
fn dropping_open_during_bootstrap_reaps_the_process_and_releases_both_leases() {
    let host = make_host_id("pi.fixture.sdk-sidecar.drop-open");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete)
        .with_held_command("bootstrap")
        .with_unresponsive_shutdown()
        .with_immediate_time();
    let selected = sidecar_selection(host.clone());
    let driver = driver(selected.credential);
    let mut open = driver.open_session(
        selected.plan,
        sidecar_open_request("drop-open", selected.resource),
        fixture.services(host),
    );
    assert!(
        open.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    fixture.wait_for_command("bootstrap");

    drop(open);
    fixture.shutdown_task_reapers();
    assert_eq!(fixture.force_stops(), 1);
    assert_eq!(fixture.cleanup_events(), JOINED);
}

#[test]
fn dropping_close_during_acknowledgement_transfers_the_unfinished_guardian() {
    let host = make_host_id("pi.fixture.sdk-sidecar.drop-close");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete)
        .with_held_command("close")
        .with_unresponsive_shutdown();
    let selected = sidecar_selection(host.clone());
    let services = fixture.services(host);
    let session = block_on(driver(selected.credential).open_session(
        selected.plan,
        sidecar_open_request("drop-close", selected.resource),
        services.clone(),
    ))
    .expect("sidecar opens before close");
    let mut close = close_session(session, services);
    assert!(
        close
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    fixture.wait_for_command("close");

    drop(close);
    assert_eq!(fixture.guardian_transfers(), 1);
    assert!(fixture.cleanup_events().is_empty());
    fixture.advance_time(50_000);
    fixture.shutdown_task_reapers();
    assert_eq!(fixture.force_stops(), 1);
    assert_eq!(fixture.cleanup_events(), JOINED);
}

#[test]
fn unpolled_close_still_closes_and_reaps() {
    let host = make_host_id("pi.fixture.sdk-sidecar.drop-unpolled-close");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Complete);
    let selected = sidecar_selection(host.clone());
    let services = fixture.services(host);
    let session = block_on(driver(selected.credential).open_session(
        selected.plan,
        sidecar_open_request("drop-unpolled-close", selected.resource),
        services.clone(),
    ))
    .expect("sidecar opens before close");

    drop(close_session(session, services));
    fixture.shutdown_task_reapers();
    assert_eq!(fixture.force_stops(), 0);
    assert_eq!(fixture.cleanup_events(), JOINED);
}

#[test]
fn close_interrupts_a_live_turn_before_requesting_native_close() {
    let host = make_host_id("pi.fixture.sdk-sidecar.close-active");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Hold);
    let selected = sidecar_selection(host.clone());
    let services = fixture.services(host);
    let mut session = block_on(driver(selected.credential).open_session(
        selected.plan,
        sidecar_open_request("close-active", selected.resource),
        services.clone(),
    ))
    .expect("sidecar opens before close");
    let mut turn = block_on(session.start_turn(
        turn_request("close-active-turn", deadline()),
        services.clone(),
    ))
    .expect("sidecar starts a live turn");
    fixture.release_hold();

    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    let terminal = block_on(turn.take_terminal_outcome().expect("turn terminal"));
    assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
    let commands = fixture.inputs();
    assert_eq!(commands[commands.len() - 2]["command"], "abort");
    assert_eq!(commands[commands.len() - 1]["command"], "close");
    assert_eq!(fixture.cleanup_events(), JOINED);
}

#[test]
fn expiring_close_reports_failure_while_the_guardian_owns_the_process_and_leases() {
    let host = make_host_id("pi.fixture.sdk-sidecar.expiry-close");
    let fixture = SidecarFixtureHost::new(SidecarScenario::Hold);
    let selected = sidecar_selection(host.clone());
    let services = fixture.services(host);
    let session = block_on(driver(selected.credential).open_session(
        selected.plan,
        sidecar_open_request("expiry-close", selected.resource),
        services.clone(),
    ))
    .expect("sidecar opens before close");
    let mut close = close_session(session, services);
    let mut context = Context::from_waker(Waker::noop());
    assert!(close.as_mut().poll(&mut context).is_pending());
    fixture.wait_for_command("close");

    fixture.advance_time(100_000);
    let Poll::Ready(outcome) = close.as_mut().poll(&mut context) else {
        panic!("public close exceeded its deadline");
    };
    assert_eq!(
        outcome.diagnostic().expect("expiry failed").code(),
        "swallowtail.session_cleanup.deadline_expired"
    );
    assert_eq!(fixture.guardian_transfers(), 1);
    assert!(
        !fixture
            .cleanup_events()
            .contains(&CleanupEvent::ResourceRelease)
    );
    assert!(
        !fixture
            .cleanup_events()
            .contains(&CleanupEvent::CredentialRelease)
    );

    fixture.release_hold();
    fixture.shutdown_task_reapers();
    assert_eq!(fixture.cleanup_events(), JOINED);
}
