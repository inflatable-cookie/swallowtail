use crate::support::{FixtureHost, Scenario, close_session, discovery::DiscoveryHost};
use futures_executor::block_on;
use futures_util::StreamExt;
use swallowtail_adapter_acp::{
    AcpHarness, AcpMcpPlacement, AcpPreparationInput, AcpPreparationProbe, AcpPreparedIntegration,
    AcpSessionProfileInput, GOOSE, KIRO, prepare_acp,
};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, InstanceRevision, InterfaceVersionAxis, RuntimeReadiness,
    SupportAuthority,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef,
    InstalledExecutableTarget, MonotonicInstant, OperationContent, PreparedAccessEvidence,
    RequestId, RuntimeTurnId, ScopeId, TerminalStatus, TurnRequest, WorkingResourceRef,
    WorkingStateRestorationOutcome,
};
use swallowtail_testkit::assert_prepared_operation_evidence_matches_plan;

#[test]
fn prepared_session_names_route_and_release_then_drains_one_prompt() {
    for harness in [&GOOSE, &KIRO] {
        prepared_session_names_route_and_release_then_drains_one_prompt_for(harness);
    }
}

fn prepared_session_names_route_and_release_then_drains_one_prompt_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.local").expect("host");
    let discovery = DiscoveryHost::new(harness.latest_qualified_release());
    let operation = FixtureHost::new(harness, Scenario::Success);
    let mut services = discovery.services(host_id.clone());
    services = services.with_working_resource(
        operation
            .services(host_id.clone())
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    let prepared = block_on(prepare_acp(
        harness,
        preparation_input(harness, host_id.clone()),
        probe(),
        services,
    ))
    .expect("ACP prepares");
    assert_eq!(
        discovery
            .observed_process()
            .expect("version probe ran")
            .arguments,
        ["--version"]
    );
    assert_eq!(
        prepared.observation().version().axis().as_str(),
        harness.release_axis()
    );
    assert_eq!(
        prepared.observation().version().version().as_str(),
        harness.latest_qualified_release()
    );
    assert_eq!(
        prepared.access_profile().endpoint_audience().as_str(),
        harness.access_audience()
    );
    assert!(prepared.access_profile().credential_reference().is_none());
    assert_eq!(
        prepared.instance().driver_id().as_str(),
        harness.driver_descriptor().identity().id().as_str()
    );

    let session = prepared
        .prepare_session(session_input("prompt"))
        .expect("session prepares");
    assert_prepared_operation_evidence_matches_plan(session.evidence(), session.plan());
    assert_eq!(
        session.plan().driver_identity().id().as_str(),
        harness.driver_descriptor().identity().id().as_str()
    );
    let versions: Vec<_> = session
        .plan()
        .interface_versions()
        .map(|binding| {
            (
                binding.axis().as_str().to_owned(),
                binding.version().as_str().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        versions,
        [(
            harness.release_axis().to_owned(),
            harness.latest_qualified_release().to_owned()
        )]
    );
    assert!(session.plan().credential_reference().is_none());
    assert!(session.request().deadline().is_none());

    let operation_services = operation.services(host_id);
    let mut handle = block_on(session.open_session(operation_services.clone())).expect("opens");
    let mut turn = block_on(handle.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("acp-prepared-turn").expect("turn"),
            OperationContent::new("private fixture prompt").expect("prompt"),
        ),
        operation_services.clone(),
    ))
    .expect("turn starts");
    let events = block_on(turn.take_events().expect("events").collect::<Vec<_>>())
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .expect("events parse");
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
    assert!(!events.is_empty());
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal
            .output()
            .map(swallowtail_runtime::OperationContent::as_str),
        Some("fixture response.")
    );
    assert_eq!(operation.observed_process().arguments, ["acp"]);
    assert!(
        !operation
            .observed_process()
            .arguments
            .iter()
            .any(|argument| argument == "serve" || argument == "--with-builtin")
    );
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/prompt"
            && message["params"].get("prompt").is_some()
            && message["params"].get("content").is_none()
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(handle, operation_services)),
        CleanupOutcome::Clean
    );
    assert_eq!(operation.releases(), 1);
}

#[test]
fn preparation_rejects_access_axis_and_package_drift_before_acp_work() {
    for harness in [&GOOSE, &KIRO] {
        preparation_rejects_access_axis_and_package_drift_before_acp_work_for(harness);
    }
}

