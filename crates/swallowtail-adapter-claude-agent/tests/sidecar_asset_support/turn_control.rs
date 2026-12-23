use crate::sidecar_asset_support::real_driver::Fixture;
use futures_executor::block_on;
use std::fs;
use std::time::Duration;
use swallowtail_runtime::{TerminalStatus, TurnHandle};

#[test]
fn a_completed_handle_cannot_interrupt_its_successor() {
    let fixture = Fixture::new("turn-control", "0.3.293");
    let mut session = fixture.open("0.3.293");
    let mut first = fixture.start(&mut *session, "first", "complete");
    assert_eq!(status(&mut *first), TerminalStatus::Completed);

    let mut successor = fixture.start(&mut *session, "second", "hold-successor");
    for _ in 0..2 {
        let error =
            block_on(first.cancellation().request()).expect_err("stale interrupt is refused");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.turn_released"
        );
    }
    assert!(!fixture.root().join("interrupts").exists());
    fixture.release("finish-successor");
    assert_eq!(status(&mut *successor), TerminalStatus::Completed);
    fixture.close(session);
}

#[test]
fn successor_waits_for_the_in_flight_interrupt_receipt() {
    let fixture = Fixture::new("turn-control", "0.3.293");
    let mut session = fixture.open("0.3.293");
    let mut first = fixture.start(&mut *session, "first", "hold-interrupt");

    let terminal = first
        .take_terminal_outcome()
        .expect("first turn has a terminal");
    std::thread::scope(|scope| {
        let cancellation = first.cancellation();
        let interrupt = scope.spawn(|| block_on(cancellation.request()));
        // The SDK emits its terminal after interrupt enters, before returning its receipt.
        let outcome = block_on(terminal);
        assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
        assert_eq!(
            fs::read_to_string(fixture.root().join("interrupts")).unwrap(),
            "interrupt\n"
        );
        let attempt = block_on(session.start_turn(
            fixture.request("second", "complete"),
            fixture.services.clone(),
        ));
        fixture.release("release-interrupt");
        assert_eq!(
            attempt
                .err()
                .expect("the interrupt still holds the slot")
                .diagnostic()
                .code(),
            "swallowtail.claude-agent.sdk.turn_active"
        );
        interrupt
            .join()
            .unwrap()
            .expect("interrupt receipt arrives");
    });

    let mut successor = fixture.start(&mut *session, "second", "complete");
    assert_eq!(status(&mut *successor), TerminalStatus::Completed);
    fixture.close(session);
}

#[test]
fn long_and_control_char_turn_ids_complete_against_the_real_sidecar() {
    let fixture = Fixture::new("turn-control", "0.3.293");
    let mut session = fixture.open("0.3.293");

    // 1. A 200-byte turn ID completes normally through the real sidecar.
    let long_turn_id = "t".repeat(200);
    let mut long_turn = fixture.start(&mut *session, &long_turn_id, "complete");
    assert_eq!(status(&mut *long_turn), TerminalStatus::Completed);
    let _ = block_on(long_turn.close());

    // 2. A turn ID containing control characters completes normally too.
    let control_turn_id = "turn-\n-\r-\t-\u{0007}-\u{007f}-control";
    let mut control_turn = fixture.start(&mut *session, control_turn_id, "complete");
    assert_eq!(status(&mut *control_turn), TerminalStatus::Completed);
    let _ = block_on(control_turn.close());

    // 3. Interrupting a 200-byte turn ID correlates on turnId without hitting
    // validCommandId on the wire.
    let interrupted_turn_id = "i".repeat(200);
    let mut interrupted_turn = fixture.start(&mut *session, &interrupted_turn_id, "hold-interrupt");
    let cancel_result = std::thread::scope(|scope| {
        let cancellation = interrupted_turn.cancellation();
        let handle = scope.spawn(|| block_on(cancellation.request()));
        while !fixture.root().join("interrupts").exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        fixture.release("release-interrupt");
        handle.join().unwrap()
    });
    cancel_result.expect("interrupt succeeds for 200-byte turn ID");
    assert_eq!(status(&mut *interrupted_turn), TerminalStatus::Cancelled);
    let _ = block_on(interrupted_turn.close());

    // 4. The real sidecar stays alive and serves the next turn normally.
    let mut next_turn = fixture.start(&mut *session, "next-turn", "complete");
    assert_eq!(status(&mut *next_turn), TerminalStatus::Completed);
    let _ = block_on(next_turn.close());

    fixture.close(session);
}

fn status(turn: &mut dyn TurnHandle) -> TerminalStatus {
    block_on(turn.take_terminal_outcome().expect("turn has a terminal"))
        .status()
        .clone()
}
