#[path = "prepared_conformance.rs"]
pub(crate) mod prepared;

use crate::support::{
    FixtureHost, Scenario, close_session, expected_prompt_output, expected_session_id, selection,
    selection_with_access,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use swallowtail_adapter_acp::{
    AcpHarness, AcpMcpPlacement, CLAUDE_AGENT, CLINE, COPILOT_CLI, DEEPAGENTS, GEMINI_CLI, GOOSE,
    KIRO, OH_MY_PI,
};

const ALL_HARNESSES: [&AcpHarness; 8] = [
    &GOOSE,
    &KIRO,
    &CLINE,
    &DEEPAGENTS,
    &COPILOT_CLI,
    &GEMINI_CLI,
    &CLAUDE_AGENT,
    &OH_MY_PI,
];

pub(crate) fn expected_arguments(harness: &AcpHarness) -> &'static [&'static str] {
    match harness.route_id() {
        "goose.acp" | "kiro.acp" | "oh-my-pi.acp" => &["acp"],
        "cline.acp" | "gemini-cli.acp" => &["--acp"],
        "deepagents.acp" | "claude-agent.acp" => &[],
        "copilot-cli.acp" => &["--acp", "--stdio"],
        other => panic!("unexpected route {other}"),
    }
}
use swallowtail_core::{ExecutionHostId, ResourceAccess};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, InteractiveSessionDriver, MonotonicInstant, OpenSessionRequest,
    OperationContent, RequestId, RuntimeEventKind, RuntimeTurnId, SessionPlanAgreement,
    TerminalStatus, TurnRequest,
};

#[test]
fn success_turn_uses_acp_only_and_joins_cleanup() {
    for harness in ALL_HARNESSES {
        success_turn_uses_acp_only_and_joins_cleanup_for(harness);
    }
}

