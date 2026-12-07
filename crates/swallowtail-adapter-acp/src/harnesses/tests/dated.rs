use crate::{
    AcpHarness, AcpPreparationInput, AcpPreparationProbe, AcpPreparedIntegration,
    AcpSessionProfileInput, access::AmbientAccess, descriptor::AgentInfo, prepare_acp,
    selection::VersionProbe,
};
use futures_executor::block_on;
use swallowtail_core::{
    AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialState, EndpointAuthorization,
    EntitlementState, ExecutionHostId, InstanceRevision, InterfaceBehaviorRevision,
    InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId, InterfaceNewerVersionPosture,
    InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis, InterfaceVersionBinding,
    InterfaceVersionScheme, InterfaceVersionSegment, RuntimeReadiness, SafeDiagnostic,
    SupportAuthority,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef,
    InstalledExecutableTarget, MonotonicInstant, PreparationFailure, PreparationStage,
    PreparedAccessEvidence, RequestId, RuntimeFailure, ScopeId, WorkingResourceRef,
    installed_probe_codes,
};

#[path = "../../../tests/support/mod.rs"]
#[expect(
    dead_code,
    reason = "the reused integration fake also covers other scenarios"
)]
mod support;

use support::{FixtureHost, Scenario, close_session, discovery::DiscoveryHost};
use swallowtail_acp_client::{
    AcpActivityConfig, AcpDiagnostics, MessageClassification, PlanProjection,
    default_permission_namespace,
};

const RELEASE_AXIS: &str = "fixture-dated.release";
const RELEASE_DATE: &str = "2026-07-01";
const QUALIFIED_BUILD: &str = "2026.07.01-41b2de7";
const OTHER_BUILD: &str = "2026.07.01-deadbee";

static DATED: AcpHarness = AcpHarness {
    route: "fixture-dated.acp",
    driver_id: "swallowtail.fixture-dated.acp",
    family: "fixture-dated",
    label: "Dated fixture",
    scope_prefix: "fixture-dated-acp",
    arguments: &["acp"],
    agent_info: AgentInfo::Required,
    access: AmbientAccess {
        audience: "fixture-dated.local",
        profile_label: "local",
        policy_id: "fixture-dated-ambient-acp",
    },
    version: VersionProbe {
        executable: "fixture-dated",
        axis: RELEASE_AXIS,
        latest_qualified: RELEASE_DATE,
        claim: dated_claim,
        bind: dated_build,
        parse_stdout: |output| dated_build(std::str::from_utf8(output).ok()?.strip_suffix('\n')?),
    },
    probe_codes: installed_probe_codes!("swallowtail.fixture-dated"),
    http_mcp: None,
    diagnostics: diagnostics!(
        "swallowtail.fixture-dated.acp",
        "fixture-dated.acp",
        "fixture-dated-acp",
        "Dated fixture",
        no_auth_error
    ),
    code: |failure| route_code!("swallowtail.fixture-dated.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.fixture-dated.acp",
            "Dated fixture",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn no_auth_error(_: &str) -> Option<RuntimeFailure> {
    None
}

fn dated_claim() -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new("fixture-dated.acp.qualified").expect("id"),
        InterfaceVersionAxis::new(RELEASE_AXIS).expect("axis"),
        InterfaceVersionScheme::CalendarDate,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [InterfaceVersionSegment::exact(
            InterfaceVersion::new(RELEASE_DATE).expect("date"),
            InterfaceBehaviorRevision::new("fixture-dated.acp.v1").expect("revision"),
            InterfaceSupportStatus::Maintained,
        )],
        [],
    )
    .expect("dated claim")
}

fn dated_build(raw: &str) -> Option<InterfaceVersionBinding> {
    (raw == QUALIFIED_BUILD).then(|| {
        InterfaceVersionBinding::new(
            InterfaceVersionAxis::new(RELEASE_AXIS).expect("axis"),
            InterfaceVersion::new(RELEASE_DATE).expect("date"),
        )
    })
}

