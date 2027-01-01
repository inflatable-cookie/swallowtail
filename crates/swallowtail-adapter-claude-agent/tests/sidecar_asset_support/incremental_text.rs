use crate::sidecar_asset_support::{SidecarProcess, real_driver::Fixture};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_SIDECAR_SOURCE, ClaudeAgentSdkPreparedSession, ClaudeAgentSdkSessionProfile,
    prepare_claude_agent_sdk_session,
};
use swallowtail_core::{ActivityUnknownEventPosture, SessionProviderStatePolicy};
use swallowtail_runtime::{
    ActivityKind, ActivityLifecyclePhase, ActivityStatus, BoxEventStream, CallbackPayload,
    CallbackRequestKind, CallbackResponse, CallbackResult, ProviderObservation, RequestId,
    RuntimeEvent, RuntimeEventKind, SessionOptions, TerminalStatus, TokenUsage, TurnHandle,
};
use swallowtail_testkit::assert_observable_activity_trace;

const SDK: &str = "0.3.337";
const EXTENSION_AXIS: &str = "claude-agent.sdk.sidecar-extension";
const EXTENSION_VERSION: &str = "claude-agent.sdk.incremental-text-v1";

fn selected(fixture: &Fixture) -> ClaudeAgentSdkPreparedSession {
    prepare_claude_agent_sdk_session(
        fixture.preparation(SDK).with_incremental_text(),
        SessionOptions::default(),
    )
    .unwrap()
}

fn event(stream: &mut BoxEventStream) -> Option<RuntimeEvent> {
    block_on(stream.next()).transpose().unwrap()
}

fn output(stream: &mut BoxEventStream) -> String {
    let mut output = String::new();
    while let Some(item) = event(stream) {
        if matches!(item.kind(), RuntimeEventKind::OutputDelta) {
            output.push_str(item.content().unwrap().as_str());
        }
    }
    output
}

fn status(turn: &mut dyn TurnHandle) -> TerminalStatus {
    block_on(turn.take_terminal_outcome().unwrap())
        .status()
        .clone()
}

