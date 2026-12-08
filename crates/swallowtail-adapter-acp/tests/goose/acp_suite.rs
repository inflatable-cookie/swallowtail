use crate::conformance::{open, start};
use crate::support::{FixtureHost, Scenario, close_session, selection};
use futures_executor::block_on;
use swallowtail_adapter_acp::{AcpDriver, AcpMcpPlacement, GOOSE};
use swallowtail_core::{ExecutionHostId, ResourceAccess};
use swallowtail_runtime::{
    CleanupOutcome, InteractiveSessionDriver, OpenSessionRequest, RequestId, SessionPlanAgreement,
    TerminalStatus,
};

#[test]
fn typed_session_new_auth_failure_fails_closed_without_configure() {
    let host_id = ExecutionHostId::new("fixture.host.auth").expect("valid host id");
    let selected = selection(&GOOSE, host_id.clone());
    let host = FixtureHost::new(&GOOSE, Scenario::AuthRequired);
    let services = host.services(host_id);
    let driver = AcpDriver::new(
        &GOOSE,
        swallowtail_runtime::EnvironmentRef::new("goose.fixture.isolated")
            .expect("valid environment"),
    );
    let error = match block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("goose-auth").expect("valid request"),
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
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.goose.acp.auth_required"
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn typed_prompt_auth_failure_fails_the_turn_as_auth_required() {
    let (host, mut session, services) = open(&GOOSE, Scenario::AuthRequiredOnPrompt, "prompt-auth");
    let mut turn = start(&mut *session, services.clone(), "prompt-auth-turn");
    let outcome = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    let TerminalStatus::RuntimeFailed(error) = outcome.status() else {
        panic!("typed prompt auth failure must fail the turn");
    };
    assert_eq!(error.code(), "swallowtail.goose.acp.auth_required");
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn sse_mcp_is_refused_before_session_new() {
    const CANARY_URL: &str = "http://127.0.0.1:9/mcp/g06-036-redaction-canary";
    let remote = AcpMcpPlacement::sse(
        GOOSE.http_mcp_server_name().expect("reserved name"),
        CANARY_URL,
        vec![(
            "Authorization".to_owned(),
            "Bearer g06-036-redaction-canary".to_owned(),
        )],
    );
    let error = match AcpDriver::new(
        &GOOSE,
        swallowtail_runtime::EnvironmentRef::new("goose.fixture.isolated")
            .expect("valid environment"),
    )
    .with_http_mcp_placement(remote)
    {
        Err(error) => error,
        Ok(_) => panic!("sse must refuse"),
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.goose.acp.mcp_sse_unsupported"
    );
    assert!(!error.diagnostic().message().contains(CANARY_URL));
    assert!(!format!("{error:?}").contains("g06-036-redaction-canary"));
}
