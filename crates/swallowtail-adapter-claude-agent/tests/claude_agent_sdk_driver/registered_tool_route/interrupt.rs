//! The scripted peer drives the real courier separately from SDK callbacks.
//! Its test-only turn label never travels in the registered call.

use super::{
    OpenedRoute, PendingCanUseTool, REGISTERED_CARRIER_TOOL, await_registered_admission,
    open_route_with_scenario, registered_prompt, tool_id,
};
use crate::host_id;
use crate::sdk_support::{CleanupEvent, SdkScenario, cleanup_request, poll_once};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::pin::Pin;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkTurnInterruption, ClaudeAgentSdkTurnInterruptionState as StopState,
};
use swallowtail_runtime::{
    ActivityKind, ActivityStatus, BoxFuture, CallbackOperationId, CancellationAcknowledgement,
    CleanupOutcome, InteractiveSessionHandle, ProviderObservation, RegisteredToolCall,
    RegisteredToolCallId, RegisteredToolCancellation, RegisteredToolDispatchContext,
    RegisteredToolDispatcher, RegisteredToolExecutionDisposition, RegisteredToolFailure,
    RegisteredToolFailureKind, RegisteredToolLimits, RegisteredToolOutcome, RegisteredToolPayload,
    RegisteredToolResult, RegisteredToolSchemaDigest, RegisteredToolSchemaMediaType,
    RuntimeEventKind, RuntimeFailure, RuntimeTurnId, TerminalStatus,
};
use swallowtail_testkit::{ScratchDir, ScriptedAdmissionPort};

const BOUND: Duration = Duration::from_secs(10);

struct PendingEffect {
    call: RegisteredToolCall,
    cancellation: RegisteredToolCancellation,
    decision: mpsc::Sender<bool>,
}

struct ApprovalDispatcher {
    pending: mpsc::Sender<PendingEffect>,
    effects: Mutex<Vec<RegisteredToolCallId>>,
    edits: ScratchDir,
}

impl ApprovalDispatcher {
    fn assert_effects(&self, expected: &[RegisteredToolCallId]) {
        assert_eq!(*self.effects.lock().unwrap(), expected);
        assert_eq!(
            fs::read_dir(self.edits.path()).unwrap().count(),
            expected.len()
        );
    }
}

impl RegisteredToolDispatcher for ApprovalDispatcher {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        let (decision, answer) = mpsc::channel();
        self.pending
            .send(PendingEffect {
                call: call.clone(),
                cancellation: context.cancellation().clone(),
                decision,
            })
            .expect("host observes the pending registered call");
        Box::pin(async move {
            if answer.recv_timeout(BOUND) != Ok(true) {
                return Ok(RegisteredToolOutcome::failed(
                    &call,
                    RegisteredToolFailure::new(RegisteredToolFailureKind::Revoked),
                    RegisteredToolExecutionDisposition::NotExecuted,
                ));
            }
            let mut effects = self.effects.lock().unwrap();
            File::create_new(self.edits.path().join(effects.len().to_string()))
                .expect("dispatcher creates one edit");
            effects.push(call.call_id().clone());
            let payload = RegisteredToolPayload::new(
                RegisteredToolSchemaMediaType::new("application/json").unwrap(),
                serde_json::to_vec(&json!({"effect": call.call_id().as_str()})).unwrap(),
                call.binding().effective_bounds().max_result_bytes(),
            )
            .unwrap();
            Ok(RegisteredToolOutcome::completed(
                &call,
                RegisteredToolResult::new(
                    payload,
                    RegisteredToolSchemaDigest::new("sha256:output").unwrap(),
                ),
            ))
        })
    }
}

fn open_interrupt_route() -> (
    OpenedRoute,
    Arc<ApprovalDispatcher>,
    mpsc::Receiver<PendingEffect>,
) {
    let (pending, calls) = mpsc::channel();
    let dispatcher = Arc::new(ApprovalDispatcher {
        pending,
        effects: Mutex::default(),
        edits: ScratchDir::new("claude-registered-interrupt-edits"),
    });
    let opened = open_route_with_scenario(
        host_id("claude-agent-sdk.fixture.registered-interrupt"),
        dispatcher.clone(),
        Arc::new(ScriptedAdmissionPort::current()),
        SdkScenario::RegisteredToolInterrupt,
        RegisteredToolLimits::ceiling(),
    );
    opened.courier.handshake();
    (opened, dispatcher, calls)
}