#[test]
fn dated_build_qualifies_and_opens_a_session() {
    let agent = FixtureHost::with_version(&DATED, Scenario::Success, QUALIFIED_BUILD);
    let host = ExecutionHostId::new("fixture-dated.host").expect("host");
    let prepared = prepare(&agent, &host, QUALIFIED_BUILD).expect("qualified dated build");
    let observation = prepared.observation();
    assert!(observation.is_qualified());
    assert_eq!(observation.version().axis().as_str(), RELEASE_AXIS);
    assert_eq!(observation.version().version().as_str(), RELEASE_DATE);
    let session = prepared
        .prepare_session(session_input())
        .expect("preflight");
    let services = agent.services(host);
    let handle = block_on(session.open_session(services.clone())).expect("dated session opens");
    assert!(
        agent
            .writes()
            .iter()
            .any(|message| message["method"] == "session/new")
    );
    assert_eq!(
        block_on(close_session(handle, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(agent.releases(), 1);
    assert_eq!(agent.process_waits(), 1);
}

#[test]
fn a_different_build_on_the_qualified_date_fails_discovery_and_initialize() {
    let agent = FixtureHost::with_version(&DATED, Scenario::Success, OTHER_BUILD);
    let host = ExecutionHostId::new("fixture-dated.host").expect("host");
    let rejected = prepare(&agent, &host, OTHER_BUILD).expect_err("unqualified build");
    assert_eq!(rejected.stage(), PreparationStage::VersionParse);
    assert!(!agent.process_started());

    let prepared = prepare(&agent, &host, QUALIFIED_BUILD).expect("qualified version probe");
    let session = prepared
        .prepare_session(session_input())
        .expect("preflight");
    let error = block_on(session.open_session(agent.services(host)))
        .err()
        .expect("initialize rejects a build that differs from the probe");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.fixture-dated.acp.agent_version_rejected"
    );
    assert!(
        !agent
            .writes()
            .iter()
            .any(|message| message["method"] == "session/new")
    );
    assert_eq!(agent.releases(), 1);
    assert_eq!(agent.process_waits(), 1);
}

fn prepare(
    agent: &FixtureHost,
    host: &ExecutionHostId,
    version: &str,
) -> Result<AcpPreparedIntegration, PreparationFailure> {
    let discovery = DiscoveryHost::new(version);
    let services = agent.services(host.clone()).with_process(
        discovery
            .services(host.clone())
            .process()
            .expect("probe service")
            .clone(),
    );
    let access = AccessProfileId::new("fixture-dated.access").expect("profile");
    block_on(prepare_acp(
        &DATED,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("fixture-dated.instance").expect("instance"),
            InstanceRevision::new("first").expect("revision"),
            host.clone(),
            InstalledExecutableTarget::new(
                ExecutableRef::new("fixture-dated").expect("executable"),
                InterfaceVersionAxis::new(RELEASE_AXIS).expect("axis"),
            ),
            EnvironmentRef::new("fixture-dated.env").expect("environment"),
            DATED.access_profile(access.clone()),
            PreparedAccessEvidence::caller_asserted(AccessStatus::new(
                access,
                CredentialState::NotRequired,
                EntitlementState::Available,
                EndpointAuthorization::Allowed,
                RuntimeReadiness::Ready,
                SupportAuthority::ProviderSupported,
            )),
        ),
        AcpPreparationProbe::new(
            RequestId::new("probe").expect("request"),
            ScopeId::new("probe").expect("scope"),
            Deadline::at(MonotonicInstant::from_ticks(1000)),
            DiscoveryCancellation::new(),
        ),
        services,
    ))
}

fn session_input() -> AcpSessionProfileInput {
    AcpSessionProfileInput::new(
        RequestId::new("open").expect("request"),
        WorkingResourceRef::new("fixture-dated.workspace").expect("resource"),
    )
}
