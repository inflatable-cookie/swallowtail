use super::*;
use crate::sidecar::failure::failure;
use crate::sidecar::wire::{PiSdkSidecarCommand, PiSdkSidecarRecord, PiSdkSidecarResponse};
use futures_util::FutureExt;
use std::sync::{Arc, Barrier};
use std::thread;
use swallowtail_core::ExecutionHostId;
use swallowtail_runtime::{HostServices, ProcessHandle};
use swallowtail_testkit::ScriptedProcess;

#[test]
fn a_pump_failure_between_command_check_and_registration_rejects_the_command() {
    let process = Arc::new(
        ScriptedProcess::new()
            .with_open_output()
            .with_close_stdin_pending()
            .with_request_stop_pending()
            .with_force_stop_pending()
            .with_wait_pending(),
    );
    let host =
        ExecutionHostId::new("pi.sdk-sidecar.connection-test").expect("fixture host id is valid");
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        HostServices::new(host),
    );
    let gate = Arc::new((Barrier::new(2), Barrier::new(2)));
    *connection
        .send_registration_gate
        .lock()
        .expect("sidecar test send gate lock poisoned") = Some(Arc::clone(&gate));

    // Pause after command's fast closed check. This forces the exact ordering
    // where the pump drains pending commands first. Without the locked recheck,
    // command registers afterward and load waits on a response the stopped pump
    // can never deliver.
    let sender_connection = Arc::clone(&connection);
    let sender = thread::spawn(move || {
        futures_executor::block_on(sender_connection.command(
            "state-raced".to_owned(),
            PiSdkSidecarCommand::State,
            serde_json::json!({}),
        ))
        .map(|_| ())
        .map_err(|error| error.diagnostic().code().to_owned())
    });
    gate.0.wait();

    let error = failure(
        "swallowtail.pi.sdk-sidecar.replay_unexpected",
        "Pi SDK sidecar emitted replay evidence outside a load replay phase",
    );
    connection.fail_connection(&error);
    gate.1.wait();

    assert_eq!(
        sender.join().expect("command registration worker joins"),
        Err("swallowtail.pi.sdk-sidecar.replay_unexpected".to_owned())
    );
    assert_eq!(process.written_stdin().len(), 0);
    assert!(
        connection
            .pending
            .lock()
            .expect("sidecar pending lock poisoned")
            .is_empty()
    );
}

fn silent_connection() -> (Arc<SidecarConnection>, Arc<ScriptedProcess>) {
    let process = Arc::new(
        ScriptedProcess::new()
            .with_open_output()
            .with_force_stop_pending()
            .with_wait_pending(),
    );
    let host =
        ExecutionHostId::new("pi.sdk-sidecar.connection-test").expect("fixture host id is valid");
    let connection = SidecarConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        HostServices::new(host)
            .with_time(Arc::new(swallowtail_testkit::FakeClock::immediate_at(0))),
    );
    (connection, process)
}

#[test]
fn a_record_that_cannot_be_encoded_leaves_no_pending_slot() {
    let (connection, _process) = silent_connection();
    // One record larger than the protocol's maximum cannot be encoded.
    let oversized = serde_json::json!({"blob": "x".repeat(1024 * 1024 + 1)});

    for index in 0..(MAXIMUM_PENDING_COMMANDS + 4) {
        let result = futures_executor::block_on(connection.command(
            format!("oversized-{index}"),
            PiSdkSidecarCommand::State,
            oversized.clone(),
        ));
        match result {
            Ok(_) => panic!("an unencodable command must not be sent"),
            Err(error) => assert_eq!(
                error.diagnostic().code(),
                "swallowtail.pi.sdk-sidecar.protocol_failed"
            ),
        }
    }

    assert!(
        connection
            .pending
            .lock()
            .expect("sidecar pending lock poisoned")
            .is_empty(),
        "an encoding failure must not consume a bounded pending slot"
    );
}

