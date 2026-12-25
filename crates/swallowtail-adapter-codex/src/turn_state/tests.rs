use super::{ActiveTurn, MAX_ADMITTED_CHILD_THREADS};
use crate::rpc::RpcConnection;
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::{Arc, Weak};
use swallowtail_core::ProviderRequestPolicy;
use swallowtail_runtime::{
    ActivityActor, ActivityLifecyclePhase, ActivityStatus, BoxEventStream, CleanupOutcome,
    RuntimeEventKind, RuntimeTurnId, SubagentParent, SubagentStatus, TerminalStatus,
};

const CORPUS: &str = include_str!("../../tests/fixtures/activity/app-server.jsonl");

/// Regression (card 199): reproduces the live 2026-08-10 0.147.0 collab-spawn
/// ordering where the child `turn/started` races ahead of the parent's
/// spawnAgent collab item/completed. The parent-envelope `subAgentActivity`
/// (`kind=started`) is spawn-confirmation admission evidence (contract 045),
/// so the child lifecycle is admitted and observed instead of failing the turn.
#[test]
fn collab_child_lifecycle_precedes_spawn_completion_is_admitted() {
    let (turn, _events) = turn("operation-199-admission", "thread-fixture");

    let sub_agent_activity = serde_json::json!({
        "threadId": "thread-fixture",
        "turnId": "turn-fixture",
        "item": {
            "id": "subagent-ui-ping-one",
            "type": "subAgentActivity",
            "kind": "started",
            "agentThreadId": "thread-child",
            "agentPath": "/root/ui_ping_one"
        }
    });
    turn.handle_notification("item/completed", &sub_agent_activity)
        .expect("parent-envelope subAgentActivity is observed and admits the child");
    assert!(
        turn.admitted_child_threads
            .lock()
            .unwrap()
            .contains("thread-child"),
        "spawn-confirmation admission puts the child in the set before the lifecycle arrives"
    );

    let child_turn_started = serde_json::json!({
        "threadId": "thread-child",
        "turn": {
            "id": "turn-child",
            "items": [],
            "itemsView": "notLoaded",
            "status": "inProgress",
            "error": null,
            "startedAt": 1,
            "completedAt": null,
            "durationMs": null
        }
    });
    turn.handle_notification("turn/started", &child_turn_started)
        .expect("spawn-confirmation admission lets the racing child lifecycle through");
    assert_eq!(
        turn.active_child_turns
            .lock()
            .unwrap()
            .get("thread-child")
            .map(String::as_str),
        Some("turn-child")
    );

    let spawn_completed_late = serde_json::json!({
        "threadId": "thread-fixture",
        "turnId": "turn-fixture",
        "item": {
            "id": "collab-spawn",
            "type": "collabAgentToolCall",
            "tool": "spawnAgent",
            "status": "completed",
            "senderThreadId": "thread-fixture",
            "receiverThreadIds": ["thread-child"],
            "prompt": "Inspect",
            "agentsStates": {"thread-child": {"status": "running"}}
        }
    });
    turn.handle_notification("item/completed", &spawn_completed_late)
        .expect("late spawn completion stays admissible");
    assert!(
        turn.admitted_child_threads
            .lock()
            .unwrap()
            .contains("thread-child"),
        "collab item/completed admission still applies alongside spawn confirmation"
    );
}

#[test]
fn never_observed_child_lifecycle_still_fails_closed_after_spawn_confirmation() {
    let (turn, _events) = turn("operation-199-never-observed", "thread-fixture");

    let sub_agent_activity = serde_json::json!({
        "threadId": "thread-fixture",
        "turnId": "turn-fixture",
        "item": {
            "id": "subagent-ui-ping-one",
            "type": "subAgentActivity",
            "kind": "started",
            "agentThreadId": "thread-child",
            "agentPath": "/root/ui_ping_one"
        }
    });
    turn.handle_notification("item/completed", &sub_agent_activity)
        .expect("parent-envelope subAgentActivity admits its child");
    assert!(
        turn.admitted_child_threads
            .lock()
            .unwrap()
            .contains("thread-child")
    );

    let other_child_started = serde_json::json!({
        "threadId": "thread-other",
        "turn": {
            "id": "turn-other",
            "items": [],
            "itemsView": "notLoaded",
            "status": "inProgress",
            "error": null,
            "startedAt": 1,
            "completedAt": null,
            "durationMs": null
        }
    });
    assert_lifecycle_owner_mismatch(
        turn.handle_notification("turn/started", &other_child_started)
            .expect_err("never-observed child ids still fail closed"),
    );
}

