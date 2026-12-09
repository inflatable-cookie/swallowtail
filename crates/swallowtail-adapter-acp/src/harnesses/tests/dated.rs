use crate::{
    AcpDriver, AcpHarness, AcpPreparationInput, AcpPreparationProbe, AcpPreparedIntegration,
    AcpSessionProfileInput,
    access::{AccessPolicy, ready_access},
    descriptor::AgentInfo,
    prepare_acp,
    selection::VersionProbe,
};
use futures_executor::block_on;
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialRef, CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, InstanceRevision, InterfaceBehaviorRevision,
    InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId, InterfaceNewerVersionPosture,
    InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis, InterfaceVersionBinding,
    InterfaceVersionScheme, InterfaceVersionSegment, RuntimeReadiness, SafeDiagnostic,
    SupportAuthority,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef,
    InstalledExecutableTarget, InteractiveSessionDriver, MonotonicInstant, PreparationFailure,
    PreparationStage, PreparedAccessEvidence, RequestId, RuntimeFailure, ScopeId,
    WorkingResourceRef, installed_probe_codes,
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
const SUBSCRIPTION_PROFILE: &str = "fixture-dated.subscription";
const SUBSCRIPTION_AUDIENCE: &str = "fixture-dated.oauth";
const AUTHORITY: SupportAuthority = SupportAuthority::IntegrationMaintainerSupported;