#[test]
fn a_silent_close_command_finishes_without_waiting_for_eof() {
    let (connection, process) = silent_connection();

    connection
        .close_session("close:fixture".to_owned(), None)
        .now_or_never()
        .expect("close finishes after the acknowledgement grace expires");
    assert!(process.request_stop_calls() > 0);
    assert!(
        process.stdin_closed(),
        "stdin must close even when the harness never answers close"
    );
    assert!(connection.closed.load(Ordering::SeqCst));

    assert!(connection.pending.lock().expect("pending lock").is_empty());
    let late_close = PiSdkSidecarRecord::Response(PiSdkSidecarResponse {
        id: "close:fixture".to_owned(),
        command: "close".to_owned(),
        success: true,
        data: None,
        failure: None,
    });
    let mut deliveries = ResponseDeliveries::new();
    connection
        .dispatch(late_close, &mut deliveries)
        .expect("late close reply is valid");
    assert!(
        deliveries.queue.is_empty(),
        "a late acknowledgement cannot complete an abandoned waiter"
    );
    deliveries.flush();
}

#[test]
fn a_scheduling_reply_after_the_caller_drops_the_wait_stays_correlated() {
    use std::sync::atomic::AtomicU32;
    use swallowtail_runtime::RuntimeTurnId;

    let (connection, process) = silent_connection();
    let (turn, _, _) = SidecarActiveTurn::new(
        RuntimeTurnId::new("first").unwrap(),
        Arc::new(AtomicU32::new(0)),
    )
    .unwrap();
    connection.set_active_turn(Arc::clone(&turn)).unwrap();
    let mut schedule = Box::pin(connection.schedule_message(
        "steer:w-1".to_owned(),
        &turn,
        PiSdkSidecarCommand::Steer,
        "steer the first turn",
    ));
    assert!(
        schedule
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    assert_eq!(process.written_stdin().len(), 1);
    drop(schedule);

    let mut deliveries = ResponseDeliveries::new();
    connection
        .dispatch(
            PiSdkSidecarRecord::Response(PiSdkSidecarResponse {
                id: "steer:w-1".to_owned(),
                command: "steer".to_owned(),
                success: true,
                data: None,
                failure: None,
            }),
            &mut deliveries,
        )
        .expect("a dropped waiter does not turn a valid response into a protocol failure");
    deliveries.flush();
    assert!(connection.pending.lock().unwrap().is_empty());
}

#[test]
fn id_history_bounds_keep_duplicate_detection_and_leave_room_for_close() {
    let (connection, _process) = silent_connection();

    for reserve in [
        SidecarConnection::reserve_caller_turn_id,
        SidecarConnection::reserve_caller_command_id,
    ] {
        let overlong = reserve(&connection, &"x".repeat(MAXIMUM_TRACKED_ID_BYTES + 1)).unwrap_err();
        assert_eq!(
            overlong.diagnostic().code(),
            "swallowtail.pi.sdk-sidecar.command_id_too_long"
        );
        for index in 0..MAXIMUM_TRACKED_IDS {
            reserve(&connection, &format!("caller-{index}")).unwrap();
        }
        let duplicate = reserve(&connection, "caller-0").unwrap_err();
        assert_eq!(
            duplicate.diagnostic().code(),
            "swallowtail.pi.sdk-sidecar.command_id_reused"
        );
        let full = reserve(&connection, "caller-new").unwrap_err();
        assert_eq!(
            full.diagnostic().code(),
            "swallowtail.pi.sdk-sidecar.command_capacity_exceeded"
        );
    }

    for index in 0..MAXIMUM_TRACKED_IDS - 2 {
        reserve_id(
            &connection.used_ids,
            &format!("wire-{index}"),
            MAXIMUM_TRACKED_IDS - 2,
        )
        .unwrap();
    }
    let full = futures_executor::block_on(connection.command(
        "wire-new".to_owned(),
        PiSdkSidecarCommand::State,
        serde_json::json!({}),
    ))
    .err()
    .expect("normal command cannot use reserved close capacity");
    assert_eq!(
        full.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.command_capacity_exceeded"
    );
    connection
        .close_session("close:fixture".to_owned(), None)
        .now_or_never()
        .expect("the close acknowledgement grace expires");
    assert_eq!(
        connection.abandoned_close.lock().unwrap().as_deref(),
        Some("close:fixture"),
        "native close still reached the wire at the normal command limit"
    );
}