#[test]
fn interacted_subagent_activity_is_observation_only_and_does_not_admit() {
    let (turn, _events) = turn("operation-199-interacted", "thread-fixture");

    let interacted = serde_json::json!({
        "threadId": "thread-fixture",
        "turnId": "turn-fixture",
        "item": {
            "id": "subagent-ui-ping-one",
            "type": "subAgentActivity",
            "kind": "interacted",
            "agentThreadId": "thread-child",
            "agentPath": "/root/ui_ping_one"
        }
    });
    turn.handle_notification("item/completed", &interacted)
        .expect("interacted subAgentActivity stays observable");
    assert!(
        !turn
            .admitted_child_threads
            .lock()
            .unwrap()
            .contains("thread-child"),
        "only kind=started is spawn-confirmation evidence"
    );

    let child_turn_started = serde_json::json!({
        "threadId": "thread-child",
        "turn": {
            "id": "turn-child",
            "items": [],
            "itemsView": "notLoaded",
            "status": "inProgress",
            "error": null,
            "startedAt": 1,
            "completedAt": null,
            "durationMs": null
        }
    });
    assert_lifecycle_owner_mismatch(
        turn.handle_notification("turn/started", &child_turn_started)
            .expect_err("kind=interacted is not spawn-confirmation admission"),
    );
}

#[test]
fn spawn_confirmation_admission_is_cleared_at_operation_terminal() {
    let (turn, _events) = turn("operation-199-terminal", "thread-fixture");

    let sub_agent_activity = serde_json::json!({
        "threadId": "thread-fixture",
        "turnId": "turn-fixture",
        "item": {
            "id": "subagent-ui-ping-one",
            "type": "subAgentActivity",
            "kind": "started",
            "agentThreadId": "thread-child",
            "agentPath": "/root/ui_ping_one"
        }
    });
    turn.handle_notification("item/completed", &sub_agent_activity)
        .expect("parent-envelope subAgentActivity admits its child");

    let child_turn_started = serde_json::json!({
        "threadId": "thread-child",
        "turn": {
            "id": "turn-child",
            "items": [],
            "itemsView": "notLoaded",
            "status": "inProgress",
            "error": null,
            "startedAt": 1,
            "completedAt": null,
            "durationMs": null
        }
    });
    turn.handle_notification("turn/started", &child_turn_started)
        .expect("admitted child lifecycle starts");

    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-fixture", "items": [], "status": "completed"}
        }),
    )
    .expect("root completion retains root authority");
    assert!(turn.is_finished());
    assert!(
        turn.admitted_child_threads.lock().unwrap().is_empty(),
        "spawn-confirmation admission does not survive the operation"
    );
    assert!(turn.active_child_turns.lock().unwrap().is_empty());
    assert_child_lifecycle_after_terminal(
        turn.handle_notification("turn/started", &child_turn_started)
            .expect_err("terminated operation does not retain spawn-confirmation admission"),
    );
}

