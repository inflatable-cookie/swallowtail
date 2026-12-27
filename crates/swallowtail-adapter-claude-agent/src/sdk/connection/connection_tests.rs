use super::*;
use std::thread;
use swallowtail_core::{ExecutionHostId, SafeDiagnostic};
use swallowtail_runtime::RuntimeFailure;
use swallowtail_testkit::ScriptedProcess;

fn pending_gate_process() -> ScriptedProcess {
    ScriptedProcess::new()
        .with_open_output()
        .with_close_stdin_pending()
        .with_request_stop_pending()
        .with_force_stop_pending()
        .with_wait_pending()
}

#[test]
fn a_pump_failure_between_command_check_and_registration_rejects_the_command() {
    let process = Arc::new(pending_gate_process());
    let host =
        ExecutionHostId::new("claude-agent-sdk.connection-test").expect("fixture host id is valid");
    let connection = SdkConnection::new(
        Arc::clone(&process) as Arc<dyn ProcessHandle>,
        HostServices::new(host),
    );
    let gate = Arc::new((Barrier::new(2), Barrier::new(2)));
    *connection
        .send_registration_gate
        .lock()
        .expect("SDK test send gate lock poisoned") = Some(Arc::clone(&gate));

    // Pause after send's fast closed check. This forces the exact ordering
    // where the pump drains pending commands first. Without the locked recheck,
    // send registers afterward and close waits on a response the stopped pump
    // can never deliver while the fixture clock remains unadvanced.
    let sender_connection = Arc::clone(&connection);
    let sender = thread::spawn(move || {
        futures_executor::block_on(sender_connection.send(
            "close:raced".to_owned(),
            ClaudeAgentSdkCommand::Close,
            serde_json::json!({}),
        ))
        .map(|_| ())
        .map_err(|error| error.diagnostic().code().to_owned())
    });
    gate.0.wait();

    let error = RuntimeFailure::new(SafeDiagnostic::new(
        "swallowtail.claude-agent.sdk.event_without_turn",
        "Claude Agent SDK sidecar emitted a turn event outside an active turn",
    ));
    connection.fail_connection(&error);
    gate.1.wait();

    assert_eq!(
        sender.join().expect("command registration worker joins"),
        Err("swallowtail.claude-agent.sdk.event_without_turn".to_owned())
    );
    assert_eq!(process.written_stdin().len(), 0);
    assert!(
        connection
            .pending
            .lock()
            .expect("SDK sidecar pending lock poisoned")
            .is_empty()
    );
}

#[test]
fn deadline_recipient_retains_until_drain_and_interrupt_command_settle() {
    use crate::sdk::wire::ClaudeAgentSdkEvent;
    for drain_first in [true, false] {
        let connection = SdkConnection::new(
            Arc::new(pending_gate_process()),
            HostServices::new(ExecutionHostId::new("sdk.deadline-race").expect("host")),
        );
        let make = |id| {
            SdkActiveTurn::new(
                swallowtail_runtime::RuntimeTurnId::new(id).expect("id"),
                Arc::downgrade(&connection),
                None,
                crate::sdk::profile::ClaudeAgentSdkSessionProfile::default(),
                Vec::new(),
                None,
            )
            .expect("turn")
        };
        let (old, _events, _callbacks, terminal) = make("old");
        let (next, _next_events, _next_callbacks, _next_terminal) = make("next");
        connection
            .set_active_turn(old.clone())
            .expect("old recipient");
        assert!(
            !connection.rollback_pre_query_turn(&next),
            "identity must match"
        );
        connection
            .commit_turn_query(&old)
            .expect("query commitment");
        assert!(
            !connection.rollback_pre_query_turn(&old),
            "query commitment forbids unsent rollback even before native start"
        );
        assert!(connection.expire_turn(&old));
        assert!(
            !connection.rollback_pre_query_turn(&old),
            "pre-query rollback cannot discard a timed-out recipient"
        );
        assert_eq!(
            futures_executor::block_on(terminal).status(),
            &swallowtail_runtime::TerminalStatus::TimedOut
        );
        let abort = || ClaudeAgentSdkEvent::TurnEnded {
            usage: crate::sdk::wire::ClaudeAgentSdkUsage {
                input_tokens: 0,
                output_tokens: 0,
                cache_read_input_tokens: None,
                cache_write_input_tokens: None,
            },
            stop_reason: "error_during_execution".into(),
            failed: true,
            subtype: None,
            num_turns: None,
            duration_ms: None,
            error_text_present: true,
            error_text_type: "array".into(),
            result_field_presence: BTreeMap::new(),
            api_error_status: None,
            terminal_reason: Some("aborted_streaming".into()),
            rate_limit_status: None,
        };
        if drain_first {
            connection
                .dispatch_turn_event(abort())
                .expect("exact drain");
        } else {
            old.finish_deadline_interrupt();
        }
        connection.clear_active_turn(&old);
        assert!(
            connection.set_active_turn(next.clone()).is_err(),
            "one half alone cannot release"
        );
        if drain_first {
            old.finish_deadline_interrupt();
        } else {
            connection
                .dispatch_turn_event(abort())
                .expect("exact drain");
        }
        connection
            .set_active_turn(next.clone())
            .expect("both halves permit replacement");
        assert!(
            !connection.expire_turn(&old),
            "late deadline claim cannot mutate old or next recipient"
        );
        assert!(!next.is_finished());
        assert_eq!(
            connection
                .dispatch_turn_event(abort())
                .expect_err("old terminal before next start refuses")
                .diagnostic()
                .code(),
            "swallowtail.claude-agent.sdk.terminal_before_turn_start"
        );
        assert!(
            !next.is_finished(),
            "stale terminal is never the next outcome"
        );
    }
}

#[test]
fn used_ids_stays_bounded_and_rejects_recent_duplicates() {
    let mut set = BoundedIdSet::new(4);
    for idx in 0..4 {
        assert!(set.insert(format!("cmd:{idx}")));
    }
    assert!(
        !set.insert("cmd:0".to_owned()),
        "duplicate within window is rejected"
    );
    assert!(set.insert("cmd:4".to_owned()), "new id evicts oldest entry");
    assert_eq!(set.len(), 4);
    assert!(!set.insert("cmd:1".to_owned()), "recent id remains tracked");
    assert!(
        set.insert("cmd:0".to_owned()),
        "evicted oldest id no longer consumes memory"
    );
    assert_eq!(set.len(), 4);
}

#[test]
fn connection_mints_unique_wire_ids_independent_of_caller_turn_ids() {
    let connection = SdkConnection::new(
        Arc::new(pending_gate_process()),
        HostServices::new(ExecutionHostId::new("sdk.wire-ids").expect("host")),
    );
    let query_id = connection.next_command_id("query");
    let interrupt_id = connection.next_command_id("interrupt");
    assert_eq!(query_id, "query:w-1");
    assert_eq!(interrupt_id, "interrupt:w-2");
    assert!(query_id.len() <= crate::sdk::wire::MAXIMUM_COMMAND_ID_BYTES);
    assert!(interrupt_id.len() <= crate::sdk::wire::MAXIMUM_COMMAND_ID_BYTES);

    connection
        .reserve_caller_turn_id("query:w-1")
        .expect("caller turn id matching wire id shape does not collide");
    let duplicate = connection
        .reserve_caller_turn_id("query:w-1")
        .expect_err("reused caller turn id fails locally");
    assert_eq!(
        duplicate.diagnostic().code(),
        "swallowtail.claude-agent.sdk.command_id_reused"
    );
}