fn options(fixture: &Fixture) -> Value {
    let path = fixture.root().join("observations.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn gated_text_tool_denial_and_next_turn_use_the_real_prepared_route() {
    let fixture = Fixture::new("incremental-text", SDK);
    let selected = selected(&fixture);
    let restricted =
        prepare_claude_agent_sdk_session(fixture.preparation(SDK), SessionOptions::default())
            .unwrap();
    assert_ne!(selected.session_profile(), restricted.session_profile());
    let partial_activity = selected.evidence().observable_activity();
    let ordinary_activity = restricted.evidence().observable_activity();
    assert_eq!(
        partial_activity.capability_requirement(),
        ordinary_activity.capability_requirement(),
    );
    assert!(
        partial_activity
            .interface_basis()
            .any(|basis| basis.axis().as_str() == EXTENSION_AXIS)
    );
    assert!(
        !ordinary_activity
            .interface_basis()
            .any(|basis| basis.axis().as_str() == EXTENSION_AXIS)
    );
    let versions = |prepared: &ClaudeAgentSdkPreparedSession| {
        prepared
            .plan()
            .interface_versions()
            .cloned()
            .collect::<Vec<_>>()
    };
    let selected_versions = versions(&selected);
    let restricted_versions = versions(&restricted);
    assert_eq!(selected_versions.len(), restricted_versions.len() + 1);
    assert!(selected_versions.iter().any(|binding| {
        binding.axis().as_str() == EXTENSION_AXIS && binding.version().as_str() == EXTENSION_VERSION
    }));
    assert!(
        restricted_versions
            .iter()
            .all(|binding| selected_versions.contains(binding))
    );

    for (driver_input, plan_input) in [(&selected, &restricted), (&restricted, &selected)] {
        let driver = driver_input.low_level_driver();
        let Err(error) = block_on(driver.open_route_session(
            plan_input.plan().clone(),
            plan_input.request().clone(),
            fixture.services.clone(),
        )) else {
            panic!("profile and plan must agree on incremental text");
        };
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.version_incompatible"
        );
        assert!(!fixture.root().join("observations.json").exists());
    }

    let mut session = block_on(selected.open_session(fixture.services.clone())).unwrap();
    assert!(session.resume_binding().is_none());
    let observed = options(&fixture);
    assert_eq!(observed["options"]["includePartialMessages"], true);
    assert_eq!(observed["options"]["settingSources"], json!([]));
    assert_eq!(observed["options"]["permissionMode"], "default");
    assert_eq!(observed["options"]["persistSession"], false);
    let mut turn = fixture.start(&mut *session, "turn-1", "stream");
    let mut stream = turn.take_events().unwrap();
    let mut events = Vec::new();
    let first = loop {
        let item = event(&mut stream).expect("first fragment precedes the gated snapshot");
        events.push(item.clone());
        if matches!(item.kind(), RuntimeEventKind::OutputDelta) {
            break item.content().unwrap().as_str().to_owned();
        }
    };
    assert_eq!(first, "Firs");
    fixture.release("first-visible");

    let mut callbacks = turn.take_callbacks().unwrap();
    let mut requests = callbacks.take_requests().unwrap();
    let request = block_on(requests.next()).unwrap().unwrap();
    let CallbackRequestKind::Extension(extension) = request.kind() else {
        panic!("expected ordinary SDK canUseTool callback");
    };
    assert_eq!(
        extension.namespace().as_str(),
        "claude-agent-sdk/can-use-tool"
    );
    assert_eq!(extension.payload(), br#"{"toolName":"Read"}"#);
    block_on(callbacks.responder().respond(CallbackResponse::new(
        request.callback_id().clone(),
        turn.turn_id().clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"decision":"deny"}"#.to_vec(), 4096).unwrap(),
        ),
    )))
    .unwrap();

    let mut text = first;
    let mut activities = Vec::new();
    let mut usage = Vec::new();
    let mut callback_count = 0;
    while let Some(item) = event(&mut stream) {
        match item.kind() {
            RuntimeEventKind::OutputDelta => text.push_str(item.content().unwrap().as_str()),
            RuntimeEventKind::Activity(activity)
                if activity.kind() == &ActivityKind::ProviderOwnedTool =>
            {
                assert_eq!(
                    activity
                        .provider_activity_ref()
                        .unwrap()
                        .as_provider_value(),
                    "call-1"
                );
                assert!(activity.content().is_none());
                activities.push((
                    activity.activity_id().clone(),
                    activity.phase(),
                    activity.status(),
                    text.clone(),
                ));
            }
            RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(snapshot)) => {
                usage.push(*snapshot)
            }
            RuntimeEventKind::CallbackRequested(_) => callback_count += 1,
            _ => {}
        }
        events.push(item);
    }
    assert_observable_activity_trace(partial_activity, &events);
    assert!(events.iter().any(|item| matches!(item.kind(), RuntimeEventKind::Activity(activity)
        if activity.kind() == &ActivityKind::AssistantMessage && activity.phase() == ActivityLifecyclePhase::Updated)));
    assert_eq!(text, "First text after tool");
    assert_eq!(activities.len(), 2);
    assert_eq!(activities[0].0, activities[1].0);
    assert_eq!(activities[0].1, ActivityLifecyclePhase::Started);
    assert_eq!(activities[1].1, ActivityLifecyclePhase::Completed);
    assert_eq!(activities[1].2, ActivityStatus::Failed);
    assert!(activities.iter().all(|item| item.3 == "First text "));
    assert_eq!(callback_count, 1);
    assert_eq!(options(&fixture)["admissions"]["Read"], "deny");
    assert_eq!(
        usage,
        [TokenUsage::new(Some(21), Some(5)).with_cache_tokens(Some(8), Some(9))]
    );
    assert_eq!(status(&mut *turn), TerminalStatus::Completed);
    let _ = block_on(turn.close());

    let mut turn = fixture.start(&mut *session, "turn-2", "stream");
    assert_eq!(output(&mut turn.take_events().unwrap()), "second turn");
    assert_eq!(status(&mut *turn), TerminalStatus::Completed);
    let _ = block_on(turn.close());
    fixture.close(session);

    let control = Fixture::new("incremental-text", SDK);
    let control_prepared =
        prepare_claude_agent_sdk_session(control.preparation(SDK), SessionOptions::default())
            .unwrap();
    let mut session = block_on(control_prepared.open_session(control.services.clone())).unwrap();
    assert_eq!(
        options(&control)["options"]["includePartialMessages"],
        false
    );
    let mut turn = control.start(&mut *session, "control", "stream");
    let mut control_stream = turn.take_events().unwrap();
    let mut control_events = Vec::new();
    while let Some(item) = event(&mut control_stream) {
        control_events.push(item);
    }
    assert_observable_activity_trace(
        control_prepared.evidence().observable_activity(),
        &control_events,
    );
    let text = control_events
        .iter()
        .filter(|item| matches!(item.kind(), RuntimeEventKind::OutputDelta))
        .map(|item| item.content().unwrap().as_str())
        .collect::<Vec<_>>();
    assert_eq!(text, ["complete only"]);
    assert_eq!(status(&mut *turn), TerminalStatus::Completed);
    let _ = block_on(turn.close());
    control.close(session);
}

