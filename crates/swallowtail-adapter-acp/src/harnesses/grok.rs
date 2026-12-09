use crate::{
    AcpHarness,
    access::{AccessPolicy, ready_access},
    descriptor::{AgentInfo, PostInitializeAuth},
    selection::VersionProbe,
};
use swallowtail_acp_client::{
    AcpActivityConfig, AcpDiagnostics, MessageClassification, PlanProjection,
    default_permission_namespace,
};
use swallowtail_core::{
    CredentialMechanism, CredentialState, EntitlementMetering, InstallGuidance,
    InterfaceBehaviorRevision, InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId,
    InterfaceNewerVersionPosture, InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis,
    InterfaceVersionBinding, InterfaceVersionScheme, InterfaceVersionSegment, SafeDiagnostic,
    SupportAuthority,
};
use swallowtail_runtime::{RuntimeFailure, installed_probe_codes};

const GROK_AXIS: &str = "grok-build.executable";
const GROK_LATEST_QUALIFIED: &str = "1.0.46";
const MAX_VERSION_BYTES: usize = 64;

const GROK_BUILD_INSTALL_GUIDANCE: InstallGuidance = InstallGuidance::new(
    "Grok Build",
    "curl -fsSL https://x.ai/cli/install.sh | bash",
    "https://docs.x.ai/build/overview",
    "2026-09-06",
);

const QUALIFIED_RUNTIME_BUILD_IDS: &[(&str, &str)] = &[
    ("0.2.114", "0c785038798"),
    ("0.2.115", "dd16b5eb7d50"),
    ("0.2.116", "99b387d2cc0e"),
    ("0.2.117", "f1c06093089f"),
    ("1.0.4", "d846eb93d94d"),
    ("1.0.5", "5115b46bc909"),
    ("1.0.6", "24c70bc7ffdd"),
    ("1.0.7", "325eae35b09b"),
    ("1.0.8", "95f4d452703b"),
    ("1.0.9", "d5a34fd40c84"),
    ("1.0.10", "5992780042ca"),
    ("1.0.11", "6870d7b2fdb7"),
    ("1.0.12", "ece2b556c271"),
    ("1.0.13", "5e9a58528b76"),
    ("1.0.14", "dbb9bc1e773c"),
    ("1.0.15", "9df779fea880"),
    ("1.0.16", "a0239a2688c1"),
    ("1.0.17", "a549186d9d39"),
    ("1.0.18", "ea950872ad51"),
    ("1.0.19", "6b38df55f6b2"),
    ("1.0.20", "df7ef6ad56ed"),
    ("1.0.21", "3aedf38d5cfb"),
    ("1.0.22", "8f40483ca2a5"),
    ("1.0.23", "7fa0ca2c9e6a"),
    ("1.0.24", "68e414c661e3"),
    ("1.0.25", "f7e67d6988e2"),
    ("1.0.26", "fadad3468632"),
    ("1.0.27", "a538938e5720"),
    ("1.0.28", "cae16d2533b6"),
    ("1.0.29", "4c83f16c3e10"),
    ("1.0.30", "04b7ffed98c6"),
    ("1.0.31", "b44e0bc0a8e0"),
    ("1.0.32", "e21ee47a3bbf"),
    ("1.0.33", "ff317a6753d1"),
    ("1.0.34", "3736acbc8658"),
    ("1.0.35", "d949da3917a8"),
    ("1.0.36", "9ecab0bec61e"),
    ("1.0.37", "7bb320867c4f"),
    ("1.0.38", "41b9d57a3b9a"),
    ("1.0.39", "0b340e9ac868"),
    ("1.0.40", "eb1a2256660d"),
    ("1.0.41", "4220f3b224a6"),
    ("1.0.42", "4651fbdf9f13"),
    ("1.0.43", "65c3c5803056"),
    ("1.0.44", "5b807183dd79"),
    ("1.0.45", "c33bff361a6f"),
    ("1.0.46", "2765805b9442"),
];

