//! Provider-free opening-effort selection and confirmation proofs.

use crate::host_id;
use crate::sdk_support::{
    SdkFixtureHost, SdkScenario, cleanup_request, prepared_session_for, turn_request,
};
use futures_executor::block_on;
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkEffort, ClaudeAgentSdkEffortOutcome, ClaudeAgentSdkSessionProfile,
};
use swallowtail_core::ReasoningMode;
use swallowtail_runtime::{InteractiveSessionHandle, SessionReasoningEffort};

fn finish_turn(
    session: &mut swallowtail_adapter_claude_agent::sdk::ClaudeAgentSdkSessionHandle,
    services: swallowtail_runtime::HostServices,
) {
    let mut turn = block_on(session.start_turn(turn_request("turn-1", "read it"), services))
        .expect("first turn starts");
    let _ = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    let _ = block_on(turn.close());
}

#[test]
fn the_profile_admits_exactly_the_five_sdk_effort_levels() {
    for (value, effort) in [
        ("low", ClaudeAgentSdkEffort::Low),
        ("medium", ClaudeAgentSdkEffort::Medium),
        ("high", ClaudeAgentSdkEffort::High),
        ("xhigh", ClaudeAgentSdkEffort::XHigh),
        ("max", ClaudeAgentSdkEffort::Max),
    ] {
        assert_eq!(
            ClaudeAgentSdkEffort::parse(value).expect("admitted effort"),
            effort
        );
        assert_eq!(effort.as_str(), value);
    }
    assert!(ClaudeAgentSdkEffort::parse("ultracode").is_err());
}

#[test]
fn effort_is_confirmed_from_first_turn_init_when_reported() {
    let host = host_id("claude-agent-sdk.fixture.effort-confirmed");
    let fixture = SdkFixtureHost::new(SdkScenario::EffortConfirmed);
    let profile = ClaudeAgentSdkSessionProfile::read_only().with_effort(ClaudeAgentSdkEffort::High);
    let prepared = prepared_session_for(host.clone(), profile);
    let services = fixture.services(host);
    let cleanup_services = services.clone();
    let mut session = block_on(prepared.open_route_session(services.clone())).expect("opens");
    assert_eq!(
        session.effort(),
        ClaudeAgentSdkEffortOutcome::RequestedOnly(ClaudeAgentSdkEffort::High)
    );
    assert_eq!(
        session.reasoning_effort(),
        Some(SessionReasoningEffort::Requested(
            ReasoningMode::new("high").expect("valid mode")
        ))
    );
    finish_turn(&mut session, services);
    assert_eq!(
        session.effort(),
        ClaudeAgentSdkEffortOutcome::Confirmed(ClaudeAgentSdkEffort::High)
    );
    assert_eq!(
        session.reasoning_effort(),
        Some(SessionReasoningEffort::Confirmed(
            ReasoningMode::new("high").expect("valid mode")
        ))
    );
    let _ = block_on(Box::new(session).close(cleanup_request(), cleanup_services));
}

#[test]
fn effort_without_init_evidence_stays_requested_only() {
    let host = host_id("claude-agent-sdk.fixture.effort-unconfirmed");
    let fixture = SdkFixtureHost::new(SdkScenario::Complete);
    let profile = ClaudeAgentSdkSessionProfile::read_only().with_effort(ClaudeAgentSdkEffort::Max);
    let prepared = prepared_session_for(host.clone(), profile);
    let services = fixture.services(host);
    let cleanup_services = services.clone();
    let mut session = block_on(prepared.open_route_session(services.clone())).expect("opens");
    assert_eq!(
        session.effort(),
        ClaudeAgentSdkEffortOutcome::RequestedOnly(ClaudeAgentSdkEffort::Max)
    );
    finish_turn(&mut session, services);
    assert_eq!(
        session.effort(),
        ClaudeAgentSdkEffortOutcome::RequestedOnly(ClaudeAgentSdkEffort::Max)
    );
    let _ = block_on(Box::new(session).close(cleanup_request(), cleanup_services));
}