#[test]
fn admitted_child_lifecycle_is_observed_without_mutating_the_root_turn() {
    let messages = child_lifecycle_messages();
    let (turn, mut events) = turn("operation-a", "thread-fixture");

    turn.handle_notification(method(&messages[0]), &messages[0]["params"])
        .expect("root-owned spawn activity is accepted");
    assert!(
        turn.admitted_child_threads
            .lock()
            .unwrap()
            .contains("thread-child")
    );
    turn.handle_notification(method(&messages[1]), &messages[1]["params"])
        .expect("established child lifecycle starts");
    assert_eq!(
        turn.active_child_turns
            .lock()
            .unwrap()
            .get("thread-child")
            .map(String::as_str),
        Some("turn-child")
    );
    assert_eq!(
        turn.provider_id.lock().unwrap().as_deref(),
        Some("turn-fixture")
    );

    turn.handle_notification(method(&messages[2]), &messages[2]["params"])
        .expect("child activity matches its child-local turn");
    turn.handle_notification(method(&messages[3]), &messages[3]["params"])
        .expect("child completion remains observational");
    assert!(!turn.is_finished());
    assert!(turn.active_child_turns.lock().unwrap().is_empty());
    assert_eq!(
        turn.provider_id.lock().unwrap().as_deref(),
        Some("turn-fixture")
    );
    assert_child_turn_mismatch(
        turn.handle_notification(method(&messages[2]), &messages[2]["params"])
            .expect_err("completed child turn cannot admit stale activity"),
    );
    assert_child_turn_mismatch(
        turn.handle_notification(method(&messages[3]), &messages[3]["params"])
            .expect_err("completed child lifecycle cannot be replayed"),
    );

    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-fixture", "items": [], "status": "completed"}
        }),
    )
    .expect("root completion retains root authority");
    assert!(turn.is_finished());
    assert!(turn.admitted_child_threads.lock().unwrap().is_empty());
    assert!(turn.active_child_turns.lock().unwrap().is_empty());

    let emitted = block_on(async move {
        let mut emitted = Vec::new();
        while let Some(event) = events.next().await {
            emitted.push(event.expect("runtime event is valid"));
        }
        emitted
    });
    let activities = emitted
        .iter()
        .filter_map(|event| match event.kind() {
            RuntimeEventKind::Activity(activity) => Some(activity),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(activities.len(), 4);
    assert_eq!(activities[0].actor(), &ActivityActor::Primary);
    let ActivityActor::Subagent(child) = activities[1].actor() else {
        panic!("child-owned envelope must carry child attribution");
    };
    assert_eq!(child.as_str(), "thread-child");
    assert_eq!(activities[1].phase(), ActivityLifecyclePhase::Started);
    assert_eq!(activities[1].status(), ActivityStatus::InProgress);
    assert_eq!(activities[1].activity_id(), activities[3].activity_id());
    assert_eq!(activities[3].phase(), ActivityLifecyclePhase::Completed);
    assert_eq!(activities[3].status(), ActivityStatus::Completed);
    assert_eq!(
        activities[1].provider_activity_ref(),
        activities[3].provider_activity_ref()
    );
    assert_eq!(
        activities[1]
            .subagents()
            .next()
            .expect("child lifecycle snapshot is retained")
            .parent(),
        &SubagentParent::Unknown
    );
    assert_eq!(
        activities[1].subagents().next().unwrap().status(),
        SubagentStatus::Running
    );
    assert_eq!(
        activities[3].subagents().next().unwrap().status(),
        SubagentStatus::Completed
    );
    assert!(matches!(activities[2].actor(), ActivityActor::Subagent(_)));
}

#[test]
fn root_lifecycle_remains_root_owned_and_terminal() {
    let (turn, _events) = turn("operation-root", "thread-fixture");
    turn.handle_notification(
        "turn/started",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-root", "status": "inProgress"}
        }),
    )
    .unwrap();
    assert_eq!(
        turn.provider_id.lock().unwrap().as_deref(),
        Some("turn-root")
    );
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-root", "status": "completed"}
        }),
    )
    .unwrap();
    assert!(turn.is_finished());
}

#[test]
fn unknown_cross_operation_mismatched_and_post_terminal_children_fail_closed() {
    let messages = child_lifecycle_messages();
    let (first, _first_events) = turn("operation-first", "thread-fixture");
    let (second, _second_events) = turn("operation-second", "thread-fixture");

    assert_lifecycle_owner_mismatch(
        first
            .handle_notification(method(&messages[1]), &messages[1]["params"])
            .expect_err("unknown child lifecycle is rejected before spawn evidence"),
    );
    first
        .handle_notification(method(&messages[0]), &messages[0]["params"])
        .expect("first operation admits its child");
    assert_lifecycle_owner_mismatch(
        second
            .handle_notification(method(&messages[1]), &messages[1]["params"])
            .expect_err("another operation cannot reuse child lifecycle admission"),
    );
    first
        .handle_notification(method(&messages[1]), &messages[1]["params"])
        .expect("first operation starts its child turn");
    let mismatched = serde_json::json!({
        "threadId": "thread-child",
        "turnId": "turn-other",
        "item": {"id": "child-other", "type": "contextCompaction"}
    });
    assert_child_turn_mismatch(
        first
            .handle_notification("item/completed", &mismatched)
            .expect_err("child activity cannot switch child turn ids"),
    );

    first.finish(TerminalStatus::Completed, CleanupOutcome::NotApplicable);
    assert_child_lifecycle_after_terminal(
        first
            .handle_notification(method(&messages[1]), &messages[1]["params"])
            .expect_err("terminated operation does not retain child admission"),
    );

    let (bounded, _bounded_events) = turn("operation-bounded", "thread-fixture");
    bounded
        .admitted_child_threads
        .lock()
        .unwrap()
        .extend((0..MAX_ADMITTED_CHILD_THREADS).map(|index| format!("existing-child-{index}")));
    let error = bounded
        .handle_notification(method(&messages[0]), &messages[0]["params"])
        .expect_err("operation child admission stays bounded");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.app_server.child_thread_limit_exceeded"
    );
    let admitted = bounded.admitted_child_threads.lock().unwrap();
    assert_eq!(admitted.len(), MAX_ADMITTED_CHILD_THREADS);
    assert!(!admitted.contains("thread-child"));
}