fn preparation_rejects_access_axis_and_package_drift_before_acp_work_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.reject").expect("host");
    let prepared = prepare(harness, host_id.clone());
    let wrong_host = ExecutionHostId::new("fixture.prepared.other").expect("host");
    assert!(
        prepared
            .validate_execution_binding(&wrong_host, prepared.target())
            .is_err()
    );

    let discovery = DiscoveryHost::new(harness.latest_qualified_release());
    let wrong_access = AccessProfile::new(
        AccessProfileId::new("acp.fixture.access").expect("access"),
        CredentialMechanism::LocalUnauthenticated,
        EntitlementMetering::Unknown,
        EndpointAudience::new("wrong.audience").expect("audience"),
        SupportAuthority::ProviderSupported,
    );
    let error = block_on(prepare_acp(
        harness,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("acp.fixture.instance").expect("instance"),
            InstanceRevision::new("1").expect("revision"),
            host_id.clone(),
            target(harness),
            EnvironmentRef::new("acp.fixture.isolated").expect("environment"),
            wrong_access,
            evidence(),
        ),
        probe(),
        discovery.services(host_id.clone()),
    ))
    .expect_err("access drift fails");
    assert_eq!(
        error.diagnostic().safe().code(),
        format!(
            "swallowtail.{}.preparation.access_profile_rejected",
            harness.route_id()
        )
    );
    assert!(discovery.observed_process().is_none());

    let axis_host = DiscoveryHost::new(harness.latest_qualified_release());
    let error = block_on(prepare_acp(
        harness,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("acp.fixture.instance").expect("instance"),
            InstanceRevision::new("1").expect("revision"),
            host_id.clone(),
            InstalledExecutableTarget::new(
                ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
                    .expect("executable"),
                InterfaceVersionAxis::new(if harness == &GOOSE {
                    "goose.serve"
                } else {
                    "kiro.headless"
                })
                .expect("axis"),
            ),
            EnvironmentRef::new("acp.fixture.isolated").expect("environment"),
            harness.access_profile(AccessProfileId::new("acp.fixture.access").expect("access")),
            evidence(),
        ),
        probe(),
        axis_host.services(host_id.clone()),
    ))
    .expect_err("different route axis fails");
    assert_eq!(
        error.diagnostic().safe().code(),
        format!(
            "swallowtail.{}.preparation.target_axis_mismatch",
            harness.route_id()
        )
    );
    assert!(axis_host.observed_process().is_none());

    let newer_host = ExecutionHostId::new("fixture.prepared.newer").expect("host");
    let newer = DiscoveryHost::new(if harness == &GOOSE {
        "1.46.1"
    } else {
        "2.21.5"
    });
    let error = block_on(prepare_acp(
        harness,
        preparation_input(harness, newer_host.clone()),
        probe(),
        newer.services(newer_host),
    ))
    .expect_err("unqualified package fails");
    assert_eq!(
        error.stage(),
        swallowtail_runtime::PreparationStage::VersionParse
    );
    assert_eq!(
        newer.observed_process().expect("probe ran").arguments,
        ["--version"]
    );
}

#[test]
fn session_prepare_fails_closed_without_working_resource_authority() {
    for harness in [&GOOSE, &KIRO] {
        session_prepare_fails_closed_without_working_resource_authority_for(harness);
    }
}

fn session_prepare_fails_closed_without_working_resource_authority_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.no-resource").expect("host");
    let discovery = DiscoveryHost::new(harness.latest_qualified_release());
    let prepared = block_on(prepare_acp(
        harness,
        preparation_input(harness, host_id.clone()),
        probe(),
        discovery.services(host_id),
    ))
    .expect("discovery does not require a working resource");
    let error = prepared
        .prepare_session(session_input("missing-resource"))
        .expect_err("session preflight requires working-resource authority");
    assert_eq!(
        error.stage(),
        swallowtail_runtime::PreparationStage::Preflight
    );
}

#[test]
fn prepared_session_binds_the_admitted_http_mcp_placement() {
    for harness in [&GOOSE, &KIRO] {
        prepared_session_binds_the_admitted_http_mcp_placement_for(harness);
    }
}