/// Grok Build ACP over the host-approved `grok --no-auto-update agent stdio` entry point.
pub static GROK: AcpHarness = AcpHarness {
    route: "grok-build.acp",
    driver_id: "swallowtail.grok-build.acp",
    family: "grok-build",
    label: "Grok Build",
    scope_prefix: "grok-acp",
    arguments: &["--no-auto-update", "agent", "stdio"],
    agent_info: AgentInfo::MetaAgentVersion,
    post_initialize_auth: Some(PostInitializeAuth {
        method_id: "cached_token",
        headless_meta: true,
    }),
    install_guidance: Some(GROK_BUILD_INSTALL_GUIDANCE),
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy {
        audience: "grok-build.subscription",
        profile_label: "subscription OAuth",
        policy_id: "grok-prepared-ambient-acp",
        fixed_profile_id: Some("grok-build.subscription.delegated-oauth"),
        mechanism: CredentialMechanism::InteractiveOauth,
        metering: EntitlementMetering::SubscriptionAllowance,
        authority: SupportAuthority::ProviderSupported,
        requires_credential_reference: true,
        session_requirements: |id, authority| ready_access(id, CredentialState::Ready, authority),
    },
    version: VersionProbe {
        executable: "grok",
        probe_args: &["--no-auto-update", "--version"],
        axis: GROK_AXIS,
        latest_qualified: Some(GROK_LATEST_QUALIFIED),
        claim: Some(grok_acp_claim),
        bind: bind_grok_release,
        parse_stdout: parse_grok_stdout,
    },
    probe_codes: installed_probe_codes!("swallowtail.grok"),
    http_mcp: None,
    diagnostics: diagnostics!(
        "swallowtail.grok-build.acp",
        "grok-build.acp",
        "grok-acp",
        "Grok Build",
        no_grok_auth_error
    ),
    code: |failure| route_code!("swallowtail.grok-build.acp", failure),
    stop_reason_policy: swallowtail_acp_client::StopReasonPolicy::Standard,
    auth_required_stop: None,
    content_unsupported: || {
        route_failure!(
            "swallowtail.grok-build.acp",
            "Grok Build",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn no_grok_auth_error(_: &str) -> Option<RuntimeFailure> {
    None
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn grok_axis() -> InterfaceVersionAxis {
    InterfaceVersionAxis::new(GROK_AXIS).expect("static Grok release axis is valid")
}

fn version(value: &str) -> Option<InterfaceVersion> {
    InterfaceVersion::new(value).ok()
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn behavior(value: &str) -> InterfaceBehaviorRevision {
    InterfaceBehaviorRevision::new(value).expect("static Grok behavior is valid")
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn grok_acp_claim() -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new("grok-build.acp.executable-window-2")
            .expect("static Grok claim id is valid"),
        grok_axis(),
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::AllowUnverified,
        [
            InterfaceVersionSegment::new(
                version("0.2.114").expect("static Grok version is valid"),
                version("0.2.116").expect("static Grok version is valid"),
                behavior("grok-build.acp-v1.cached-token-activation-v1"),
                InterfaceSupportStatus::Deprecated,
            ),
            InterfaceVersionSegment::exact(
                version("0.2.117").expect("static Grok version is valid"),
                behavior("grok-build.acp-v1.cached-token-task-control-v2"),
                InterfaceSupportStatus::Deprecated,
            ),
            InterfaceVersionSegment::new(
                version("1.0.4").expect("static Grok version is valid"),
                version(GROK_LATEST_QUALIFIED).expect("static Grok version is valid"),
                behavior("grok-build.acp-v1.cached-token-model-4-6-v3"),
                InterfaceSupportStatus::Maintained,
            ),
        ],
        [],
    )
    .expect("static Grok compatibility claim is valid")
}

fn bind_grok_release(value: &str) -> Option<InterfaceVersionBinding> {
    if value.is_empty()
        || value.len() > MAX_VERSION_BYTES
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return None;
    }
    let parsed = semver::Version::parse(value).ok()?;
    if !parsed.pre.is_empty() {
        return None;
    }
    Some(InterfaceVersionBinding::new(
        grok_axis(),
        InterfaceVersion::new(value).ok()?,
    ))
}

fn parse_grok_stdout(output: &[u8]) -> Option<InterfaceVersionBinding> {
    let output = std::str::from_utf8(output).ok()?;
    let line = output.strip_suffix('\n').unwrap_or(output);
    let body = line.strip_prefix("grok ")?.strip_suffix(" [stable]")?;
    let (version, rest) = body.split_once(" (")?;
    let revision = rest.strip_suffix(')')?;
    if !(7..=40).contains(&revision.len()) || !revision.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    if QUALIFIED_RUNTIME_BUILD_IDS
        .iter()
        .find_map(|(candidate, expected)| (*candidate == version).then_some(*expected))
        .is_some_and(|expected| revision != expected)
    {
        return None;
    }
    bind_grok_release(version)
}