#[test]
fn child_error_does_not_fail_the_root_operation() {
    let messages = child_lifecycle_messages();
    let (turn, _events) = turn("operation-child-error", "thread-fixture");
    turn.handle_notification(method(&messages[0]), &messages[0]["params"])
        .unwrap();
    turn.handle_notification(method(&messages[1]), &messages[1]["params"])
        .unwrap();

    turn.handle_notification(
        "error",
        &serde_json::json!({
            "threadId": "thread-child",
            "turnId": "turn-child",
            "willRetry": true,
            "error": {"message": "redacted fixture"}
        }),
    )
    .expect("known child errors remain observational");
    assert!(!turn.is_finished());
    assert_eq!(
        turn.provider_id.lock().unwrap().as_deref(),
        Some("turn-fixture")
    );

    let child_owned = serde_json::json!({
        "threadId": "thread-child",
        "turnId": "turn-child"
    });
    assert_session_mismatch(
        turn.verify_turn(&child_owned)
            .expect_err("child lifecycle does not grant root turn authority"),
    );
    assert_session_mismatch(
        turn.verify_provider_request(&child_owned)
            .expect_err("child lifecycle does not grant provider-request authority"),
    );
}

#[test]
fn child_failed_completion_does_not_fail_the_root_operation() {
    let messages = child_lifecycle_messages();
    let (turn, _events) = turn("operation-child-failure", "thread-fixture");
    turn.handle_notification(method(&messages[0]), &messages[0]["params"])
        .unwrap();
    turn.handle_notification(method(&messages[1]), &messages[1]["params"])
        .unwrap();

    let failed = serde_json::json!({
        "threadId": "thread-child",
        "turn": {"id": "turn-child", "status": "failed"}
    });
    turn.handle_notification("turn/completed", &failed)
        .expect("child failure remains observational");
    assert!(!turn.is_finished());
    assert!(turn.active_child_turns.lock().unwrap().is_empty());
    assert_eq!(
        turn.provider_id.lock().unwrap().as_deref(),
        Some("turn-fixture")
    );
}

fn turn(name: &str, root_thread: &str) -> (Arc<ActiveTurn>, BoxEventStream) {
    let (turn, events, _callbacks, _terminal) = ActiveTurn::new(
        RuntimeTurnId::new(name).expect("runtime turn id is valid"),
        None,
        BTreeSet::new(),
        None,
        ProviderRequestPolicy::reject_all(),
        root_thread.to_owned(),
        Weak::<RpcConnection>::new(),
        super::TurnObservationMode::Standard,
        None,
    )
    .expect("turn state is valid");
    (turn, events)
}

fn child_lifecycle_messages() -> Vec<Value> {
    CORPUS
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("corpus line is valid"))
        .find(|case| case["case"] == "child-turn-lifecycle")
        .expect("child lifecycle case exists")["messages"]
        .as_array()
        .expect("messages are an array")
        .clone()
}

fn method(message: &Value) -> &str {
    message["method"].as_str().expect("method is text")
}

fn assert_lifecycle_owner_mismatch(error: swallowtail_runtime::RuntimeFailure) {
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.app_server.lifecycle_owner_mismatch"
    );
}

fn assert_child_turn_mismatch(error: swallowtail_runtime::RuntimeFailure) {
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.app_server.child_turn_id_mismatch"
    );
}

fn assert_child_lifecycle_after_terminal(error: swallowtail_runtime::RuntimeFailure) {
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.app_server.child_lifecycle_after_terminal"
    );
}

fn assert_session_mismatch(error: swallowtail_runtime::RuntimeFailure) {
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.app_server.session_id_mismatch"
    );
}

fn strict_turn(
    name: &str,
    root_thread: &str,
    expected_model: &str,
) -> (
    Arc<ActiveTurn>,
    BoxEventStream,
    swallowtail_runtime::TerminalOutcomeFuture,
) {
    let (turn, events, _callbacks, terminal) = ActiveTurn::new(
        RuntimeTurnId::new(name).expect("runtime turn id is valid"),
        None,
        BTreeSet::new(),
        None,
        ProviderRequestPolicy::reject_all(),
        root_thread.to_owned(),
        Weak::<RpcConnection>::new(),
        super::TurnObservationMode::Strict {
            expected_model: expected_model.to_owned(),
        },
        None,
    )
    .expect("strict turn state is valid");
    (turn, events, terminal)
}