fn start_observed_turn(
    opened: &mut OpenedRoute,
    id: &str,
) -> (PendingCanUseTool, ClaudeAgentSdkTurnInterruption) {
    let request = registered_prompt(id, "edit the workspace");
    let turn = block_on(
        opened
            .session
            .start_route_turn(request, opened.services.clone()),
    )
    .unwrap();
    let interruption = turn.interruption();
    let turn = await_registered_admission(turn);
    assert_eq!(interruption.turn_id(), &turn.turn_id);
    assert_eq!(interruption.state(), StopState::NotRequested);
    (turn, interruption)
}

const ACKNOWLEDGED: StopState = StopState::Acknowledged {
    native_receipt: true,
};

/// The fixture host owns this one-use decision and its turn label. The
/// dispatcher itself receives only the session lease and MCP call identity.
struct Approval {
    fixture_turn: RuntimeTurnId,
    pending: PendingEffect,
    revoked: bool,
    used: bool,
}

impl Approval {
    fn allow(&mut self, turn: &RuntimeTurnId, call: &RegisteredToolCall) -> bool {
        if self.revoked || self.used || *turn != self.fixture_turn || *call != self.pending.call {
            return false;
        }
        self.used = true;
        true
    }

    fn settle(self) {
        self.pending
            .decision
            .send(self.used && !self.revoked)
            .expect("registered dispatcher still owns the pending action");
    }
}

fn start_call(
    opened: &OpenedRoute,
    turn: &PendingCanUseTool,
    pending: &mpsc::Receiver<PendingEffect>,
    mcp_id: u64,
) -> Approval {
    assert_eq!(
        turn.request.operation_id(),
        &CallbackOperationId::Turn(turn.turn_id.clone())
    );
    assert!(turn.request.provider_request_ref().is_some());
    assert_eq!(opened.local.registered_tool_lease_count(), 1);
    turn.respond(turn.turn_id.clone(), true)
        .expect("SDK allows");
    opened.courier.send_tool_call(
        mcp_id,
        &tool_id().to_string(),
        r#"{"path":"workspace/file"}"#,
    );
    let pending = pending.recv_timeout(BOUND).expect("approval is pending");
    assert_eq!(
        pending.call.call_id().as_str(),
        format!("stdio-number:{mcp_id}")
    );
    assert_eq!(pending.cancellation.call_id(), pending.call.call_id());
    assert!(!pending.cancellation.is_cancelled());
    assert_ne!(pending.call.binding().turn(), &turn.turn_id);
    assert_eq!(
        pending.call.arguments().expose_for_execution(),
        br#"{"path":"workspace/file"}"#
    );
    Approval {
        fixture_turn: turn.turn_id.clone(),
        pending,
        revoked: false,
        used: false,
    }
}

fn interrupt_turn(opened: &OpenedRoute, turn: &PendingCanUseTool) {
    assert_eq!(
        block_on(turn.turn.cancellation().request()).expect("interrupt acknowledged"),
        CancellationAcknowledgement::Requested
    );
    let inputs = opened.fixture.inputs();
    let interrupts: Vec<_> = inputs
        .iter()
        .filter(|input| input["command"] == "interrupt")
        .collect();
    assert_eq!(interrupts.len(), 1);
    assert_eq!(interrupts[0]["params"]["turnId"], turn.turn_id.as_str());
    assert!(!inputs.iter().any(|input| input["command"] == "close"));
    assert_eq!(opened.local.registered_tool_lease_count(), 1);
}

fn finish_turn(opened: &OpenedRoute, mut turn: PendingCanUseTool, number: u64, interrupted: bool) {
    opened.fixture.finish_registered_turn(number, interrupted);
    let terminal = block_on(turn.turn.take_terminal_outcome().expect("terminal"));
    assert_eq!(
        terminal.status(),
        if interrupted {
            &TerminalStatus::Cancelled
        } else {
            &TerminalStatus::Completed
        }
    );
    assert!(terminal.output().is_none());
    assert_eq!(block_on(turn.turn.close()), CleanupOutcome::NotApplicable);
}