#[test]
fn incremental_text_keeps_explicit_persistence_and_existing_resume_binding() {
    let fixture = Fixture::new("incremental-text", SDK);
    let persistent = || {
        prepare_claude_agent_sdk_session(
            fixture
                .preparation(SDK)
                .with_incremental_text()
                .with_session_profile(
                    ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true),
                ),
            SessionOptions::default(),
        )
        .unwrap()
    };
    let prepared = persistent();
    assert_eq!(
        prepared.request().provider_state_policy(),
        Some(SessionProviderStatePolicy::DurableProviderSessionPreserved)
    );
    let mut session = block_on(prepared.open_session(fixture.services.clone())).unwrap();
    assert_eq!(options(&fixture)["options"]["persistSession"], true);
    assert_eq!(options(&fixture)["options"]["includePartialMessages"], true);
    let mut turn = fixture.start(&mut *session, "persistent", "fallback");
    assert_eq!(output(&mut turn.take_events().unwrap()), "complete only");
    assert_eq!(status(&mut *turn), TerminalStatus::Completed);
    let _ = block_on(turn.close());
    let binding = session
        .resume_binding()
        .expect("persistent session issued a binding")
        .clone();
    fixture.close(session);

    let prepared = persistent();
    let mut resumed = block_on(
        prepared
            .resume_session(
                RequestId::new("resume-incremental").unwrap(),
                binding.clone(),
                fixture.services.clone(),
            )
            .unwrap(),
    )
    .unwrap();
    let observed = options(&fixture);
    assert_eq!(observed["options"]["persistSession"], true);
    assert_eq!(observed["options"]["includePartialMessages"], true);
    assert_eq!(
        observed["options"]["resume"],
        binding.provider_session_ref().as_provider_value()
    );
    assert_eq!(observed["queryInputCalls"], 0);
    let mut turn = fixture.start(&mut resumed, "resumed", "fallback");
    assert_eq!(output(&mut turn.take_events().unwrap()), "complete only");
    assert_eq!(status(&mut *turn), TerminalStatus::Completed);
    let _ = block_on(turn.close());
    fixture.close(Box::new(resumed));
}

#[test]
fn fallback_bounds_and_cancelled_fragments_are_turn_scoped() {
    let fixture = Fixture::new("incremental-text", SDK);
    let mut session = block_on(selected(&fixture).open_session(fixture.services.clone())).unwrap();
    for (id, scenario, expected) in [
        ("fallback", "fallback", "complete only".to_owned()),
        ("bound", "bound", "a".repeat(65535)),
    ] {
        let mut turn = fixture.start(&mut *session, id, scenario);
        assert_eq!(output(&mut turn.take_events().unwrap()), expected);
        assert_eq!(status(&mut *turn), TerminalStatus::Completed);
        let _ = block_on(turn.close());
    }

    let mut turn = fixture.start(&mut *session, "cancel", "cancel");
    let mut stream = turn.take_events().unwrap();
    loop {
        let item = event(&mut stream).unwrap();
        if matches!(item.kind(), RuntimeEventKind::OutputDelta) {
            assert_eq!(item.content().unwrap().as_str(), "before interrup");
            break;
        }
    }
    block_on(turn.cancellation().request()).unwrap();
    assert!(output(&mut stream).is_empty());
    assert_eq!(status(&mut *turn), TerminalStatus::Cancelled);
    let _ = block_on(turn.close());

    let mut successor = fixture.start(&mut *session, "successor", "stream");
    assert_eq!(output(&mut successor.take_events().unwrap()), "second turn");
    assert_eq!(status(&mut *successor), TerminalStatus::Completed);
    let _ = block_on(successor.close());
    fixture.close(session);
}