fn success_turn_uses_acp_only_and_joins_cleanup_for(harness: &'static AcpHarness) {
    let host_id = ExecutionHostId::new("fixture.host.local").expect("valid host id");
    let selected = selection(harness, host_id.clone());
    let host = FixtureHost::new(harness, Scenario::Success);
    let services = host.services(host_id);
    let driver = selected.driver(
        harness,
        swallowtail_runtime::EnvironmentRef::new("acp.fixture.isolated")
            .expect("valid environment"),
    );
    let mut session = block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("acp-open").expect("valid request"),
            selected.resource.clone(),
            None,
            SessionPlanAgreement::explicit(
                swallowtail_core::SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
                Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
                Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
            ),
        ),
        services.clone(),
    ))
    .expect("session opens");
    assert_eq!(
        session
            .provider_session_ref()
            .expect("provider session exists")
            .as_provider_value(),
        expected_session_id(harness)
    );
    if harness.route_id() == "claude-agent.acp" {
        assert!(session.negotiated_model_options().is_some());
    } else {
        assert!(session.negotiated_model_options().is_none());
    }
    let mut turn = block_on(session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("acp-turn").expect("valid turn"),
            OperationContent::new("private fixture prompt").expect("valid prompt"),
        ),
        services.clone(),
    ))
    .expect("turn starts");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(
        outcome.output().expect("output exists").as_str(),
        expected_prompt_output(harness)
    );
    let mut events = turn.take_events().expect("events are available");
    let events = block_on(async move {
        let mut seen = Vec::new();
        while let Some(event) = events.next().await {
            seen.push(event.expect("event is valid"));
        }
        seen
    });
    assert!(
        events
            .iter()
            .any(|event| matches!(event.kind(), RuntimeEventKind::OutputDelta))
    );
    assert!(!format!("{events:?}").contains("private fixture prompt"));
    assert!(!format!("{outcome:?}").contains(expected_prompt_output(harness)));
    let observed = host.observed_process();
    assert_eq!(observed.arguments, expected_arguments(harness));
    assert!(
        !observed
            .arguments
            .iter()
            .any(|argument| argument == "serve")
    );
    assert!(
        !observed
            .arguments
            .iter()
            .any(|argument| argument == "--with-builtin")
    );
    assert_eq!(observed.environment.len(), 1);
    assert_eq!(observed.working_resource, Some(selected.resource));
    assert!(host.writes().iter().any(|message| {
        message["method"] == "session/prompt"
            && message["params"].get("prompt").is_some()
            && message["params"].get("content").is_none()
    }));
    assert!(host.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"] == serde_json::json!([])
    }));
    assert!(!host.writes().iter().any(|message| {
        matches!(
            message.get("method").and_then(serde_json::Value::as_str),
            Some("authenticate" | "session/load")
        )
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn read_write_plan_still_launches_acp_without_enabling_callbacks() {
    for harness in ALL_HARNESSES {
        read_write_plan_still_launches_acp_without_enabling_callbacks_for(harness);
    }
}

fn read_write_plan_still_launches_acp_without_enabling_callbacks_for(harness: &'static AcpHarness) {
    let host_id = ExecutionHostId::new("fixture.host.write").expect("valid host id");
    let selected = selection_with_access(harness, host_id.clone(), ResourceAccess::ReadWrite);
    let host = FixtureHost::new(harness, Scenario::Success);
    let services = host.services(host_id);
    let driver = selected.driver(
        harness,
        swallowtail_runtime::EnvironmentRef::new("acp.fixture.isolated")
            .expect("valid environment"),
    );
    let mut session = block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("acp-write-open").expect("valid request"),
            selected.resource,
            None,
            SessionPlanAgreement::explicit(
                swallowtail_core::SessionAccessPolicy::ambient_harness(ResourceAccess::ReadWrite),
                Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
                Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
            ),
        ),
        services.clone(),
    ))
    .expect("write session opens");
    let mut turn = start(&mut *session, services.clone(), "write-turn");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(
        host.observed_process().arguments,
        expected_arguments(harness)
    );
    assert!(
        !host
            .observed_process()
            .arguments
            .iter()
            .any(|argument| argument == "--with-builtin")
    );
    assert!(host.writes().iter().any(|message| {
        message["method"] == "initialize"
            && message["params"]["clientCapabilities"]["fs"]["readTextFile"] == false
            && message["params"]["clientCapabilities"]["fs"]["writeTextFile"] == false
            && message["params"]["clientCapabilities"]["terminal"] == false
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn unexpected_write_callback_is_rejected_before_host_mutation() {
    for harness in ALL_HARNESSES {
        unexpected_write_callback_is_rejected_before_host_mutation_for(harness);
    }
}

fn unexpected_write_callback_is_rejected_before_host_mutation_for(harness: &'static AcpHarness) {
    let (host, mut session, services) =
        open(harness, Scenario::UnexpectedWrite, "unexpected-write");
    let mut turn = start(&mut *session, services.clone(), "unexpected-write-turn");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert!(matches!(outcome.status(), TerminalStatus::RuntimeFailed(_)));
    assert!(host.writes().iter().any(|message| {
        message.get("id").and_then(serde_json::Value::as_u64) == Some(702)
            && message["error"]["code"] == -32601
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn active_turn_cancellation_waits_for_cancelled_prompt_result() {
    for harness in ALL_HARNESSES {
        active_turn_cancellation_waits_for_cancelled_prompt_result_for(harness);
    }
}

fn active_turn_cancellation_waits_for_cancelled_prompt_result_for(harness: &'static AcpHarness) {
    let (_host, mut session, services) = open(harness, Scenario::Cancellation, "cancellation");
    let mut turn = start(&mut *session, services.clone(), "cancel-turn");
    block_on(turn.cancellation().request()).expect("cancellation is sent");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn disconnect_fails_the_turn_and_session_close_still_joins_cleanup() {
    for harness in ALL_HARNESSES {
        disconnect_fails_the_turn_and_session_close_still_joins_cleanup_for(harness);
    }
}

fn disconnect_fails_the_turn_and_session_close_still_joins_cleanup_for(
    harness: &'static AcpHarness,
) {
    let (_host, mut session, services) = open(harness, Scenario::Disconnect, "disconnect");
    let mut turn = start(&mut *session, services.clone(), "disconnect-turn");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert!(matches!(outcome.status(), TerminalStatus::RuntimeFailed(_)));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn malformed_and_version_mismatch_fail_before_prompt() {
    for harness in ALL_HARNESSES {
        malformed_and_version_mismatch_fail_before_prompt_for(harness);
    }
}

fn malformed_and_version_mismatch_fail_before_prompt_for(harness: &'static AcpHarness) {
    for (scenario, suffix) in [
        (Scenario::Malformed, "malformed"),
        (Scenario::ProtocolMismatch, "protocol"),
    ] {
        let host_id =
            ExecutionHostId::new(format!("fixture.host.{suffix}")).expect("valid host id");
        let selected = selection(harness, host_id.clone());
        let host = FixtureHost::new(harness, scenario);
        let services = host.services(host_id);
        let driver = selected.driver(
            harness,
            swallowtail_runtime::EnvironmentRef::new("acp.fixture.isolated")
                .expect("valid environment"),
        );
        let error = match block_on(driver.open_session(
            selected.plan,
            OpenSessionRequest::new(
                RequestId::new(format!("acp-{suffix}")).expect("valid request"),
                selected.resource,
                None,
                SessionPlanAgreement::explicit(
                    swallowtail_core::SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
                    Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
                    Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
                ),
            ),
            services,
        )) {
            Err(error) => error,
            Ok(_) => panic!("drift must be rejected"),
        };
        assert!(!format!("{error:?}").contains("private fixture prompt"));
        assert!(
            !host
                .writes()
                .iter()
                .any(|message| message["method"] == "session/prompt")
        );
        assert_eq!(host.releases(), 1);
    }
}

#[test]
fn oversized_update_fails_closed_and_still_joins() {
    for harness in ALL_HARNESSES {
        oversized_update_fails_closed_and_still_joins_for(harness);
    }
}

fn oversized_update_fails_closed_and_still_joins_for(harness: &'static AcpHarness) {
    let (host, mut session, services) = open(harness, Scenario::Oversized, "oversized");
    let mut turn = start(&mut *session, services.clone(), "oversized-turn");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert!(matches!(outcome.status(), TerminalStatus::RuntimeFailed(_)));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn session_deadline_is_rejected_before_spawn() {
    for harness in ALL_HARNESSES {
        session_deadline_is_rejected_before_spawn_for(harness);
    }
}

fn session_deadline_is_rejected_before_spawn_for(harness: &'static AcpHarness) {
    let host_id = ExecutionHostId::new("fixture.host.deadline").expect("valid host id");
    let selected = selection(harness, host_id.clone());
    let host = FixtureHost::new(harness, Scenario::Success);
    let services = host.services(host_id);
    let driver = selected.driver(
        harness,
        swallowtail_runtime::EnvironmentRef::new("acp.fixture.isolated")
            .expect("valid environment"),
    );
    let error = match block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("acp-deadline").expect("valid request"),
            selected.resource,
            Some(Deadline::at(MonotonicInstant::from_ticks(1_000))),
            SessionPlanAgreement::explicit(
                swallowtail_core::SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
                Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
                Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
            ),
        ),
        services,
    )) {
        Err(error) => error,
        Ok(_) => panic!("deadline must be rejected before spawn"),
    };
    assert_eq!(
        error.diagnostic().code(),
        format!(
            "{}.unsupported",
            harness.driver_descriptor().identity().id().as_str()
        )
    );
    assert!(!host.process_started());
    assert_eq!(host.releases(), 0);
}

#[test]
fn http_mcp_is_admitted_on_session_new_and_keeps_values_verbatim() {
    for harness in ALL_HARNESSES
        .into_iter()
        .filter(|harness| harness.http_mcp_server_name().is_some())
    {
        http_mcp_is_admitted_on_session_new_and_keeps_values_verbatim_for(harness);
    }
}

fn http_mcp_is_admitted_on_session_new_and_keeps_values_verbatim_for(harness: &'static AcpHarness) {
    let host_id = ExecutionHostId::new("fixture.host.http-mcp").expect("valid host id");
    let selected = selection(harness, host_id.clone());
    let host = FixtureHost::new(harness, Scenario::Success);
    let services = host.services(host_id);
    const CANARY_URL: &str = "http://127.0.0.1:9/mcp/g06-036-redaction-canary";
    const CANARY_HEADER: &str = "Bearer g06-036-redaction-canary";
    let admitted = AcpMcpPlacement::new(
        harness.http_mcp_server_name().expect("reserved name"),
        CANARY_URL,
        vec![("Authorization".to_owned(), CANARY_HEADER.to_owned())],
    );
    let driver = selected
        .driver(
            harness,
            swallowtail_runtime::EnvironmentRef::new("acp.fixture.isolated")
                .expect("valid environment"),
        )
        .with_http_mcp_placement(admitted)
        .expect("route-owned http placement is admitted");
    let session = block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("acp-http-mcp").expect("valid request"),
            selected.resource,
            None,
            SessionPlanAgreement::explicit(
                swallowtail_core::SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
                Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
                Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
            ),
        ),
        services.clone(),
    ))
    .expect("session opens");
    assert!(host.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["type"] == "http"
            && message["params"]["mcpServers"][0]["name"]
                == harness.http_mcp_server_name().expect("reserved name")
            && message["params"]["mcpServers"][0]["url"] == CANARY_URL
            && message["params"]["mcpServers"][0]["headers"][0]["name"] == "Authorization"
            && message["params"]["mcpServers"][0]["headers"][0]["value"] == CANARY_HEADER
    }));
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

fn expected_auth_code(harness: &AcpHarness) -> String {
    let driver_id = harness.driver_descriptor();
    let id = driver_id.identity().id().as_str();
    if matches!(
        harness.route_id(),
        "kiro.acp" | "deepagents.acp" | "copilot-cli.acp"
    ) {
        format!("{id}.host_auth_required")
    } else {
        format!("{id}.auth_required")
    }
}

#[test]
fn permission_request_cancels_without_approval_and_joins_cleanup() {
    for harness in ALL_HARNESSES {
        permission_request_cancels_without_approval_and_joins_cleanup_for(harness);
    }
}

fn permission_request_cancels_without_approval_and_joins_cleanup_for(harness: &'static AcpHarness) {
    let (host, mut session, services) = open(harness, Scenario::Permission, "permission");
    let mut turn = start(&mut *session, services.clone(), "permission-turn");
    assert!(turn.take_callbacks().is_none());
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert!(matches!(
        outcome.status(),
        TerminalStatus::ProviderRequestObserved(_)
    ));
    assert!(host.writes().iter().any(|message| {
        message.get("method").and_then(serde_json::Value::as_str) == Some("session/cancel")
            && message["params"]["sessionId"] == expected_session_id(harness)
    }));
    assert!(host.writes().iter().any(|message| {
        message.get("id").and_then(serde_json::Value::as_u64) == Some(900)
            && message["result"]["outcome"]["outcome"] == "cancelled"
            && message["result"]["outcome"].get("optionId").is_none()
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn session_new_auth_required_fails_closed_with_route_code_and_joins_cleanup() {
    for harness in ALL_HARNESSES {
        session_new_auth_required_fails_closed_with_route_code_and_joins_cleanup_for(harness);
    }
}

fn session_new_auth_required_fails_closed_with_route_code_and_joins_cleanup_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.host.auth-open").expect("valid host id");
    let selected = selection(harness, host_id.clone());
    let host = FixtureHost::new(harness, Scenario::AuthRequired);
    let services = host.services(host_id);
    let driver = selected.driver(
        harness,
        swallowtail_runtime::EnvironmentRef::new("acp.fixture.isolated")
            .expect("valid environment"),
    );
    let error = match block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("acp-auth-open").expect("valid request"),
            selected.resource,
            None,
            SessionPlanAgreement::explicit(
                swallowtail_core::SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
                Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
                Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
            ),
        ),
        services,
    )) {
        Err(error) => error,
        Ok(_) => panic!("auth gate must fail closed"),
    };
    assert_eq!(error.diagnostic().code(), expected_auth_code(harness));
    assert!(!format!("{error:?}").contains("private fixture prompt"));
    assert!(!host.writes().iter().any(|message| {
        message.get("method").and_then(serde_json::Value::as_str) == Some("authenticate")
    }));
    assert_eq!(host.releases(), 1);
}

#[test]
fn prompt_auth_required_fails_turn_with_route_code_and_joins_cleanup() {
    for harness in ALL_HARNESSES {
        prompt_auth_required_fails_turn_with_route_code_and_joins_cleanup_for(harness);
    }
}

fn prompt_auth_required_fails_turn_with_route_code_and_joins_cleanup_for(
    harness: &'static AcpHarness,
) {
    let (host, mut session, services) =
        open(harness, Scenario::AuthRequiredOnPrompt, "auth-prompt");
    let mut turn = start(&mut *session, services.clone(), "auth-prompt-turn");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    let TerminalStatus::RuntimeFailed(error) = outcome.status() else {
        panic!("prompt auth failure must fail the turn");
    };
    assert_eq!(error.code(), expected_auth_code(harness));
    assert!(!format!("{outcome:?}").contains("private fixture prompt"));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn retry_metadata_observation_fails_turn_closed_and_joins_cleanup() {
    for harness in ALL_HARNESSES {
        retry_metadata_observation_fails_turn_closed_and_joins_cleanup_for(harness);
    }
}

fn retry_metadata_observation_fails_turn_closed_and_joins_cleanup_for(
    harness: &'static AcpHarness,
) {
    let (host, mut session, services) = open(harness, Scenario::RetryObserved, "retry-observed");
    let mut turn = start(&mut *session, services.clone(), "retry-observed-turn");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    let TerminalStatus::RuntimeFailed(error) = outcome.status() else {
        panic!("retry metadata observation must fail the turn closed");
    };
    assert_eq!(
        error.code(),
        format!(
            "{}.recovery_prohibited",
            harness.driver_descriptor().identity().id().as_str()
        )
    );
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(host.releases(), 1);
}

pub(crate) fn open(
    harness: &'static AcpHarness,
    scenario: Scenario,
    suffix: &str,
) -> (
    FixtureHost,
    Box<dyn swallowtail_runtime::InteractiveSessionHandle>,
    swallowtail_runtime::HostServices,
) {
    let host_id = ExecutionHostId::new(format!("fixture.host.{suffix}")).expect("valid host id");
    let selected = selection(harness, host_id.clone());
    let host = FixtureHost::new(harness, scenario);
    let services = host.services(host_id);
    let driver = selected.driver(
        harness,
        swallowtail_runtime::EnvironmentRef::new("acp.fixture.isolated")
            .expect("valid environment"),
    );
    let session = block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new(format!("acp-{suffix}")).expect("valid request"),
            selected.resource,
            None,
            SessionPlanAgreement::explicit(
                swallowtail_core::SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
                Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
                Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
            ),
        ),
        services.clone(),
    ))
    .expect("session opens");
    (host, session, services)
}

pub(crate) fn start(
    session: &mut dyn swallowtail_runtime::InteractiveSessionHandle,
    services: swallowtail_runtime::HostServices,
    turn_id: &str,
) -> Box<dyn swallowtail_runtime::TurnHandle> {
    block_on(session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new(turn_id).expect("valid turn"),
            OperationContent::new("private fixture prompt").expect("valid prompt"),
        ),
        services,
    ))
    .expect("turn starts")
}