fn close_and_check(opened: OpenedRoute) {
    let started = Instant::now();
    let outcome = block_on(Box::new(opened.session).close(cleanup_request(), opened.services));
    assert!(
        started.elapsed() < BOUND,
        "registered cleanup exceeded {BOUND:?}"
    );
    let CleanupOutcome::Degraded(diagnostic) = outcome else {
        panic!("fixture attests root cleanup only: {outcome:?}");
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.claude-agent.sdk.close_root_only_degraded"
    );
    assert!(
        opened
            .fixture
            .cleanup_events()
            .contains(&CleanupEvent::ProcessWait)
    );
    assert_eq!(opened.local.registered_tool_lease_count(), 0);
    assert_eq!(opened.local.operation_bridge_listener_count(), 0);
    assert!(opened.courier.read_stdout_line().is_none());
}

#[test]
fn turn_interrupt_denies_pending_registered_sdk_callback_before_terminal() {
    let (mut opened, dispatcher, calls) = open_interrupt_route();
    let (mut turn, interruption) = start_observed_turn(&mut opened, "pending-turn");
    let mut terminal = turn.turn.take_terminal_outcome().unwrap();
    let wrong_turn = RuntimeTurnId::new("wrong-turn").unwrap();
    assert_eq!(
        turn.respond(wrong_turn, true)
            .unwrap_err()
            .diagnostic()
            .code(),
        "swallowtail.claude-agent.sdk.tool_admission_invalid"
    );
    interrupt_turn(&opened, &turn);
    assert_eq!(interruption.state(), ACKNOWLEDGED);
    assert!(poll_once(Pin::new(&mut terminal)).is_pending());
    for _ in 0..2 {
        assert_eq!(
            turn.respond(turn.turn_id.clone(), true)
                .unwrap_err()
                .diagnostic()
                .code(),
            "swallowtail.claude-agent.sdk.tool_admission_closed"
        );
    }
    let decisions: Vec<_> = opened
        .fixture
        .inputs()
        .into_iter()
        .filter(|input| input["type"] == "callback_response")
        .collect();
    assert_eq!(
        decisions,
        [json!({"type":"callback_response","id":"cb-1","decision":"deny"})]
    );
    assert!(matches!(calls.try_recv(), Err(mpsc::TryRecvError::Empty)));
    opened.fixture.finish_registered_turn(1, true);
    assert_eq!(block_on(terminal).status(), &TerminalStatus::Cancelled);
    assert_eq!(block_on(turn.turn.close()), CleanupOutcome::NotApplicable);
    close_and_check(opened);
    assert_eq!(interruption.state(), ACKNOWLEDGED);
    assert!(calls.try_recv().is_err());
    dispatcher.assert_effects(&[]);
}

#[test]
fn host_revokes_pending_registered_effect_across_turn_interrupt() {
    exercise_dispatched_call(true, false);
    exercise_dispatched_call(true, true);
}

#[test]
fn turn_interrupt_leaves_the_dispatched_registered_call_live_on_its_lease() {
    exercise_dispatched_call(false, false);
}