#[test]
fn default_profile_omits_effort_from_the_open_wire() {
    let host = host_id("claude-agent-sdk.fixture.effort-default");
    let fixture = SdkFixtureHost::new(SdkScenario::Complete);
    let prepared = crate::sdk_support::prepared_session(host.clone());
    let services = fixture.services(host);
    let cleanup_services = services.clone();
    let session = block_on(prepared.open_route_session(services)).expect("opens");
    let open = fixture
        .inputs()
        .into_iter()
        .find(|input| input["command"] == "open")
        .expect("open command exists");
    assert!(open["params"].get("effort").is_none());
    assert_eq!(session.effort(), ClaudeAgentSdkEffortOutcome::NotRequested);
    assert_eq!(session.reasoning_effort(), None);
    let _ = block_on(Box::new(session).close(cleanup_request(), cleanup_services));
}

#[test]
fn portable_session_options_select_effort_without_adapter_side_channel() {
    let host = host_id("claude-agent-sdk.fixture.portable-effort");
    let fixture = SdkFixtureHost::new(SdkScenario::EffortConfirmed);
    let options = swallowtail_runtime::SessionOptions::default()
        .with_reasoning_mode(ReasoningMode::new("high").expect("valid mode"));
    let prepared = crate::sdk_support::prepared_session_with(host.clone(), options)
        .expect("portable reasoning mode prepares");
    assert!(
        prepared
            .plan()
            .requirements()
            .capabilities()
            .any(|required| {
                required.capability() == swallowtail_core::Capability::ReasoningSelection
                    && required.constraints().collect::<Vec<_>>()
                        == [&swallowtail_core::CapabilityConstraint::ReasoningMode(
                            ReasoningMode::new("high").expect("valid mode"),
                        )]
            }),
        "portable reasoning preparation must bind the exact ReasoningSelection constraint in the plan"
    );
    let services = fixture.services(host);
    let cleanup_services = services.clone();
    let mut session = block_on(prepared.open_session(services.clone())).expect("opens");
    assert_eq!(
        session.reasoning_effort(),
        Some(SessionReasoningEffort::Requested(
            ReasoningMode::new("high").expect("valid mode")
        ))
    );
    let mut turn = block_on(session.start_turn(turn_request("turn-1", "read it"), services))
        .expect("first turn starts");
    let _ = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome exists"),
    );
    let _ = block_on(turn.close());
    assert_eq!(
        session.reasoning_effort(),
        Some(SessionReasoningEffort::Confirmed(
            ReasoningMode::new("high").expect("valid mode")
        ))
    );
    let unsupported =
        block_on(session.set_reasoning_effort(ReasoningMode::new("low").expect("valid mode")))
            .expect_err("mid-session effort change is unsupported on Claude Agent SDK");
    assert_eq!(
        unsupported.diagnostic().code(),
        "swallowtail.reasoning_effort_selection_unsupported"
    );
    let _ = block_on(session.close(cleanup_request(), cleanup_services));
}

#[test]
fn portable_session_options_reject_unknown_or_conflicting_effort() {
    let host = host_id("claude-agent-sdk.fixture.portable-effort-reject");
    let unknown = swallowtail_runtime::SessionOptions::default()
        .with_reasoning_mode(ReasoningMode::new("ultracode").expect("valid mode"));
    let Err(unknown_err) = crate::sdk_support::prepared_session_with(host.clone(), unknown) else {
        panic!("unknown effort must fail preparation");
    };
    assert_eq!(
        unknown_err.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.effort_unknown"
    );

    let conflict_options = swallowtail_runtime::SessionOptions::default()
        .with_reasoning_mode(ReasoningMode::new("high").expect("valid mode"));
    let Err(conflict_err) = swallowtail_adapter_claude_agent::sdk::prepare_claude_agent_sdk_session(
        crate::sdk_support::preparation(host).with_session_profile(
            ClaudeAgentSdkSessionProfile::read_only().with_effort(ClaudeAgentSdkEffort::Low),
        ),
        conflict_options,
    ) else {
        panic!("conflicting effort must fail preparation");
    };
    assert_eq!(
        conflict_err.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.preparation.effort_conflict"
    );
}

