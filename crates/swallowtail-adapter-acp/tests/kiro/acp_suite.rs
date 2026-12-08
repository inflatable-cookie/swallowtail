use crate::conformance::{open, start};
use crate::support;

use crate::support::discovery as discovery_support;

use discovery_support::DiscoveryHost;
use futures_executor::block_on;
use support::{FixtureHost, Scenario, close_session, selection};
use swallowtail_adapter_acp::{AcpDriver, AcpMcpGate, AcpMcpPlacement, KIRO};
use swallowtail_core::{
    DiscoveryStatus, ExecutionHostId, InterfaceVersionAxis, ProviderRequestHandling, ResourceAccess,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, DiscoveryDriver, ExecutableRef,
    InstalledExecutableDiscoveryRequest, InstalledExecutableTarget, InteractiveSessionDriver,
    MonotonicInstant, OpenSessionRequest, RequestId, ScopeId, SessionPlanAgreement, TerminalStatus,
};

#[test]
fn permission_observes_without_selecting_allow_always() {
    let (host, mut session, services) = open(&KIRO, Scenario::Permission, "permission");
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
    }));
    assert!(host.writes().iter().any(|message| {
        message.get("id").and_then(serde_json::Value::as_u64) == Some(900)
            && message["result"]["outcome"]["outcome"] == "cancelled"
            && message["result"]["outcome"].get("optionId")
                != Some(&serde_json::json!("allow_always"))
    }));
    assert_eq!(
        ProviderRequestHandling::Reject,
        swallowtail_core::ProviderRequestPolicy::reject_all().handling_for(
            &swallowtail_core::ExtensionNamespace::new("acp/session/request-permission")
                .expect("valid namespace")
        )
    );
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn missing_host_auth_fails_closed_without_login() {
    let host_id = ExecutionHostId::new("fixture.host.auth").expect("valid host id");
    let selected = selection(&KIRO, host_id.clone());
    let host = FixtureHost::new(&KIRO, Scenario::AuthRequired);
    let services = host.services(host_id);
    let driver = AcpDriver::new(
        &KIRO,
        swallowtail_runtime::EnvironmentRef::new("kiro.fixture.isolated")
            .expect("valid environment"),
    );
    let error = match block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("kiro-auth").expect("valid request"),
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
        "swallowtail.kiro.acp.host_auth_required"
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn drifted_agent_info_version_fails_closed() {
    let host_id = ExecutionHostId::new("fixture.host.agent-version").expect("valid host id");
    let selected = selection(&KIRO, host_id.clone());
    let host = FixtureHost::with_version(&KIRO, Scenario::Success, "2.21.5");
    let services = host.services(host_id);
    let driver = AcpDriver::new(
        &KIRO,
        swallowtail_runtime::EnvironmentRef::new("kiro.fixture.isolated")
            .expect("valid environment"),
    );
    let error = match block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("kiro-agent-version").expect("valid request"),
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
        Ok(_) => panic!("agentInfo.version drift must fail closed"),
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.kiro.acp.agent_version_rejected"
    );
    assert_eq!(host.releases(), 1);
}

#[test]
fn installed_executable_probe_accepts_exact_release_stdout() {
    let host_id = ExecutionHostId::new("fixture.host.discovery").expect("valid host id");
    let discovery = DiscoveryHost::new(KIRO.latest_qualified_release().expect("kiro qualified"));
    let driver = AcpDriver::new(
        &KIRO,
        swallowtail_runtime::EnvironmentRef::new("kiro.fixture.isolated")
            .expect("valid environment"),
    );
    let outcome = block_on(
        driver.discover_installed_executable(
            InstalledExecutableDiscoveryRequest::new(
                RequestId::new("kiro-probe").expect("request"),
                ScopeId::new("kiro-probe").expect("scope"),
                host_id.clone(),
                InstalledExecutableTarget::new(
                    ExecutableRef::new(format!("/fixture/bin/{}", KIRO.executable_name()))
                        .expect("executable"),
                    InterfaceVersionAxis::new(KIRO.release_axis()).expect("axis"),
                ),
                Deadline::at(MonotonicInstant::from_ticks(1_000)),
                DiscoveryCancellation::new(),
            ),
            discovery.services(host_id),
        ),
    )
    .expect("exact release discovers");
    assert_eq!(outcome.status(), DiscoveryStatus::Discovered);
    assert_eq!(
        discovery.observed_process().expect("probe ran").arguments,
        ["--version"]
    );
}

#[test]
fn unadvertised_initialize_still_emits_and_never_claims_acceptance() {
    // Research 351 leaves the initialize advertisement unproven and the bundled
    // schema default `false`. The route still emits the consumer entry and
    // surfaces the gate through the typed encoder outcome instead of claiming
    // acceptance or silently dropping the declaration.
    let host_id = ExecutionHostId::new("fixture.host.mcp-unadvertised").expect("valid host id");
    let selected = selection(&KIRO, host_id.clone());
    let host = FixtureHost::new(&KIRO, Scenario::McpNotAdvertised);
    let services = host.services(host_id);
    const CANARY_URL: &str = "http://127.0.0.1:9/mcp/g06-037-redaction-canary";
    let admitted = AcpMcpPlacement::new(
        KIRO.http_mcp_server_name().expect("reserved name"),
        CANARY_URL,
        Vec::<(String, String)>::new(),
    );
    let encoded = KIRO
        .encode_http_mcp(&admitted)
        .expect("route-owned http placement is admitted");
    assert!(!encoded.is_honoured());
    assert!(
        encoded
            .gates()
            .contains(&AcpMcpGate::InitializeAdvertisementUnproven)
    );
    let driver = AcpDriver::new(
        &KIRO,
        swallowtail_runtime::EnvironmentRef::new("kiro.fixture.isolated")
            .expect("valid environment"),
    )
    .with_http_mcp_placement(admitted)
    .expect("route-owned http placement is admitted");
    let session = block_on(driver.open_session(
        selected.plan,
        OpenSessionRequest::new(
            RequestId::new("kiro-mcp-unadvertised").expect("valid request"),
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
            && message["params"]["mcpServers"][0]["url"] == CANARY_URL
    }));
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn absent_agent_info_still_opens_kiro_session() {
    let (host, session, services) = open(&KIRO, Scenario::AgentInfoAbsent, "absent-info");
    assert_eq!(
        session
            .provider_session_ref()
            .expect("session ref")
            .as_provider_value(),
        "opaque-fixture-session"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(host.releases(), 1);
}