fn exercise_dispatched_call(host_revokes: bool, delayed_notification: bool) {
    let (mut opened, dispatcher, calls) = open_interrupt_route();
    let (first, interruption) = start_observed_turn(&mut opened, "first-turn");
    let first_turn_id = first.turn_id.clone();
    let mut old = start_call(&opened, &first, &calls, 31);
    let old_call = old.pending.call.clone();
    let old_cancellation = old.pending.cancellation.clone();
    assert!(dispatcher.effects.lock().unwrap().is_empty());
    old.revoked = host_revokes;
    interrupt_turn(&opened, &first);
    assert_eq!(interruption.state(), ACKNOWLEDGED);
    assert!(
        !old_cancellation.is_cancelled(),
        "turn interrupt leaves the lease call live"
    );
    finish_turn(&opened, first, 1, true);

    let (second, next_interruption) = start_observed_turn(&mut opened, "second-turn");
    assert!(!old_cancellation.is_cancelled());
    assert!(!old.allow(&second.turn_id, &old_call));
    assert_eq!(old.allow(&first_turn_id, &old_call), !host_revokes);
    assert!(!old.allow(&first_turn_id, &old_call), "repeat approval");
    old.settle();
    let old_result = read_mcp_response(&opened, 31);
    let expected_old_effect = (!host_revokes).then_some(old_call.call_id().clone());
    assert_eq!(
        dispatcher.effects.lock().unwrap().as_slice(),
        expected_old_effect.as_slice()
    );
    if host_revokes {
        assert_eq!(old_result["isError"], true);
        assert_eq!(
            old_result["content"][0]["text"],
            "registered tool call failed"
        );
    } else {
        assert_eq!(old_result["isError"], false);
        assert_eq!(
            old_result["content"][0]["text"],
            r#"{"effect":"stdio-number:31"}"#
        );
    }
    let replay = opened.courier.call_tool_with_id(
        31,
        &tool_id().to_string(),
        r#"{"path":"workspace/file"}"#,
    );
    let replay: Value = serde_json::from_str(&replay).unwrap();
    assert_eq!(replay["id"], 31);
    assert_eq!(
        replay["error"]["message"],
        "Registered tool dispatch failed"
    );
    assert!(matches!(calls.try_recv(), Err(mpsc::TryRecvError::Empty)));

    let mut fresh = start_call(&opened, &second, &calls, 32);
    let fresh_call = fresh.pending.call.clone();
    assert!(fresh_call.binding().same_binding(old_call.binding()));
    assert!(!fresh.allow(&first_turn_id, &fresh_call));
    assert!(!fresh.allow(&second.turn_id, &old_call));
    assert!(fresh.allow(&second.turn_id, &fresh_call));
    assert!(!fresh.allow(&second.turn_id, &fresh_call));
    fresh.settle();
    let fresh_result = read_mcp_response(&opened, 32);
    assert_eq!(fresh_result["isError"], false);
    assert_eq!(
        fresh_result["content"][0]["text"],
        r#"{"effect":"stdio-number:32"}"#
    );
    let expected = expected_old_effect
        .into_iter()
        .chain([fresh_call.call_id().clone()])
        .collect::<Vec<_>>();
    dispatcher.assert_effects(&expected);
    finish_turn(&opened, second, 2, false);

    if delayed_notification {
        // Only after the recorded old reply and fresh control. Stdout EOF
        // shows the real courier rejected the unsupported notification.
        opened.courier.notify(
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":31}}"#,
        );
        assert!(opened.courier.read_stdout_line().is_none());
        assert!(matches!(calls.try_recv(), Err(mpsc::TryRecvError::Empty)));
    }
    close_and_check(opened);
    assert_eq!(interruption.state(), ACKNOWLEDGED);
    assert_eq!(next_interruption.state(), StopState::NotRequested);
    dispatcher.assert_effects(&expected);
}

#[test]
fn a_claimed_grant_can_dispatch_after_stop_but_the_overlapping_approval_is_denied() {
    exercise_grant_and_stop(false);
}

#[test]
fn stop_preserves_the_consumers_already_confirmed_edit() {
    exercise_grant_and_stop(true);
}