#[test]
fn open_and_resume_reject_missing_or_mismatched_reasoning_plan_constraints_before_provider_work() {
    use swallowtail_runtime::InteractiveSessionDriver;

    let host = host_id("claude-agent-sdk.fixture.reasoning-plan-enforcement");
    let fixture = SdkFixtureHost::new(SdkScenario::EffortConfirmed);
    let services = fixture.services(host.clone());

    let unprepared_plan = crate::sdk_support::prepared_session(host.clone())
        .plan()
        .clone();
    let high_options = swallowtail_runtime::SessionOptions::default()
        .with_reasoning_mode(ReasoningMode::new("high").expect("valid mode"));
    let low_prepared = crate::sdk_support::prepared_session_with(
        host.clone(),
        swallowtail_runtime::SessionOptions::default()
            .with_reasoning_mode(ReasoningMode::new("low").expect("valid mode")),
    )
    .expect("low reasoning prepares");
    let low_plan = low_prepared.plan().clone();
    let driver = low_prepared.low_level_driver();

    // Missing ReasoningSelection in plan fails closed before provider work.
    let missing_req = swallowtail_runtime::OpenSessionRequest::from_plan(
        &unprepared_plan,
        swallowtail_runtime::RequestId::new("open-missing-reasoning").expect("valid"),
        swallowtail_runtime::WorkingResourceRef::new("claude-agent-sdk.fixture.workspace")
            .expect("valid"),
        Some(swallowtail_runtime::Deadline::at(
            swallowtail_runtime::MonotonicInstant::from_ticks(10_000),
        )),
    )
    .expect("request builds")
    .with_options(high_options.clone());
    let err = block_on(driver.open_session(unprepared_plan, missing_req, services.clone()))
        .err()
        .expect("missing ReasoningSelection plan constraint must fail open");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.request_plan_mismatch"
    );

    // Mismatched ReasoningMode (plan bound to low, request asks for high) fails closed before provider work.
    let mismatched_req = swallowtail_runtime::OpenSessionRequest::from_plan(
        &low_plan,
        swallowtail_runtime::RequestId::new("open-mismatched-reasoning").expect("valid"),
        swallowtail_runtime::WorkingResourceRef::new("claude-agent-sdk.fixture.workspace")
            .expect("valid"),
        Some(swallowtail_runtime::Deadline::at(
            swallowtail_runtime::MonotonicInstant::from_ticks(10_000),
        )),
    )
    .expect("request builds")
    .with_options(high_options.clone());
    let err = block_on(driver.open_session(low_plan.clone(), mismatched_req, services.clone()))
        .err()
        .expect("mismatched ReasoningMode plan constraint must fail open");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.request_plan_mismatch"
    );

    // Resume with mismatched ReasoningMode (plan bound to low, resume asks for high) fails closed before provider work.
    let persistent_low = swallowtail_adapter_claude_agent::sdk::prepare_claude_agent_sdk_session(
        crate::sdk_support::preparation(host.clone()).with_session_profile(
            ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true),
        ),
        swallowtail_runtime::SessionOptions::default()
            .with_reasoning_mode(ReasoningMode::new("low").expect("valid mode")),
    )
    .expect("persistent low prepares");
    let persistent_low_plan = persistent_low.plan().clone();
    let persistent_driver = persistent_low.low_level_driver();
    let binding = swallowtail_runtime::SessionResumeBinding::new(
        swallowtail_core::SessionRef::new("claude-session-existing").expect("valid"),
        persistent_low_plan.instance_id().clone(),
        host,
        persistent_low_plan.model_route_id().expect("route").clone(),
        persistent_low_plan.model_id().expect("model").clone(),
        swallowtail_runtime::WorkingResourceRef::new("claude-agent-sdk.fixture.workspace")
            .expect("valid"),
        persistent_low.request().access_policy().clone(),
    );
    let resume_req = swallowtail_runtime::ResumeSessionRequest::from_plan(
        &persistent_low_plan,
        swallowtail_runtime::RequestId::new("resume-mismatched-reasoning").expect("valid"),
        binding,
        swallowtail_runtime::WorkingResourceRef::new("claude-agent-sdk.fixture.workspace")
            .expect("valid"),
        Some(swallowtail_runtime::Deadline::at(
            swallowtail_runtime::MonotonicInstant::from_ticks(10_000),
        )),
    )
    .expect("resume request builds")
    .with_options(high_options);
    let err = block_on(persistent_driver.resume_session(persistent_low_plan, resume_req, services))
        .err()
        .expect("mismatched ReasoningMode plan constraint must fail resume");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.request_plan_mismatch"
    );

    assert!(
        fixture.inputs().is_empty(),
        "no sidecar process input may be sent when plan validation fails"
    );
}
