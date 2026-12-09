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

const CURSOR_AXIS: &str = "cursor-agent.release-date";
const CURSOR_BEHAVIOR: &str = "cursor-agent.acp-v1.interactive-v1";
const CURSOR_LATEST_QUALIFIED: &str = "2026-10-01";
const RAW_VERSION_BYTES: usize = 18;
const BUILD_REVISION_BYTES: usize = 7;

const QUALIFIED_ACP_BUILDS: [(&str, &str); 12] = [
    ("2026-07-01", "41b2de7"),
    ("2026-07-23", "e383d2b"),
    ("2026-08-04", "aaa8809"),
    ("2026-08-11", "e8db854"),
    ("2026-08-31", "4057e58"),
    ("2026-09-02", "c22c1a3"),
    ("2026-09-10", "fd3934a"),
    ("2026-09-15", "d2fe57e"),
    ("2026-09-18", "9a7762b"),
    ("2026-09-26", "dd393fe"),
    ("2026-09-28", "64d2043"),
    ("2026-10-01", "14929f9"),
];

/// Cursor Agent ACP over the host-approved `cursor-agent acp` entry point.
pub static CURSOR: AcpHarness = AcpHarness {
    route: "cursor-agent.acp",
    driver_id: "swallowtail.cursor-agent.acp",
    family: "cursor",
    label: "Cursor Agent",
    scope_prefix: "cursor-acp",
    arguments: &["acp"],
    // Frozen evidence establishes that Cursor Agent ACP omits agentInfo.
    agent_info: AgentInfo::MatchWhenPresent { name: "cursor" },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy {
        audience: "cursor-agent.subscription",
        profile_label: "subscription",
        policy_id: "cursor-prepared-ambient-acp",
        fixed_profile_id: None,
        mechanism: CredentialMechanism::LocalUnauthenticated,
        metering: EntitlementMetering::SubscriptionAllowance,
        authority: SupportAuthority::ProviderSupported,
        requires_credential_reference: false,
        session_requirements: |id, authority| {
            ready_access(id, CredentialState::NotRequired, authority)
        },
    },
    version: VersionProbe {
        executable: "cursor-agent",
        probe_args: &["--version"],
        axis: CURSOR_AXIS,
        latest_qualified: Some(CURSOR_LATEST_QUALIFIED),
        claim: Some(cursor_acp_claim),
        bind: bind_cursor_release,
        parse_stdout: parse_cursor_stdout,
    },
    probe_codes: installed_probe_codes!("swallowtail.cursor"),
    http_mcp: None,
    diagnostics: diagnostics!(
        "swallowtail.cursor-agent.acp",
        "cursor-agent.acp",
        "cursor-acp",
        "Cursor Agent",
        no_cursor_auth_error
    ),
    code: |failure| route_code!("swallowtail.cursor-agent.acp", failure),
    stop_reason_policy: swallowtail_acp_client::StopReasonPolicy::Standard,
    auth_required_stop: None,
    content_unsupported: || {
        route_failure!(
            "swallowtail.cursor-agent.acp",
            "Cursor Agent",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn no_cursor_auth_error(_: &swallowtail_protocol_acp::RpcError) -> Option<RuntimeFailure> {
    None
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn cursor_axis() -> InterfaceVersionAxis {
    InterfaceVersionAxis::new(CURSOR_AXIS).expect("static Cursor release axis is valid")
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn cursor_acp_claim() -> InterfaceCompatibilityClaim {
    let behavior =
        InterfaceBehaviorRevision::new(CURSOR_BEHAVIOR).expect("static Cursor behavior is valid");
    let segments = QUALIFIED_ACP_BUILDS
        .into_iter()
        .map(|(date, _build)| {
            InterfaceVersion::new(date).map(|version| {
                InterfaceVersionSegment::exact(
                    version,
                    behavior.clone(),
                    InterfaceSupportStatus::Maintained,
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .expect("static Cursor dates are valid");
    InterfaceCompatibilityClaim::new(
        InterfaceCompatibilityClaimId::new("cursor-agent.acp.release-window-3")
            .expect("static Cursor ACP claim id is valid"),
        cursor_axis(),
        InterfaceVersionScheme::CalendarDate,
        InterfaceNewerVersionPosture::AllowUnverified,
        segments,
        [],
    )
    .expect("static Cursor ACP compatibility claim is valid")
}

fn bind_cursor_release(value: &str) -> Option<InterfaceVersionBinding> {
    if value.len() != RAW_VERSION_BYTES
        || value.trim() != value
        || !value.is_ascii()
        || value.chars().any(char::is_control)
    {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes[4] != b'.' || bytes[7] != b'.' || bytes[10] != b'-' {
        return None;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year = value[..4].parse::<u16>().ok()?;
    let month = value[5..7].parse::<u8>().ok()?;
    let day = value[8..10].parse::<u8>().ok()?;
    if !valid_calendar_date(year, month, day) {
        return None;
    }
    let date = format!("{}-{}-{}", &value[0..4], &value[5..7], &value[8..10]);
    let build = &value[11..];
    if build.len() != BUILD_REVISION_BYTES
        || !build
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    for (qualified_date, qualified_build) in QUALIFIED_ACP_BUILDS {
        if date == qualified_date && build != qualified_build {
            return None;
        }
    }
    let version = InterfaceVersion::new(date).ok()?;
    Some(InterfaceVersionBinding::new(cursor_axis(), version))
}

fn parse_cursor_stdout(output: &[u8]) -> Option<InterfaceVersionBinding> {
    let output = std::str::from_utf8(output).ok()?;
    let value = output.strip_suffix('\n').unwrap_or(output);
    if value.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    bind_cursor_release(value)
}

const fn valid_calendar_date(year: u16, month: u8, day: u8) -> bool {
    let maximum = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(400) || (year.is_multiple_of(4) && !year.is_multiple_of(100)) => {
            29
        }
        2 => 28,
        _ => return false,
    };
    day > 0 && day <= maximum
}
