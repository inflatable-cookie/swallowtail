//! The scripted peer drives the real courier separately from SDK callbacks.
//! Its test-only turn label never travels in the registered call.

use super::{
    OpenedRoute, PendingCanUseTool, open_route_with_scenario, start_turn_awaiting_can_use_tool,
    tool_id,
};
use crate::host_id;
use crate::sdk_support::{CleanupEvent, SdkScenario, cleanup_request, poll_once};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::pin::Pin;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use swallowtail_runtime::{
    BoxFuture, CallbackOperationId, CancellationAcknowledgement, CleanupOutcome,
    InteractiveSessionHandle, RegisteredToolCall, RegisteredToolCallId, RegisteredToolCancellation,
    RegisteredToolDispatchContext, RegisteredToolDispatcher, RegisteredToolExecutionDisposition,
    RegisteredToolFailure, RegisteredToolFailureKind, RegisteredToolLimits, RegisteredToolOutcome,
    RegisteredToolPayload, RegisteredToolResult, RegisteredToolSchemaDigest,
    RegisteredToolSchemaMediaType, RuntimeFailure, RuntimeTurnId, TerminalStatus,
};
use swallowtail_testkit::ScriptedAdmissionPort;

const BOUND: Duration = Duration::from_secs(10);

struct PendingEffect {
    call: RegisteredToolCall,
    cancellation: RegisteredToolCancellation,
    decision: mpsc::Sender<bool>,
}

struct ApprovalDispatcher {
    pending: mpsc::Sender<PendingEffect>,
    effects: Mutex<Vec<RegisteredToolCallId>>,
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
            self.effects.lock().unwrap().push(call.call_id().clone());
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
    let (pending, calls) = mpsc::channel();
    let dispatcher = Arc::new(ApprovalDispatcher {
        pending,
        effects: Mutex::default(),
    });
    let mut opened = open_route_with_scenario(
        host_id("claude-agent-sdk.fixture.registered-interrupt-callback"),
        dispatcher,
        Arc::new(ScriptedAdmissionPort::current()),
        SdkScenario::RegisteredToolInterrupt,
        RegisteredToolLimits::ceiling(),
    );
    opened.courier.handshake();
    let mut turn = start_turn_awaiting_can_use_tool(&mut opened, "pending-turn");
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
    let (pending, calls) = mpsc::channel();
    let dispatcher = Arc::new(ApprovalDispatcher {
        pending,
        effects: Mutex::default(),
    });
    let mut opened = open_route_with_scenario(
        host_id("claude-agent-sdk.fixture.registered-interrupt-call"),
        dispatcher.clone(),
        Arc::new(ScriptedAdmissionPort::current()),
        SdkScenario::RegisteredToolInterrupt,
        RegisteredToolLimits::ceiling(),
    );
    opened.courier.handshake();
    let first = start_turn_awaiting_can_use_tool(&mut opened, "first-turn");
    let first_turn_id = first.turn_id.clone();
    let mut old = start_call(&opened, &first, &calls, 31);
    let old_call = old.pending.call.clone();
    let old_cancellation = old.pending.cancellation.clone();
    assert!(dispatcher.effects.lock().unwrap().is_empty());
    old.revoked = host_revokes;
    interrupt_turn(&opened, &first);
    assert!(
        !old_cancellation.is_cancelled(),
        "turn interrupt leaves the lease call live"
    );
    finish_turn(&opened, first, 1, true);

    let second = start_turn_awaiting_can_use_tool(&mut opened, "second-turn");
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
    assert_eq!(
        dispatcher.effects.lock().unwrap().as_slice(),
        expected_old_effect
            .into_iter()
            .chain([fresh_call.call_id().clone()])
            .collect::<Vec<_>>()
    );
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