#[test]
fn invalid_active_text_fails_closed() {
    for (scenario, expected_text) in [
        ("malformed", ""),
        ("unknown", ""),
        ("divergent", "prefi"),
        ("missing-snapshot", "prefi"),
        ("pending-whitespace", ""),
        ("unstarted-delta", ""),
        ("unstarted-stop", ""),
        ("cross-message-snapshot", "prefi"),
    ] {
        let fixture = Fixture::new("incremental-text", SDK);
        let prepared = selected(&fixture);
        assert_eq!(
            prepared
                .evidence()
                .observable_activity()
                .unknown_event_posture(),
            ActivityUnknownEventPosture::FailClosed
        );
        let mut session = block_on(prepared.open_session(fixture.services.clone())).unwrap();
        let mut turn = fixture.start(&mut *session, "turn-1", scenario);
        let mut stream = turn.take_events().unwrap();
        let mut visible = String::new();
        while let Some(Ok(item)) = block_on(stream.next()) {
            if let RuntimeEventKind::Activity(activity) = item.kind() {
                assert!(
                    prepared
                        .evidence()
                        .observable_activity()
                        .kind(activity.kind().class())
                        .is_some()
                );
            }
            if matches!(item.kind(), RuntimeEventKind::OutputDelta) {
                visible.push_str(item.content().unwrap().as_str());
            }
        }
        assert_eq!(visible, expected_text, "{scenario}");
        let TerminalStatus::RuntimeFailed(diagnostic) = status(&mut *turn) else {
            panic!("{scenario} should fail on sidecar protocol drift");
        };
        assert_eq!(
            diagnostic.code(),
            "swallowtail.claude-agent.sdk.sidecar_terminated",
            "{scenario}"
        );
        assert!(
            diagnostic
                .message()
                .contains("sidecar_terminated: unknown_message"),
            "{scenario}"
        );
        let _ = block_on(turn.close());
        fixture.close(session);
    }
}

#[test]
fn unsupported_selection_and_a_mismatched_sidecar_fail_before_prompt() {
    let mut raw = SidecarProcess::start_package_native_pair(SDK, "2.1.337");
    let response = raw.command(
        "open",
        "open",
        json!({
            "cwd": raw.cwd(),
            "model": "m-1",
            "expectedSdkVersion": SDK,
            "expectedNativeVersion": "2.1.337",
            "sidecarExtension": "claude-agent.sdk.incremental-text-v2",
        }),
    );
    assert_eq!(response["success"], false);
    assert!(!raw.sdk_was_constructed());

    let fixture = Fixture::new("incremental-text", SDK);
    for sdk in ["0.3.293", "0.3.356"] {
        let failure = prepare_claude_agent_sdk_session(
            fixture.preparation(sdk).with_incremental_text(),
            SessionOptions::default(),
        )
        .err()
        .unwrap();
        assert_eq!(
            failure.diagnostic().safe().code(),
            "swallowtail.claude-agent.sdk.preparation.incremental_text_unsupported"
        );
    }
    assert!(!fixture.root().join("observations.json").exists());

    for echo in ["{ sidecarExtension: \"mismatch\" }", "{}"] {
        let source = CLAUDE_AGENT_SDK_SIDECAR_SOURCE.replace(
            "...extensions,",
            &format!(
                "...Object.fromEntries(Object.entries(extensions).filter(([k]) => k !== \"sidecarExtension\")), ...{echo},"
            ),
        );
        assert_ne!(source, CLAUDE_AGENT_SDK_SIDECAR_SOURCE);
        let fixture = Fixture::with_sidecar("incremental-text", SDK, &source);
        let error = block_on(selected(&fixture).open_session(fixture.services.clone()))
            .err()
            .unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.open_mismatch"
        );
        assert_eq!(options(&fixture)["queryInputCalls"], 0);
    }
}