fn exercise_grant_and_stop(edit_before_stop: bool) {
    let (mut opened, dispatcher, calls) = open_interrupt_route();
    let (mut turn, interruption) = start_observed_turn(&mut opened, "two-tools");
    let events = turn.turn.take_events().unwrap();
    for call in ["granted", "pending"] {
        opened.fixture.emit_and_wait_until_dispatched(json!({
            "type":"event", "event":"tool_started",
            "toolCallId":call, "toolName":REGISTERED_CARRIER_TOOL
        }));
    }
    turn.respond(turn.turn_id.clone(), true).unwrap();
    opened.fixture.emit_and_wait_until_dispatched(json!({
        "type":"callback", "id":"cb-overlap", "callback":"can_use_tool",
        "toolName":REGISTERED_CARRIER_TOOL
    }));

    // The grant and the courier request are independent. Hold the already
    // granted request at the peer for the Stop-first delivery order.
    let edit = || {
        opened
            .courier
            .send_tool_call(41, &tool_id().to_string(), "{}");
        let pending = calls
            .recv_timeout(BOUND)
            .expect("only the granted tool reaches dispatch");
        assert_eq!(pending.call.call_id().as_str(), "stdio-number:41");
        pending.decision.send(true).unwrap();
        assert_eq!(read_mcp_response(&opened, 41)["isError"], false);
        dispatcher.assert_effects(&[pending.call.call_id().clone()]);
        opened.fixture.emit_and_wait_until_dispatched(json!({
            "type":"event", "event":"tool_ended", "toolCallId":"granted", "isError":false
        }));
        pending.call.call_id().clone()
    };
    let confirmed = edit_before_stop.then(&edit);
    interrupt_turn(&opened, &turn);
    assert_eq!(interruption.state(), ACKNOWLEDGED);
    dispatcher.assert_effects(confirmed.as_slice());
    let confirmed = confirmed.unwrap_or_else(edit);
    let decisions: Vec<_> = opened
        .fixture
        .inputs()
        .into_iter()
        .filter(|input| input["type"] == "callback_response")
        .collect();
    assert_eq!(
        decisions,
        [
            json!({"type":"callback_response","id":"cb-1","decision":"allow"}),
            json!({"type":"callback_response","id":"cb-overlap","decision":"deny"}),
        ]
    );

    let terminal = turn.turn.take_terminal_outcome().unwrap();
    opened.fixture.finish_registered_turn(1, true);
    assert_eq!(block_on(terminal).status(), &TerminalStatus::Cancelled);
    let observed = block_on(events.collect::<Vec<_>>());
    let activity: Vec<_> = observed
        .iter()
        .filter_map(|event| match event.as_ref().unwrap().kind() {
            RuntimeEventKind::Activity(activity) => {
                assert_eq!(activity.kind(), &ActivityKind::ConsumerOwnedTool);
                assert!(activity.content().is_none());
                assert!(activity.correlation().is_none());
                Some((
                    activity
                        .provider_activity_ref()
                        .unwrap()
                        .as_provider_value(),
                    activity.status(),
                ))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        activity,
        [
            ("granted", ActivityStatus::InProgress),
            ("pending", ActivityStatus::InProgress),
            ("granted", ActivityStatus::Completed),
            ("pending", ActivityStatus::Cancelled),
        ]
    );
    assert_eq!(block_on(turn.turn.close()), CleanupOutcome::NotApplicable);
    close_and_check(opened);
    assert_eq!(interruption.state(), ACKNOWLEDGED);
    assert!(calls.try_recv().is_err());
    dispatcher.assert_effects(&[confirmed]);
}

#[test]
fn stop_and_provider_failure_are_observable_before_a_late_or_lost_acknowledgement() {
    for deliver_acknowledgement in [true, false] {
        let (mut opened, dispatcher, calls) = open_interrupt_route();
        let (mut turn, interruption) = start_observed_turn(&mut opened, "provider-error");
        let terminal = turn.turn.take_terminal_outcome().unwrap();
        let events = turn.turn.take_events().unwrap();
        opened.fixture.hold_responses();
        let mut stop = turn.turn.cancellation().request();
        assert!(poll_once(Pin::new(&mut stop)).is_pending());
        assert_eq!(interruption.state(), StopState::Requested);
        assert!(turn.respond(turn.turn_id.clone(), true).is_err());

        opened
            .fixture
            .emit_and_wait_until_dispatched(billing_failure());
        let terminal = block_on(terminal);
        let TerminalStatus::ProviderFailed(diagnostic) = terminal.status() else {
            panic!("billing error has its own terminal: {terminal:?}");
        };
        assert_eq!(
            diagnostic.code(),
            "swallowtail.claude-agent.sdk.provider_billing_unavailable"
        );
        assert!(
            block_on(events.collect::<Vec<_>>())
                .iter()
                .any(|event| matches!(
                    event.as_ref().unwrap().kind(),
                    RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(_))
                ))
        );
        assert_eq!(interruption.state(), StopState::Requested);
        let expected = if deliver_acknowledgement {
            let inputs = opened.fixture.inputs();
            let interrupt = inputs
                .iter()
                .find(|input| input["command"] == "interrupt")
                .unwrap();
            opened.fixture.emit_and_wait_until_dispatched(json!({
                "type":"response", "id":interrupt["id"], "command":"interrupt",
                "success":true, "data":{"interrupted":true,"receipt":false}
            }));
            assert_eq!(
                block_on(stop).unwrap(),
                CancellationAcknowledgement::Requested
            );
            StopState::Acknowledged {
                native_receipt: false,
            }
        } else {
            drop(stop);
            StopState::Requested
        };
        opened.fixture.resume_responses();
        assert_eq!(block_on(turn.turn.close()), CleanupOutcome::NotApplicable);
        close_and_check(opened);
        assert_eq!(interruption.state(), expected);
        assert!(calls.try_recv().is_err());
        dispatcher.assert_effects(&[]);
    }
}

#[test]
fn denial_and_independent_failure_leave_no_user_stop() {
    let (mut opened, dispatcher, calls) = open_interrupt_route();
    let (mut turn, interruption) = start_observed_turn(&mut opened, "denied-tool");
    turn.respond(turn.turn_id.clone(), false).unwrap();
    opened
        .fixture
        .emit_and_wait_until_dispatched(billing_failure());
    let terminal = block_on(turn.turn.take_terminal_outcome().unwrap());
    assert!(matches!(
        terminal.status(),
        TerminalStatus::ProviderFailed(_)
    ));
    let error = block_on(turn.turn.cancellation().request()).unwrap_err();
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.claude-agent.sdk.turn_released"
    );
    assert_eq!(block_on(turn.turn.close()), CleanupOutcome::NotApplicable);
    close_and_check(opened);
    assert_eq!(interruption.state(), StopState::NotRequested);
    assert!(calls.try_recv().is_err());
    dispatcher.assert_effects(&[]);
}