static DATED: AcpHarness = AcpHarness {
    route: "fixture-dated.acp",
    driver_id: "swallowtail.fixture-dated.acp",
    family: "fixture-dated",
    label: "Dated fixture",
    scope_prefix: "fixture-dated-acp",
    arguments: &["acp"],
    agent_info: AgentInfo::Required {
        name: "fixture-dated",
    },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy {
        audience: SUBSCRIPTION_AUDIENCE,
        profile_label: "subscription OAuth",
        policy_id: "fixture-dated-ambient-acp",
        fixed_profile_id: Some(SUBSCRIPTION_PROFILE),
        mechanism: CredentialMechanism::InteractiveOauth,
        metering: EntitlementMetering::SubscriptionAllowance,
        authority: AUTHORITY,
        requires_credential_reference: true,
        session_requirements: |id, authority| ready_access(id, CredentialState::Ready, authority),
    },
    version: VersionProbe {
        executable: "fixture-dated",
        probe_args: &["--version"],
        axis: RELEASE_AXIS,
        latest_qualified: Some(RELEASE_DATE),
        claim: Some(dated_claim),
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
    stop_reason_policy: swallowtail_acp_client::StopReasonPolicy::Standard,
    auth_required_stop: None,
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

fn no_auth_error(_: &swallowtail_protocol_acp::RpcError) -> Option<RuntimeFailure> {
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
fn dated_build_with_subscription_access_qualifies_and_opens_a_session() {
    let agent = FixtureHost::with_version(&DATED, Scenario::Success, QUALIFIED_BUILD);
    let host = ExecutionHostId::new("fixture-dated.host").expect("host");
    let prepared = prepare(&agent, &host, QUALIFIED_BUILD).expect("qualified dated build");
    let observation = prepared.observation();
    assert!(observation.is_qualified());
    assert_eq!(observation.version().axis().as_str(), RELEASE_AXIS);
    assert_eq!(observation.version().version().as_str(), RELEASE_DATE);
    assert_eq!(prepared.access_profile(), &subscription_profile());
    assert_eq!(prepared.instance().support_authority(), AUTHORITY);
    let session = prepared
        .prepare_session(session_input())
        .expect("preflight");
    assert_eq!(
        session.plan().credential_reference(),
        Some(&credential_reference())
    );
    assert_eq!(
        session.plan().access_status().credential(),
        CredentialState::Ready
    );
    assert!(
        !session
            .plan()
            .requirements()
            .access()
            .accepts_credential(CredentialState::NotRequired)
    );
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
    assert!(!format!("{:?}", agent.writes()).contains("fixture-dated.opaque-credential"));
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

#[test]
fn subscription_profile_mismatch_fails_before_the_version_probe() {
    let agent = FixtureHost::with_version(&DATED, Scenario::Success, QUALIFIED_BUILD);
    let host = ExecutionHostId::new("fixture-dated.host").expect("host");
    let approved = subscription_profile();
    for (id, mechanism, metering, audience, authority, reference) in [
        (
            "fixture-dated.other-profile",
            CredentialMechanism::InteractiveOauth,
            EntitlementMetering::SubscriptionAllowance,
            SUBSCRIPTION_AUDIENCE,
            AUTHORITY,
            Some(credential_reference()),
        ),
        (
            SUBSCRIPTION_PROFILE,
            CredentialMechanism::LocalUnauthenticated,
            EntitlementMetering::SubscriptionAllowance,
            SUBSCRIPTION_AUDIENCE,
            AUTHORITY,
            Some(credential_reference()),
        ),
        (
            SUBSCRIPTION_PROFILE,
            CredentialMechanism::InteractiveOauth,
            EntitlementMetering::Unknown,
            SUBSCRIPTION_AUDIENCE,
            AUTHORITY,
            Some(credential_reference()),
        ),
        (
            SUBSCRIPTION_PROFILE,
            CredentialMechanism::InteractiveOauth,
            EntitlementMetering::SubscriptionAllowance,
            "fixture-dated.foreign-audience",
            AUTHORITY,
            Some(credential_reference()),
        ),
        (
            SUBSCRIPTION_PROFILE,
            CredentialMechanism::InteractiveOauth,
            EntitlementMetering::SubscriptionAllowance,
            SUBSCRIPTION_AUDIENCE,
            SupportAuthority::ProviderSupported,
            Some(credential_reference()),
        ),
        (
            SUBSCRIPTION_PROFILE,
            CredentialMechanism::InteractiveOauth,
            EntitlementMetering::SubscriptionAllowance,
            SUBSCRIPTION_AUDIENCE,
            AUTHORITY,
            None,
        ),
    ] {
        let profile = AccessProfile::new(
            AccessProfileId::new(id).expect("profile id"),
            mechanism,
            metering,
            EndpointAudience::new(audience).expect("audience"),
            authority,
        );
        let profile = match reference {
            Some(reference) => profile.with_credential_reference(reference),
            None => profile,
        };
        assert_ne!(approved, profile);
        let discovery = DiscoveryHost::new(QUALIFIED_BUILD);
        let error = prepare_with_access(&agent, &host, &discovery, profile, CredentialState::Ready)
            .expect_err("descriptor rejects profile drift");
        assert_eq!(error.stage(), PreparationStage::AccessEvidence);
        assert_eq!(
            error.diagnostic().safe().code(),
            "swallowtail.fixture-dated.acp.preparation.access_profile_rejected"
        );
        assert!(discovery.observed_process().is_none());
    }
}

#[test]
fn subscription_preflight_requires_ready_credential_evidence() {
    let agent = FixtureHost::with_version(&DATED, Scenario::Success, QUALIFIED_BUILD);
    let host = ExecutionHostId::new("fixture-dated.host").expect("host");
    for credential in [CredentialState::NotRequired, CredentialState::Expired] {
        let prepared = prepare_with_access(
            &agent,
            &host,
            &DiscoveryHost::new(QUALIFIED_BUILD),
            subscription_profile(),
            credential,
        )
        .expect("valid profile and artifact");
        let error = prepared
            .prepare_session(session_input())
            .expect_err("credential is not ready");
        assert_eq!(error.stage(), PreparationStage::Preflight);
        assert!(!agent.process_started());
    }
}

#[test]
fn driver_rejects_a_plan_bound_to_a_different_credential_reference() {
    let agent = FixtureHost::with_version(&DATED, Scenario::Success, QUALIFIED_BUILD);
    let host = ExecutionHostId::new("fixture-dated.host").expect("host");
    let approved = prepare(&agent, &host, QUALIFIED_BUILD).expect("approved integration");
    let other = prepare_with_access(
        &agent,
        &host,
        &DiscoveryHost::new(QUALIFIED_BUILD),
        subscription_profile().with_credential_reference(
            CredentialRef::new("fixture-dated.other").expect("credential"),
        ),
        CredentialState::Ready,
    )
    .expect("second integration");
    let session = other.prepare_session(session_input()).expect("preflight");
    let error = block_on(approved.low_level_driver().open_session(
        session.plan().clone(),
        session.request().clone(),
        agent.services(host),
    ))
    .err()
    .expect("foreign credential reference");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.fixture-dated.acp.access_profile_rejected"
    );
    assert!(!agent.process_started());
}

fn credential_reference() -> CredentialRef {
    CredentialRef::new("fixture-dated.opaque-credential").expect("credential reference")
}

fn subscription_profile() -> AccessProfile {
    let profile = DATED
        .access_profile(AccessProfileId::new("fixture-dated.host-profile").expect("profile"))
        .with_credential_reference(credential_reference());
    assert_eq!(profile.id().as_str(), SUBSCRIPTION_PROFILE);
    assert_eq!(
        profile.credential_mechanism(),
        &CredentialMechanism::InteractiveOauth
    );
    assert_eq!(
        profile.entitlement_metering(),
        &EntitlementMetering::SubscriptionAllowance
    );
    assert_eq!(profile.endpoint_audience().as_str(), SUBSCRIPTION_AUDIENCE);
    assert_eq!(profile.support_authority(), AUTHORITY);
    profile
}

fn prepare(
    agent: &FixtureHost,
    host: &ExecutionHostId,
    version: &str,
) -> Result<AcpPreparedIntegration, PreparationFailure> {
    prepare_with_access(
        agent,
        host,
        &DiscoveryHost::new(version),
        subscription_profile(),
        CredentialState::Ready,
    )
}

fn prepare_with_access(
    agent: &FixtureHost,
    host: &ExecutionHostId,
    discovery: &DiscoveryHost,
    profile: AccessProfile,
    credential: CredentialState,
) -> Result<AcpPreparedIntegration, PreparationFailure> {
    let services = agent.services(host.clone()).with_process(
        discovery
            .services(host.clone())
            .process()
            .expect("probe service")
            .clone(),
    );
    let access_id = profile.id().clone();
    let authority = profile.support_authority();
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
            profile,
            PreparedAccessEvidence::caller_asserted(AccessStatus::new(
                access_id,
                credential,
                EntitlementState::Available,
                EndpointAuthorization::Allowed,
                RuntimeReadiness::Ready,
                authority,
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