#[test]
fn strict_mid_stream_reroute_suppresses_output_and_overrides_completed_status() {
    let (turn, mut events, terminal) =
        strict_turn("strict-reroute", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();

    turn.handle_notification(
        "item/agentMessage/delta",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "itemId": "item-1",
            "delta": "before reroute"
        }),
    )
    .unwrap();
    turn.handle_notification(
        "model/rerouted",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "fromModel": "gpt-6.3-astra",
            "toModel": "gpt-5.3-codex",
            "reason": "highRiskCyberActivity"
        }),
    )
    .unwrap();
    turn.handle_notification(
        "item/agentMessage/delta",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "itemId": "item-1",
            "delta": "after reroute"
        }),
    )
    .unwrap();
    turn.handle_notification(
        "item/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "completedAtMs": 1,
            "item": {"id": "item-1", "type": "agentMessage", "text": "substituted answer"}
        }),
    )
    .unwrap();
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-1", "items": [], "status": "completed"}
        }),
    )
    .unwrap();

    let outcome = block_on(terminal);
    let TerminalStatus::ProviderFailed(diagnostic) = outcome.status() else {
        panic!("rerouted turn must fail closed, got {:?}", outcome.status());
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.codex.app_server.model_rerouted"
    );
    assert_eq!(
        diagnostic.failure_classification().kind(),
        swallowtail_core::FailureKind::ModelUnavailable
    );
    assert!(
        outcome.output().is_none(),
        "substituted output must never be attached to TerminalOutcome"
    );

    let emitted: Vec<_> = block_on(async move {
        let mut out = Vec::new();
        while let Some(event) = events.next().await {
            out.push(event.expect("event is valid"));
        }
        out
    });
    assert!(
        !emitted
            .iter()
            .any(|event| event.kind() == &RuntimeEventKind::OutputAvailable),
        "post-reroute item/completed must not emit OutputAvailable"
    );
    assert!(
        !emitted.iter().any(|event| {
            event.kind() == &RuntimeEventKind::OutputDelta
                && event
                    .content()
                    .is_some_and(|c| c.as_str().contains("after reroute"))
        }),
        "post-reroute delta must not emit OutputDelta"
    );
}

#[test]
fn strict_child_reroute_remains_isolated_while_unrelated_reroute_fails_closed() {
    let messages = child_lifecycle_messages();
    let (turn, _events, terminal) =
        strict_turn("strict-child-reroute", "thread-fixture", "gpt-6.3-astra");
    turn.handle_notification(method(&messages[0]), &messages[0]["params"])
        .unwrap();
    turn.handle_notification(method(&messages[1]), &messages[1]["params"])
        .unwrap();

    // Admitted child reroute is isolated to the child and does not fail root.
    turn.handle_notification(
        "model/rerouted",
        &serde_json::json!({
            "threadId": "thread-child",
            "turnId": "turn-child",
            "fromModel": "gpt-6.3-astra",
            "toModel": "gpt-5.3-codex",
            "reason": "highRiskCyberActivity"
        }),
    )
    .expect("admitted child reroute stays isolated");

    // Child reroute with wrong turnId fails closed.
    assert_child_turn_mismatch(
        turn.handle_notification(
            "model/rerouted",
            &serde_json::json!({
                "threadId": "thread-child",
                "turnId": "turn-wrong-child",
                "fromModel": "gpt-6.3-astra",
                "toModel": "gpt-5.3-codex",
                "reason": "highRiskCyberActivity"
            }),
        )
        .expect_err("child reroute with wrong turnId fails closed"),
    );

    // Unrelated threadId fails closed.
    assert_session_mismatch(
        turn.handle_notification(
            "model/rerouted",
            &serde_json::json!({
                "threadId": "thread-unrelated",
                "turnId": "turn-fixture",
                "fromModel": "gpt-6.3-astra",
                "toModel": "gpt-5.3-codex",
                "reason": "highRiskCyberActivity"
            }),
        )
        .expect_err("unrelated thread reroute fails closed"),
    );

    // Unrelated turnId on root thread fails closed.
    let err = turn
        .handle_notification(
            "model/rerouted",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turnId": "turn-unrelated",
                "fromModel": "gpt-6.3-astra",
                "toModel": "gpt-5.3-codex",
                "reason": "highRiskCyberActivity"
            }),
        )
        .expect_err("unrelated turnId reroute fails closed");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.turn_id_mismatch"
    );

    // Root turn itself completes cleanly with its output.
    turn.handle_notification(
        "item/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-fixture",
            "completedAtMs": 1,
            "item": {"id": "item-root", "type": "agentMessage", "text": "root answer"}
        }),
    )
    .unwrap();
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-fixture", "items": [], "status": "completed"}
        }),
    )
    .unwrap();
    let outcome = block_on(terminal);
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(
        outcome.output().map(|content| content.as_str()),
        Some("root answer")
    );
}