fn prepared_session_binds_the_admitted_http_mcp_placement_for(harness: &'static AcpHarness) {
    let host_id = ExecutionHostId::new("fixture.prepared.http-mcp").expect("host");
    let prepared = prepare(harness, host_id.clone());
    let session = prepared
        .prepare_session(session_input("http-mcp").with_http_mcp_placement(http_placement(harness)))
        .expect("session prepares");
    assert_http_secrets_redacted(&session);
    assert_http_secrets_redacted(session.plan());
    assert_http_secrets_redacted(session.evidence());
    let contribution = session
        .consumer_route_projection_contribution(
            swallowtail_runtime::ConsumerRouteProjectionSourceId::new("goose.acp.prepared-session")
                .expect("source"),
        )
        .expect("projects");
    assert_http_secrets_redacted(&contribution);
    let placement = contribution
        .selection_rows()
        .find(|row| {
            row.identity()
                .namespaced_extension()
                .is_some_and(|extension| extension.semantic_id() == "mcp.placement")
        })
        .expect("HTTP placement is named");
    let values = match placement
        .control_value()
        .expect("placement names values")
        .domain()
    {
        swallowtail_runtime::ConsumerRouteValueDomain::Enumerated(values) => values,
        other => panic!("placement must be enumerated, got {other:?}"),
    };
    let texts: Vec<&str> = values.values().map(|value| value.as_str()).collect();
    assert!(texts.contains(&"consumer-supplied-http"));
    assert!(texts.contains(&harness.http_mcp_server_name().expect("reserved name")));
    assert!(
        !texts
            .iter()
            .any(|value| value.contains("g06-036-redaction-canary"))
    );
    let operation = FixtureHost::new(harness, Scenario::Success);
    let handle =
        block_on(session.open_session(operation.services(host_id.clone()))).expect("opens");
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["type"] == "http"
            && message["params"]["mcpServers"][0]["name"]
                == harness.http_mcp_server_name().expect("reserved name")
            && message["params"]["mcpServers"][0]["url"] == HTTP_CANARY_URL
            && message["params"]["mcpServers"][0]["headers"][0]["value"] == HTTP_CANARY_HEADER
    }));
    assert_eq!(
        block_on(close_session(handle, operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn working_state_restoration_carries_the_prepared_http_mcp_declaration() {
    for harness in [&GOOSE, &KIRO] {
        working_state_restoration_carries_the_prepared_http_mcp_declaration_for(harness);
    }
}

fn working_state_restoration_carries_the_prepared_http_mcp_declaration_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.restore-http-mcp").expect("host");
    let prepared = prepare(harness, host_id.clone());
    let session = prepared
        .prepare_session(
            session_input("restore-http-mcp").with_http_mcp_placement(http_placement(harness)),
        )
        .expect("session prepares");
    let operation = FixtureHost::new(harness, Scenario::Success);
    let restoration = session.prepare_working_state_restoration(
        RuntimeTurnId::new("interrupted-http-mcp").expect("turn"),
    );
    let WorkingStateRestorationOutcome::SessionReplaced(replaced) =
        block_on(restoration.restore(operation.services(host_id.clone()))).expect("restores")
    else {
        panic!("ACP restoration is a fresh session replacement");
    };
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["type"] == "http"
            && message["params"]["mcpServers"][0]["url"] == HTTP_CANARY_URL
    }));
    let (_, handle) = replaced.into_parts();
    assert_eq!(
        block_on(close_session(handle, operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

pub(crate) const HTTP_CANARY_URL: &str = "http://127.0.0.1:9/mcp/g06-036-redaction-canary";
pub(crate) const HTTP_CANARY_HEADER: &str = "Bearer g06-036-redaction-canary";

pub(crate) fn prepare(
    harness: &'static AcpHarness,
    host_id: ExecutionHostId,
) -> AcpPreparedIntegration {
    let discovery = DiscoveryHost::new(harness.latest_qualified_release());
    let operation = FixtureHost::new(harness, Scenario::Success);
    let mut services = discovery.services(host_id.clone());
    services = services.with_working_resource(
        operation
            .services(host_id.clone())
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    block_on(prepare_acp(
        harness,
        preparation_input(harness, host_id),
        probe(),
        services,
    ))
    .expect("ACP prepares")
}

pub(crate) fn preparation_input(
    harness: &'static AcpHarness,
    host_id: ExecutionHostId,
) -> AcpPreparationInput {
    AcpPreparationInput::new(
        ConfiguredInstanceId::new("acp.fixture.instance").expect("instance"),
        InstanceRevision::new("1").expect("revision"),
        host_id,
        target(harness),
        EnvironmentRef::new("acp.fixture.isolated").expect("environment"),
        harness.access_profile(AccessProfileId::new("acp.fixture.access").expect("access")),
        evidence(),
    )
}

pub(crate) fn session_input(id: &str) -> AcpSessionProfileInput {
    AcpSessionProfileInput::new(
        RequestId::new(format!("acp.fixture.session.{id}")).expect("request"),
        WorkingResourceRef::new("acp.fixture.workspace").expect("resource"),
    )
}

pub(crate) fn probe() -> AcpPreparationProbe {
    AcpPreparationProbe::new(
        RequestId::new("acp.fixture.probe").expect("request"),
        ScopeId::new("acp.fixture.probe").expect("scope"),
        Deadline::at(MonotonicInstant::from_ticks(1_000)),
        DiscoveryCancellation::new(),
    )
}

fn target(harness: &AcpHarness) -> InstalledExecutableTarget {
    InstalledExecutableTarget::new(
        ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
            .expect("executable"),
        InterfaceVersionAxis::new(harness.release_axis()).expect("axis"),
    )
}

fn evidence() -> PreparedAccessEvidence {
    PreparedAccessEvidence::caller_asserted(AccessStatus::new(
        AccessProfileId::new("acp.fixture.access").expect("access"),
        CredentialState::NotRequired,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::ProviderSupported,
    ))
}

fn http_placement(harness: &AcpHarness) -> AcpMcpPlacement {
    AcpMcpPlacement::new(
        harness.http_mcp_server_name().expect("reserved name"),
        HTTP_CANARY_URL,
        vec![("Authorization".to_owned(), HTTP_CANARY_HEADER.to_owned())],
    )
}

pub(crate) fn assert_http_secrets_redacted(value: &impl std::fmt::Debug) {
    let rendered = format!("{value:?}");
    assert!(
        !rendered.contains(HTTP_CANARY_URL),
        "debug leaked the URL: {rendered}"
    );
    assert!(
        !rendered.contains(HTTP_CANARY_HEADER),
        "debug leaked a header value: {rendered}"
    );
}
