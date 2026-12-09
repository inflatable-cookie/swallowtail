use crate::{
    AcpHarness,
    access::{AccessPolicy, ready_access},
    descriptor::AgentInfo,
    selection::VersionProbe,
};
use swallowtail_acp_client::{
    AcpActivityConfig, AcpDiagnostics, MessageClassification, PlanProjection,
    default_permission_namespace,
};
use swallowtail_core::{
    CredentialMechanism, CredentialState, EntitlementMetering, InterfaceBehaviorRevision,
    InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId, InterfaceNewerVersionPosture,
    InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis, InterfaceVersionBinding,
    InterfaceVersionScheme, InterfaceVersionSegment, SafeDiagnostic, SupportAuthority,
};
use swallowtail_runtime::{RuntimeFailure, installed_probe_codes};

const KIMI_AXIS: &str = "kimi-code.executable";
const KIMI_LATEST_QUALIFIED: &str = "0.38.0";
const MAX_VERSION_BYTES: usize = 64;

/// Exact ACP points rejected for an uncontained process-authority change
/// (Research 270, Research 325, Research 403).
const ACP_EXCLUDED_AUTHORITY_VERSIONS: [&str; 2] = ["0.39.0", "0.39.1"];

/// Kimi Code ACP over the host-approved `kimi acp` entry point.
///
/// The claim stays at `0.28.1` plus `0.29.0..=0.38.0` under `QualifiedOnly`
/// with `0.39.0` and `0.39.1` explicitly excluded. Research 403 found no
/// shipped per-session control in `0.39.0..=2.1.1` that disables or
/// host-mediates both provider-local spawn branches under Contract 015, so
/// this descriptor keeps `terminal: false` and does not widen process
/// authority.
pub static KIMI: AcpHarness = AcpHarness {
    route: "kimi-code.acp",
    driver_id: "swallowtail.kimi.acp",
    family: "kimi-code",
    label: "Kimi Code",
    scope_prefix: "kimi-acp",
    arguments: &["acp"],
    agent_info: AgentInfo::Required {
        name: "Kimi Code CLI",
    },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy {
        audience: "kimi-code-membership",
        profile_label: "membership OAuth",
        policy_id: "kimi-prepared-ambient",
        fixed_profile_id: None,
        mechanism: CredentialMechanism::InteractiveOauth,
        metering: EntitlementMetering::SubscriptionAllowance,
        authority: SupportAuthority::IntegrationMaintainerSupported,
        requires_credential_reference: true,
        session_requirements: |id, authority| ready_access(id, CredentialState::Ready, authority),
    },
    version: VersionProbe {
        executable: "kimi",
        probe_args: &["--version"],
        axis: KIMI_AXIS,
        latest_qualified: Some(KIMI_LATEST_QUALIFIED),
        claim: Some(kimi_acp_claim),
        bind: bind_kimi_release,
        parse_stdout: parse_kimi_stdout,
    },
    probe_codes: installed_probe_codes!("swallowtail.kimi"),
    http_mcp: None,
    diagnostics: diagnostics!(
        "swallowtail.kimi.acp",
        "kimi-code.acp",
        "kimi-acp",
        "Kimi Code",
        no_kimi_auth_error
    ),
    code: |failure| route_code!("swallowtail.kimi.acp", failure),
    stop_reason_policy: swallowtail_acp_client::StopReasonPolicy::Standard,
    auth_required_stop: None,
    content_unsupported: || {
        route_failure!(
            "swallowtail.kimi.acp",
            "Kimi Code",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn no_kimi_auth_error(_: &str) -> Option<RuntimeFailure> {
    None
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn kimi_axis() -> InterfaceVersionAxis {
    InterfaceVersionAxis::new(KIMI_AXIS).expect("static Kimi release axis is valid")
}

fn version(value: &str) -> Option<InterfaceVersion> {
    InterfaceVersion::new(value).ok()
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn behavior(value: &str) -> InterfaceBehaviorRevision {
    InterfaceBehaviorRevision::new(value).expect("static Kimi behavior is valid")
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn kimi_acp_claim() -> InterfaceCompatibilityClaim {
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new("kimi.acp.executable-window-5")
            .expect("static Kimi claim id is valid"),
        kimi_axis(),
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [
            InterfaceVersionSegment::exact(
                version("0.28.1").expect("static Kimi version is valid"),
                behavior("kimi.acp.reasoning.legacy-select-v1"),
                InterfaceSupportStatus::Deprecated,
            ),
            InterfaceVersionSegment::new(
                version("0.29.0").expect("static Kimi version is valid"),
                version(KIMI_LATEST_QUALIFIED).expect("static Kimi version is valid"),
                behavior("kimi.acp.reasoning.declared-effort-v2"),
                InterfaceSupportStatus::Maintained,
            ),
        ],
        ACP_EXCLUDED_AUTHORITY_VERSIONS
            .into_iter()
            .map(|value| version(value).expect("static Kimi exclusion is valid")),
    )
    .expect("static Kimi compatibility claim is valid")
}

fn bind_kimi_release(value: &str) -> Option<InterfaceVersionBinding> {
    if value.is_empty()
        || value.len() > MAX_VERSION_BYTES
        || value.trim() != value
        || value.chars().any(char::is_control)
        || semver::Version::parse(value).is_err()
    {
        return None;
    }
    Some(InterfaceVersionBinding::new(
        kimi_axis(),
        InterfaceVersion::new(value).ok()?,
    ))
}

fn parse_kimi_stdout(output: &[u8]) -> Option<InterfaceVersionBinding> {
    let output = std::str::from_utf8(output).ok()?;
    let value = output.strip_suffix('\n').unwrap_or(output);
    if value.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    bind_kimi_release(value)
}