#[test]
fn strict_retryable_error_stays_non_terminal_while_quota_and_entitlement_classify() {
    let (turn, mut events, terminal) =
        strict_turn("strict-retryable", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();
    turn.handle_notification(
        "error",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "willRetry": true,
            "error": {
                "message": "temporary upstream hiccup for user_secret@example.com",
                "codexErrorInfo": "rateLimitExceeded"
            }
        }),
    )
    .expect("retryable error is non-terminal");
    assert!(!turn.is_finished());

    turn.handle_notification(
        "item/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "completedAtMs": 1,
            "item": {"id": "item-1", "type": "agentMessage", "text": "recovered output"}
        }),
    )
    .unwrap();
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-1", "items": [], "status": "completed"}
        }),
    )
    .unwrap();
    let outcome = block_on(terminal);
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(
        outcome.output().map(|content| content.as_str()),
        Some("recovered output")
    );
    let saw_progress = block_on(async move {
        let mut found = false;
        while let Some(event) = events.next().await {
            if event.expect("valid").kind() == &RuntimeEventKind::Progress {
                found = true;
            }
        }
        found
    });
    assert!(saw_progress, "retryable error emits semantic Progress");

    // Quota, rate-limit, and entitlement classification without echoing raw prose.
    let cases = [
        (
            "usageLimitExceeded",
            "swallowtail.codex.app_server.quota_exceeded",
            swallowtail_core::FailureKind::QuotaExhausted,
        ),
        (
            "gatewaySpendLimitExceeded",
            "swallowtail.codex.app_server.quota_exceeded",
            swallowtail_core::FailureKind::QuotaExhausted,
        ),
        (
            "rateLimitExceeded",
            "swallowtail.codex.app_server.rate_limit_exceeded",
            swallowtail_core::FailureKind::RateLimited,
        ),
        (
            "modelNotFound",
            "swallowtail.codex.app_server.entitlement_denied",
            swallowtail_core::FailureKind::ModelUnavailable,
        ),
        (
            "unauthorized",
            "swallowtail.codex.app_server.entitlement_denied",
            swallowtail_core::FailureKind::AuthorizationDenied,
        ),
        (
            "policyCapacityUnavailable",
            "swallowtail.codex.app_server.entitlement_denied",
            swallowtail_core::FailureKind::EntitlementUnavailable,
        ),
    ];
    for (wire_code, expected_code, expected_kind) in cases {
        let (turn, _events, terminal) =
            strict_turn("strict-classify", "thread-fixture", "gpt-6.3-astra");
        turn.set_provider_id("turn-1").unwrap();
        turn.handle_notification(
            "error",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turnId": "turn-1",
                "willRetry": false,
                "error": {
                    "message": "SENSITIVE_PROVIDER_DETAIL_alice@example.com",
                    "codexErrorInfo": wire_code,
                    "additionalDetails": "org_secret_123"
                }
            }),
        )
        .unwrap();
        turn.handle_notification(
            "turn/completed",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turn": {"id": "turn-1", "items": [], "status": "failed"}
            }),
        )
        .unwrap();
        let outcome = block_on(terminal);
        let TerminalStatus::ProviderFailed(diagnostic) = outcome.status() else {
            panic!("expected ProviderFailed for {wire_code}");
        };
        assert_eq!(diagnostic.code(), expected_code, "wire_code={wire_code}");
        assert_eq!(
            diagnostic.failure_classification().kind(),
            expected_kind,
            "wire_code={wire_code}"
        );
        assert!(!diagnostic.message().contains("SENSITIVE_PROVIDER_DETAIL"));
        assert!(!diagnostic.message().contains("alice@example.com"));
        assert!(!diagnostic.message().contains("org_secret_123"));
        assert!(outcome.output().is_none());
    }
}