#[test]
fn a_connection_failure_does_not_turn_a_requested_stop_into_provider_cancellation() {
    let (mut opened, dispatcher, calls) = open_interrupt_route();
    let (mut turn, interruption) = start_observed_turn(&mut opened, "broken-connection");
    let terminal = turn.turn.take_terminal_outcome().unwrap();
    opened.fixture.hold_responses();
    let mut stop = turn.turn.cancellation().request();
    assert!(poll_once(Pin::new(&mut stop)).is_pending());
    opened
        .fixture
        .emit(json!({"type":"event","event":"unknown_fixture_event"}));
    let control_failure = block_on(stop).unwrap_err();
    let outcome = block_on(terminal);
    let TerminalStatus::RuntimeFailed(diagnostic) = outcome.status() else {
        panic!("connection failure should survive Stop: {outcome:?}");
    };
    assert_eq!(diagnostic.code(), control_failure.diagnostic().code());
    assert_eq!(block_on(turn.turn.close()), CleanupOutcome::NotApplicable);
    let _ = block_on(Box::new(opened.session).close(cleanup_request(), opened.services));
    assert_eq!(opened.local.registered_tool_lease_count(), 0);
    assert_eq!(opened.local.operation_bridge_listener_count(), 0);
    assert!(opened.courier.read_stdout_line().is_none());
    assert_eq!(interruption.state(), StopState::Requested);
    assert!(calls.try_recv().is_err());
    dispatcher.assert_effects(&[]);
}

#[test]
fn closing_a_live_registered_turn_does_not_record_a_user_stop() {
    let (mut opened, dispatcher, calls) = open_interrupt_route();
    let (mut turn, interruption) = start_observed_turn(&mut opened, "cleanup");
    let terminal = turn.turn.take_terminal_outcome().unwrap();
    assert_eq!(block_on(turn.turn.close()), CleanupOutcome::NotApplicable);
    assert!(
        opened
            .fixture
            .inputs()
            .iter()
            .any(|input| input["command"] == "interrupt")
    );
    opened.fixture.finish_registered_turn(1, true);
    assert_eq!(block_on(terminal).status(), &TerminalStatus::Cancelled);
    close_and_check(opened);
    assert_eq!(interruption.state(), StopState::NotRequested);
    assert!(calls.try_recv().is_err());
    dispatcher.assert_effects(&[]);
}

fn billing_failure() -> Value {
    let result_field_presence: serde_json::Map<_, _> = crate::sdk_support::SDK_RESULT_FIELD_NAMES
        .iter()
        .map(|name| ((*name).to_owned(), json!(true)))
        .collect();
    json!({
        "type":"event", "event":"turn_ended", "subtype":"error_during_execution",
        "stopReason":"error_during_execution", "isError":true, "numTurns":1, "durationMs":7,
        "errorTextPresent":true, "errorTextType":"array",
        "usage":{"inputTokens":2,"outputTokens":1,"cacheReadInputTokens":null,"cacheWriteInputTokens":null},
        "resultFieldPresence":result_field_presence, "apiErrorStatus":402,
        "terminalReason":"api_error", "rateLimitStatus":null
    })
}

fn read_mcp_response(opened: &OpenedRoute, id: u64) -> Value {
    let line = opened
        .courier
        .read_stdout_line()
        .expect("one courier result");
    let response: Value = serde_json::from_str(&line).expect("one JSON-RPC record");
    assert_eq!(response["id"], id);
    response["result"].clone()
}