#[test]
fn strict_interruption_missing_terminal_duplicate_terminal_and_account_invalidation() {
    // 1. Unsolicited provider interruption vs caller cancellation.
    let (turn, _events, terminal) =
        strict_turn("strict-interrupted", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();
    turn.handle_notification(
        "item/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "completedAtMs": 1,
            "item": {"id": "item-1", "type": "agentMessage", "text": "partial"}
        }),
    )
    .unwrap();
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-1", "items": [], "status": "interrupted"}
        }),
    )
    .unwrap();
    let outcome = block_on(terminal);
    let TerminalStatus::ProviderFailed(diagnostic) = outcome.status() else {
        panic!("unsolicited interruption must be ProviderFailed");
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.codex.app_server.turn_interrupted"
    );
    assert!(outcome.output().is_none());

    // Duplicate terminal notification on finished turn fails closed.
    let dup = turn
        .handle_notification(
            "turn/completed",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turn": {"id": "turn-1", "items": [], "status": "completed"}
            }),
        )
        .expect_err("duplicate turn/completed fails closed");
    assert_eq!(
        dup.diagnostic().code(),
        "swallowtail.codex.app_server.duplicate_terminal_notification"
    );

    // 2. Missing terminal evidence on pump disconnect drops buffered output.
    let (turn, _events, terminal) =
        strict_turn("strict-missing-terminal", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();
    turn.handle_notification(
        "item/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "completedAtMs": 1,
            "item": {"id": "item-1", "type": "agentMessage", "text": "unconfirmed"}
        }),
    )
    .unwrap();
    turn.finish_on_pump_end(
        TerminalStatus::HostFailed(swallowtail_core::SafeDiagnostic::new(
            "swallowtail.codex.app_server.connection_ended",
            "ended",
        )),
        CleanupOutcome::Clean,
    );
    let outcome = block_on(terminal);
    let TerminalStatus::HostFailed(diagnostic) = outcome.status() else {
        panic!("missing terminal must fail as HostFailed");
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.codex.app_server.missing_terminal_evidence"
    );
    assert!(outcome.output().is_none());

    // 3. Account invalidation while active fails closed without exposing identifiers.
    let (turn, _events, terminal) =
        strict_turn("strict-account-invalid", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();
    turn.handle_notification(
        "account/updated",
        &serde_json::json!({
            "authMode": "apikey",
            "planType": "team",
            "email": "alice.private@example.com",
            "userId": "user_secret_01J"
        }),
    )
    .unwrap();
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-1", "items": [], "status": "completed"}
        }),
    )
    .unwrap();
    let outcome = block_on(terminal);
    let TerminalStatus::ProviderFailed(diagnostic) = outcome.status() else {
        panic!("active account invalidation must fail closed");
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.codex.app_server.account_invalidated"
    );
    assert!(!diagnostic.message().contains("alice.private@example.com"));
    assert!(!diagnostic.message().contains("user_secret_01J"));
    assert!(outcome.output().is_none());

    // 4. Malformed account/updated while active fails immediately without identifiers.
    let (turn, _events, _terminal) = strict_turn(
        "strict-account-malformed",
        "thread-fixture",
        "gpt-6.3-astra",
    );
    turn.set_provider_id("turn-1").unwrap();
    let decode_err = turn
        .handle_notification(
            "account/updated",
            &serde_json::json!({
                "authMode": "unknownFutureMode",
                "email": "bob.private@example.com"
            }),
        )
        .expect_err("malformed account/updated fails immediately");
    assert_eq!(
        decode_err.diagnostic().code(),
        "swallowtail.codex.app_server.account_invalidation_decode_failed"
    );
    assert!(
        !decode_err
            .diagnostic()
            .message()
            .contains("bob.private@example.com")
    );
}

#[test]
fn strict_rejects_malformed_turn_completed_missing_items_and_preserves_caller_stop_precedence() {
    // 1. Missing turn.items fails closed instead of releasing buffered output.
    let (turn, _events, _terminal) =
        strict_turn("strict-missing-items", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();
    turn.handle_notification(
        "item/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "completedAtMs": 1,
            "item": {"id": "item-1", "type": "agentMessage", "text": "unconfirmed"}
        }),
    )
    .unwrap();
    let err = turn
        .handle_notification(
            "turn/completed",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turn": {"id": "turn-1", "status": "completed"}
            }),
        )
        .expect_err("turn/completed without items array must fail closed");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.malformed_notification"
    );
    assert!(!turn.is_finished());

    // 2. Non-array turn.items also fails closed.
    let err = turn
        .handle_notification(
            "turn/completed",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turn": {"id": "turn-1", "items": "not-an-array", "status": "completed"}
            }),
        )
        .expect_err("turn/completed with non-array items must fail closed");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.malformed_notification"
    );

    // 3. Caller cancellation with latched reroute resolves to Cancelled with output == None.
    let (turn, _events, terminal) =
        strict_turn("strict-cancel-latched", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();
    turn.handle_notification(
        "model/rerouted",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "fromModel": "gpt-6.3-astra",
            "toModel": "gpt-5.3-codex",
            "reason": "highRiskCyberActivity"
        }),
    )
    .unwrap();
    turn.mark_cancelled();
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-1", "items": [], "status": "interrupted"}
        }),
    )
    .unwrap();
    let outcome = block_on(terminal);
    assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
    assert!(outcome.output().is_none());

    // 4. Caller deadline with latched error resolves to TimedOut with output == None.
    let (turn, _events, terminal) =
        strict_turn("strict-timeout-latched", "thread-fixture", "gpt-6.3-astra");
    turn.set_provider_id("turn-1").unwrap();
    turn.handle_notification(
        "error",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turnId": "turn-1",
            "willRetry": false,
            "error": {"message": "limit", "codexErrorInfo": "usageLimitExceeded"}
        }),
    )
    .unwrap();
    turn.mark_timed_out();
    turn.handle_notification(
        "turn/completed",
        &serde_json::json!({
            "threadId": "thread-fixture",
            "turn": {"id": "turn-1", "items": [], "status": "interrupted"}
        }),
    )
    .unwrap();
    let outcome = block_on(terminal);
    assert_eq!(outcome.status(), &TerminalStatus::TimedOut);
    assert!(outcome.output().is_none());
}

#[test]
fn strict_suppresses_phased_assistant_activity_after_reroute_and_account_invalidation() {
    for trigger in ["reroute", "account_invalidation"] {
        let (turn, mut events, terminal) = strict_turn(
            &format!("strict-activity-{trigger}"),
            "thread-fixture",
            "gpt-6.3-astra",
        );
        turn.set_provider_id("turn-1").unwrap();
        turn.handle_notification(
            "item/started",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turnId": "turn-1",
                "item": {
                    "id": "item-phased",
                    "type": "agentMessage",
                    "phase": "final_answer",
                    "text": ""
                }
            }),
        )
        .unwrap();
        if trigger == "reroute" {
            turn.handle_notification(
                "model/rerouted",
                &serde_json::json!({
                    "threadId": "thread-fixture",
                    "turnId": "turn-1",
                    "fromModel": "gpt-6.3-astra",
                    "toModel": "gpt-5.3-codex",
                    "reason": "highRiskCyberActivity"
                }),
            )
            .unwrap();
        } else {
            turn.handle_notification(
                "account/updated",
                &serde_json::json!({
                    "authMode": "apikey",
                    "planType": "team"
                }),
            )
            .unwrap();
        }
        turn.handle_notification(
            "item/agentMessage/delta",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turnId": "turn-1",
                "itemId": "item-phased",
                "delta": "leaked-delta-text"
            }),
        )
        .unwrap();
        turn.handle_notification(
            "item/completed",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turnId": "turn-1",
                "completedAtMs": 1,
                "item": {
                    "id": "item-phased",
                    "type": "agentMessage",
                    "phase": "final_answer",
                    "text": "leaked-final-text"
                }
            }),
        )
        .unwrap();
        turn.handle_notification(
            "turn/completed",
            &serde_json::json!({
                "threadId": "thread-fixture",
                "turn": {"id": "turn-1", "items": [], "status": "completed"}
            }),
        )
        .unwrap();

        let outcome = block_on(terminal);
        assert!(matches!(
            outcome.status(),
            TerminalStatus::ProviderFailed(_)
        ));
        assert!(outcome.output().is_none());

        let emitted: Vec<_> = block_on(async move {
            let mut out = Vec::new();
            while let Some(event) = events.next().await {
                out.push(event.expect("valid event"));
            }
            out
        });
        for event in emitted {
            if let RuntimeEventKind::Activity(activity) = event.kind()
                && let Some(content) = activity.content()
            {
                let text = content.content().as_str();
                assert!(
                    !text.contains("leaked-delta-text") && !text.contains("leaked-final-text"),
                    "activity event leaked assistant text after {trigger}: {text}"
                );
            }
        }
    }
}
