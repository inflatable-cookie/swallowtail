use crate::{
    AcpHarness,
    access::AccessPolicy,
    descriptor::{AgentInfo, HttpMcp},
    mcp::AcpMcpGate,
    selection::VersionProbe,
};
use swallowtail_acp_client::{
    AcpActivityConfig, AcpDiagnostics, AcpMcpDiagnostics, MessageClassification, PlanProjection,
    StopReasonPolicy, default_permission_namespace,
};
use swallowtail_core::{
    EntitlementMetering, InterfaceBehaviorRevision, InterfaceCompatibilityClaim,
    InterfaceCompatibilityClaimId, InterfaceNewerVersionPosture, InterfaceSupportStatus,
    InterfaceVersion, InterfaceVersionAxis, InterfaceVersionBinding, InterfaceVersionScheme,
    InterfaceVersionSegment, SafeDiagnostic, SupportAuthority,
};
use swallowtail_runtime::{RuntimeFailure, installed_probe_codes};

mod semantic_releases;

use semantic_releases::{SemanticReleases, SemanticSegment, SemanticWindow};

macro_rules! route_diagnostic {
    ($driver:literal, $label:literal, $code:literal, $message:literal) => {
        SafeDiagnostic::new(concat!($driver, ".", $code), concat!($label, $message))
    };
}

macro_rules! route_failure {
    ($driver:literal, $label:literal, $code:literal, $message:literal) => {
        RuntimeFailure::new(route_diagnostic!($driver, $label, $code, $message))
    };
}

// The ACP client uses non-capturing factories for route-scoped failures.
macro_rules! diagnostics {
    ($driver:literal, $route:literal, $scope:literal, $label:literal, $classify:path) => {
        diagnostics!(
            $driver,
            $route,
            $scope,
            $label,
            $classify,
            MessageClassification::Standard
        )
    };
    ($driver:literal, $route:literal, $scope:literal, $label:literal, $classify:path, $classification:path) => {
        AcpDiagnostics {
            route_name: $route,
            activity: AcpActivityConfig {
                id_prefix: $scope,
                namespace_prefix: $route,
                plan_projection: PlanProjection::Ignore,
                message_classification: $classification,
                malformed: || {
                    route_failure!(
                        $driver,
                        $label,
                        "malformed_message",
                        " returned a malformed ACP message"
                    )
                },
            },
            malformed: || {
                route_failure!(
                    $driver,
                    $label,
                    "malformed_message",
                    " returned a malformed ACP message"
                )
            },
            protocol_failure: || {
                route_failure!($driver, $label, "protocol_failed", " ACP transport failed")
            },
            version_mismatch: || {
                route_failure!(
                    $driver,
                    $label,
                    "version_mismatch",
                    " negotiated an incompatible ACP version"
                )
            },
            connection_closed: || {
                route_failure!(
                    $driver,
                    $label,
                    "connection_closed",
                    " ACP connection is closed"
                )
            },
            correlation_limit: || {
                route_failure!(
                    $driver,
                    $label,
                    "correlation_limit",
                    " ACP request correlation limit was exceeded"
                )
            },
            session_duplicate: || {
                route_failure!(
                    $driver,
                    $label,
                    "session_duplicate",
                    " returned more than one ACP session"
                )
            },
            turn_active: || {
                route_failure!(
                    $driver,
                    $label,
                    "turn_active",
                    " session already has an active turn"
                )
            },
            unknown_response: || {
                route_failure!(
                    $driver,
                    $label,
                    "unknown_response",
                    " returned an unknown ACP response"
                )
            },
            update_without_turn: || {
                route_failure!(
                    $driver,
                    $label,
                    "update_without_turn",
                    " updated a session without an active turn"
                )
            },
            agent_cancel_unsupported: || {
                route_failure!(
                    $driver,
                    $label,
                    "agent_cancel_unsupported",
                    " sent an unsupported client cancellation notification"
                )
            },
            notification_unsupported: || {
                route_failure!(
                    $driver,
                    $label,
                    "notification_unsupported",
                    " sent an unsupported ACP notification"
                )
            },
            callback_unsupported: || {
                route_failure!(
                    $driver,
                    $label,
                    "callback_unsupported",
                    " requested an unsupported ACP client callback"
                )
            },
            permission_without_turn: || {
                route_failure!(
                    $driver,
                    $label,
                    "permission_without_turn",
                    " requested permission without an active turn"
                )
            },
            session_mismatch_callback: || {
                route_failure!(
                    $driver,
                    $label,
                    "session_mismatch",
                    " callback does not match the active session"
                )
            },
            session_mismatch_update: || {
                route_failure!(
                    $driver,
                    $label,
                    "session_mismatch",
                    " update does not match the active session"
                )
            },
            process_cleanup_failed: || {
                route_diagnostic!(
                    $driver,
                    $label,
                    "process_cleanup_failed",
                    " process cleanup failed"
                )
            },
            cleanup_missing: || {
                route_diagnostic!(
                    $driver,
                    $label,
                    "cleanup_missing",
                    " process cleanup did not complete"
                )
            },
            connection_ended: || {
                route_failure!($driver, $label, "connection_ended", " ACP connection ended")
            },
            output_limit_exceeded: || {
                route_failure!(
                    $driver,
                    $label,
                    "output_limit_exceeded",
                    " output exceeded the adapter limit"
                )
            },
            prompt_stopped: || {
                route_diagnostic!(
                    $driver,
                    $label,
                    "prompt_stopped",
                    " stopped before completing the turn"
                )
            },
            stop_reason_unsupported: || {
                route_failure!(
                    $driver,
                    $label,
                    "stop_reason_unsupported",
                    " returned an unsupported ACP stop reason"
                )
            },
            task_service_missing: || {
                route_failure!(
                    $driver,
                    $label,
                    "task_service_missing",
                    " ACP requires a scoped task service"
                )
            },
            task_join_failed: || {
                route_diagnostic!(
                    $driver,
                    $label,
                    "task_join_failed",
                    " ACP protocol task did not join cleanly"
                )
            },
            turn_join_failed: || {
                route_diagnostic!(
                    $driver,
                    $label,
                    "turn_join_failed",
                    " ACP prompt task did not join cleanly"
                )
            },
            resource_release_failed: || {
                route_diagnostic!(
                    $driver,
                    $label,
                    "resource_release_failed",
                    " ACP working-resource service disappeared during cleanup"
                )
            },
            classify_rpc_error: |error| {
                $classify(error.message()).unwrap_or_else(|| {
                    route_failure!(
                        $driver,
                        $label,
                        "request_rejected",
                        " rejected an ACP request"
                    )
                })
            },
            permission_namespace: default_permission_namespace,
            unsupported: |feature| {
                RuntimeFailure::new(SafeDiagnostic::new(
                    concat!($driver, ".unsupported"),
                    format!(
                        concat!($label, " ACP does not support requested {}"),
                        feature
                    ),
                ))
            },
        }
    };
}

macro_rules! http_mcp {
    ($driver:literal, $label:literal, $name:literal, $gates:expr) => {
        HttpMcp {
            diagnostics: AcpMcpDiagnostics {
                reserved_name: $name,
                name_collision: || route_failure!(
                    $driver, $label, "mcp_name_collision",
                    " ACP binds consumer MCP declarations to one route-owned server name"
                ),
                http_invalid: || route_failure!(
                    $driver, $label, "mcp_http_invalid",
                    " ACP HTTP MCP declarations require a non-empty name, an absolute http or https URL, and well-formed header names"
                ),
            },
            gates: $gates,
        }
    };
}

const GOOSE_RELEASES: SemanticReleases = SemanticReleases {
    executable: "goose",
    axis: "goose.release",
    claim_id: "goose.acp.release-window-1",
    behavior: "goose.acp.stdio-v2.auth-required",
    qualified: &[
        "1.50.1", "1.51.0", "1.52.0", "1.53.0", "1.54.0", "1.55.0", "1.56.0", "1.57.0", "1.58.0",
        "1.58.1", "1.59.0",
    ],
    newer: InterfaceNewerVersionPosture::AllowUnverified,
};

/// Goose ACP over the host-approved `goose acp` entry point.
pub static GOOSE: AcpHarness = AcpHarness {
    route: "goose.acp",
    driver_id: "swallowtail.goose.acp",
    family: "goose",
    label: "Goose",
    scope_prefix: "goose-acp",
    arguments: &["acp"],
    agent_info: AgentInfo::Required { name: "goose" },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy::local(
        "goose.local-config",
        "local-config",
        "goose-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: GOOSE_RELEASES.executable,
        probe_args: &["--version"],
        axis: GOOSE_RELEASES.axis,
        latest_qualified: Some(GOOSE_RELEASES.latest_qualified()),
        claim: Some(|| GOOSE_RELEASES.claim()),
        bind: |value| GOOSE_RELEASES.bind(value),
        parse_stdout: |stdout| GOOSE_RELEASES.parse_stdout(stdout),
    },
    probe_codes: installed_probe_codes!("swallowtail.goose"),
    http_mcp: Some(http_mcp!(
        "swallowtail.goose.acp",
        "Goose",
        "swallowtail-goose-acp",
        &[]
    )),
    diagnostics: diagnostics!(
        "swallowtail.goose.acp",
        "goose.acp",
        "goose-acp",
        "Goose",
        goose_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.goose.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.goose.acp",
            "Goose",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn goose_auth_error(message: &str) -> Option<RuntimeFailure> {
    if message == "auth_required" {
        Some(route_failure!(
            "swallowtail.goose.acp",
            "Goose",
            "auth_required",
            " requires host-owned credentials before ACP work"
        ))
    } else if message.contains("Failed to resolve provider")
        || message.contains("Failed to resolve model")
    {
        Some(route_failure!(
            "swallowtail.goose.acp",
            "Goose",
            "host_provider_unconfigured",
            " ACP requires a host-owned provider and model before session work"
        ))
    } else {
        None
    }
}

const KIRO_RELEASES: SemanticReleases = SemanticReleases {
    executable: "kiro-cli",
    axis: "kiro-cli.release",
    claim_id: "kiro.acp.release-window-1",
    behavior: "kiro.acp.stdio-v1",
    // Contract 023 holds this claim until exact ACP owner-state proof.
    qualified: &["2.21.4"],
    newer: InterfaceNewerVersionPosture::QualifiedOnly,
};

/// Kiro ACP over the host-approved `kiro-cli acp` entry point.
pub static KIRO: AcpHarness = AcpHarness {
    route: "kiro.acp",
    driver_id: "swallowtail.kiro.acp",
    family: "kiro-cli",
    label: "Kiro",
    scope_prefix: "kiro-acp",
    arguments: &["acp"],
    // Frozen evidence does not establish that Kiro supplies agentInfo.
    agent_info: AgentInfo::MatchWhenPresent { name: "kiro-cli" },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy::local(
        "kiro.local-account",
        "local-account",
        "kiro-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: KIRO_RELEASES.executable,
        probe_args: &["--version"],
        axis: KIRO_RELEASES.axis,
        latest_qualified: Some(KIRO_RELEASES.latest_qualified()),
        claim: Some(|| KIRO_RELEASES.claim()),
        bind: |value| KIRO_RELEASES.bind(value),
        parse_stdout: |stdout| KIRO_RELEASES.parse_stdout(stdout),
    },
    probe_codes: installed_probe_codes!("swallowtail.kiro"),
    http_mcp: Some(http_mcp!(
        "swallowtail.kiro.acp",
        "Kiro",
        "swallowtail-kiro-acp",
        &[
            AcpMcpGate::InitializeAdvertisementUnproven,
            AcpMcpGate::GovernanceDisabled,
            AcpMcpGate::AgentConfigurationOverride,
        ]
    )),
    diagnostics: diagnostics!(
        "swallowtail.kiro.acp",
        "kiro.acp",
        "kiro-acp",
        "Kiro",
        kiro_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.kiro.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.kiro.acp",
            "Kiro",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn kiro_auth_error(message: &str) -> Option<RuntimeFailure> {
    if message.contains("not authenticated")
        || message.contains("sign in")
        || message.contains("API key")
    {
        Some(route_failure!(
            "swallowtail.kiro.acp",
            "Kiro",
            "host_auth_required",
            " ACP requires host-owned login or API key before session work"
        ))
    } else {
        None
    }
}

const CLINE_WINDOW: SemanticWindow = SemanticWindow {
    executable: "cline",
    axis: "cline.package",
    claim_id: "cline.acp.package-window-1",
    segments: &[SemanticSegment {
        baseline: "3.0.55",
        latest: "3.0.74",
        behavior: "cline.acp.stdio-v1",
    }],
    exclusions: &["3.0.59"],
    newer: InterfaceNewerVersionPosture::AllowUnverified,
    accept_executable_prefix: false,
    stable_only: true,
    max_bytes: 32,
};

/// Cline ACP over the host-approved `cline --acp` entry point.
pub static CLINE: AcpHarness = AcpHarness {
    route: "cline.acp",
    driver_id: "swallowtail.cline.acp",
    family: "cline",
    label: "Cline",
    scope_prefix: "cline-acp",
    arguments: &["--acp"],
    agent_info: AgentInfo::Required { name: "cline" },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: true,
    access: AccessPolicy::local_with_metering(
        "cline.local-account",
        "local-account",
        "cline-prepared-ambient-acp",
        EntitlementMetering::SubscriptionAllowance,
    ),
    version: VersionProbe {
        executable: CLINE_WINDOW.executable,
        probe_args: &["--version"],
        axis: CLINE_WINDOW.axis,
        latest_qualified: Some(CLINE_WINDOW.latest_qualified()),
        claim: Some(|| CLINE_WINDOW.claim()),
        bind: |value| CLINE_WINDOW.bind(value),
        parse_stdout: |stdout| CLINE_WINDOW.parse_stdout(stdout),
    },
    probe_codes: installed_probe_codes!("swallowtail.cline"),
    http_mcp: None,
    diagnostics: diagnostics!(
        "swallowtail.cline.acp",
        "cline.acp",
        "cline-acp",
        "Cline",
        cline_auth_error,
        MessageClassification::ModeAndWarning
    ),
    stop_reason_policy: StopReasonPolicy::ExtendedProviderStops,
    auth_required_stop: Some(|| {
        route_diagnostic!(
            "swallowtail.cline.acp",
            "Cline",
            "auth_required",
            " requires host-owned credentials before ACP work"
        )
    }),
    code: |failure| route_code!("swallowtail.cline.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.cline.acp",
            "Cline",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn cline_auth_error(message: &str) -> Option<RuntimeFailure> {
    if message == "auth_required" {
        Some(route_failure!(
            "swallowtail.cline.acp",
            "Cline",
            "auth_required",
            " requires host-owned credentials before ACP work"
        ))
    } else {
        None
    }
}

const DEEPAGENTS_WINDOW: SemanticWindow = SemanticWindow {
    executable: "deepagents-acp",
    axis: "deepagents-acp.package",
    claim_id: "deepagents.acp.package-window-1",
    segments: &[SemanticSegment {
        baseline: "0.1.30",
        latest: "0.1.34",
        behavior: "deepagents.acp.stdio-v1",
    }],
    exclusions: &[],
    newer: InterfaceNewerVersionPosture::QualifiedOnly,
    accept_executable_prefix: true,
    stable_only: true,
    max_bytes: 32,
};

/// Deep Agents ACP over the host-approved `deepagents-acp` entry point.
pub static DEEPAGENTS: AcpHarness = AcpHarness {
    route: "deepagents.acp",
    driver_id: "swallowtail.deepagents.acp",
    family: "deepagents-acp",
    label: "Deep Agents",
    scope_prefix: "deepagents-acp",
    arguments: &[],
    // CLI omits serverVersion, so agentInfo.version is constructor default 0.0.1.
    agent_info: AgentInfo::MatchNameWhenPresent {
        name: "deepagents-acp",
    },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy::local(
        "deepagents.provider-api-key",
        "provider-api-key",
        "deepagents-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: DEEPAGENTS_WINDOW.executable,
        probe_args: &["--version"],
        axis: DEEPAGENTS_WINDOW.axis,
        latest_qualified: Some(DEEPAGENTS_WINDOW.latest_qualified()),
        claim: Some(|| DEEPAGENTS_WINDOW.claim()),
        bind: |value| DEEPAGENTS_WINDOW.bind(value),
        parse_stdout: |stdout| DEEPAGENTS_WINDOW.parse_stdout(stdout),
    },
    probe_codes: installed_probe_codes!("swallowtail.deepagents"),
    http_mcp: None,
    diagnostics: diagnostics!(
        "swallowtail.deepagents.acp",
        "deepagents.acp",
        "deepagents-acp",
        "Deep Agents",
        deepagents_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.deepagents.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.deepagents.acp",
            "Deep Agents",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn deepagents_auth_error(message: &str) -> Option<RuntimeFailure> {
    if message.contains("not authenticated")
        || message.contains("sign in")
        || message.contains("API key")
    {
        Some(route_failure!(
            "swallowtail.deepagents.acp",
            "Deep Agents",
            "host_auth_required",
            " ACP requires host-owned login or API key before session work"
        ))
    } else {
        None
    }
}

const COPILOT_CLI_RELEASES: SemanticReleases = SemanticReleases {
    executable: "copilot",
    axis: "copilot-cli.package",
    claim_id: "copilot-cli.acp.package-window-1",
    behavior: "copilot-cli.acp.stdio-v1",
    qualified: &["1.0.80"],
    newer: InterfaceNewerVersionPosture::QualifiedOnly,
};

/// Copilot CLI ACP over the host-approved `copilot --acp --stdio` entry point.
///
/// Copilot CLI ACP is upstream public-preview (`ExperimentalObserved`).
pub static COPILOT_CLI: AcpHarness = AcpHarness {
    route: "copilot-cli.acp",
    driver_id: "swallowtail.copilot-cli.acp",
    family: "copilot-cli",
    label: "Copilot CLI",
    scope_prefix: "copilot-cli-acp",
    arguments: &["--acp", "--stdio"],
    // Initialize result fields are unrecovered from public Copilot source;
    // fail closed only if a present version drifts.
    agent_info: AgentInfo::MatchVersionWhenPresent,
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy::local(
        "copilot-cli.host-account",
        "host-account",
        "copilot-cli-prepared-ambient-acp",
    )
    .with_authority(SupportAuthority::ExperimentalObserved),
    version: VersionProbe {
        executable: COPILOT_CLI_RELEASES.executable,
        probe_args: &["--version"],
        axis: COPILOT_CLI_RELEASES.axis,
        latest_qualified: Some(COPILOT_CLI_RELEASES.latest_qualified()),
        claim: Some(|| COPILOT_CLI_RELEASES.claim()),
        bind: |value| COPILOT_CLI_RELEASES.bind(value),
        parse_stdout: |stdout| COPILOT_CLI_RELEASES.parse_stdout(stdout),
    },
    probe_codes: installed_probe_codes!("swallowtail.copilot-cli"),
    http_mcp: Some(http_mcp!(
        "swallowtail.copilot-cli.acp",
        "Copilot CLI",
        "swallowtail-copilot-cli-acp",
        &[]
    )),
    diagnostics: diagnostics!(
        "swallowtail.copilot-cli.acp",
        "copilot-cli.acp",
        "copilot-cli-acp",
        "Copilot CLI",
        copilot_cli_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.copilot-cli.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.copilot-cli.acp",
            "Copilot CLI",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn copilot_cli_auth_error(message: &str) -> Option<RuntimeFailure> {
    let message = message.to_ascii_lowercase();
    if message.contains("unauthorized")
        || message.contains("unauthenticated")
        || message.contains("not logged in")
    {
        Some(route_failure!(
            "swallowtail.copilot-cli.acp",
            "Copilot CLI",
            "host_auth_required",
            " ACP requires host-owned GitHub login or BYOK before session work"
        ))
    } else {
        None
    }
}

const GEMINI_CLI_WINDOW: SemanticWindow = SemanticWindow {
    executable: "gemini",
    axis: "gemini-cli.acp-agent",
    claim_id: "gemini-cli.acp.window-1",
    segments: &[
        SemanticSegment {
            baseline: "0.51.0",
            latest: "0.61.0",
            behavior: "gemini-cli.acp.v0.51.0",
        },
        SemanticSegment {
            baseline: "0.62.0",
            latest: "0.62.0",
            behavior: "gemini-cli.acp.v0.62.0-tool-updates",
        },
        SemanticSegment {
            baseline: "0.63.0",
            latest: "0.63.0",
            behavior: "gemini-cli.acp.v0.63.0-restricted-files",
        },
    ],
    exclusions: &["0.56.1", "0.59.1"],
    newer: InterfaceNewerVersionPosture::AllowUnverified,
    accept_executable_prefix: false,
    stable_only: false,
    max_bytes: 64,
};

/// Gemini CLI ACP over the host-approved `gemini --acp` entry point.
pub static GEMINI_CLI: AcpHarness = AcpHarness {
    route: "gemini-cli.acp",
    driver_id: "swallowtail.gemini.acp",
    family: "gemini-cli",
    label: "Gemini CLI",
    scope_prefix: "gemini-acp",
    arguments: &["--acp"],
    agent_info: AgentInfo::Required { name: "gemini-cli" },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: Some("gemini-api-key"),
    supports_plan_mode: true,
    access: AccessPolicy::api_key(
        "gemini-developer-api",
        "Developer API key",
        "gemini-prepared-ambient",
    ),
    version: VersionProbe {
        executable: GEMINI_CLI_WINDOW.executable,
        probe_args: &["--version"],
        axis: GEMINI_CLI_WINDOW.axis,
        latest_qualified: Some(GEMINI_CLI_WINDOW.latest_qualified()),
        claim: Some(|| GEMINI_CLI_WINDOW.claim()),
        bind: |value| GEMINI_CLI_WINDOW.bind(value),
        parse_stdout: |stdout| GEMINI_CLI_WINDOW.parse_stdout(stdout),
    },
    probe_codes: installed_probe_codes!("swallowtail.gemini"),
    http_mcp: Some(http_mcp!(
        "swallowtail.gemini.acp",
        "Gemini CLI",
        "swallowtail-gemini-acp",
        &[]
    )),
    diagnostics: diagnostics!(
        "swallowtail.gemini.acp",
        "gemini-cli.acp",
        "gemini-acp",
        "Gemini CLI",
        gemini_cli_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.gemini.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.gemini.acp",
            "Gemini CLI",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn gemini_cli_auth_error(message: &str) -> Option<RuntimeFailure> {
    let message = message.to_ascii_lowercase();
    if message.contains("authentication required")
        || message.contains("api key is missing or not configured")
    {
        Some(route_failure!(
            "swallowtail.gemini.acp",
            "Gemini CLI",
            "auth_required",
            " requires completed authentication before session work"
        ))
    } else {
        None
    }
}

const CLAUDE_AGENT_AXIS: &str = "claude-agent.acp-adapter";
const CLAUDE_AGENT_LATEST_QUALIFIED: &str = "0.100.0";

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn claude_agent_claim() -> InterfaceCompatibilityClaim {
    let axis = InterfaceVersionAxis::new(CLAUDE_AGENT_AXIS).expect("static Claude Agent axis");
    let id = InterfaceCompatibilityClaimId::new("claude-agent.acp.generic-window-1")
        .expect("static Claude Agent claim id");
    let behavior = InterfaceBehaviorRevision::new("claude-agent.acp.stdio-v1")
        .expect("static Claude Agent behavior");
    // Preserve the unguarded 0.53.0..=0.100.0 release claims (excluding 0.58.0).
    // Guarded 0.101.0..=0.113.0 points (Research 493 binding rulings: silent MCP drop refusal,
    // RemoteControlAtStartup veto, plugin-command.js execFile denial) and later points fail closed
    // under QualifiedOnly because the checked-process guard was retired with the specialised route.
    InterfaceCompatibilityClaim::new(
        id,
        axis,
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [
            InterfaceVersionSegment::new(
                InterfaceVersion::new("0.53.0").expect("static version"),
                InterfaceVersion::new("0.65.0").expect("static version"),
                behavior.clone(),
                InterfaceSupportStatus::Deprecated,
            ),
            InterfaceVersionSegment::new(
                InterfaceVersion::new("0.66.0").expect("static version"),
                InterfaceVersion::new(CLAUDE_AGENT_LATEST_QUALIFIED).expect("static version"),
                behavior,
                InterfaceSupportStatus::Maintained,
            ),
        ],
        [InterfaceVersion::new("0.58.0").expect("static exclusion")],
    )
    .expect("static Claude Agent generic ACP claim is valid")
}

fn bind_stable_semver(axis: &str, value: &str) -> Option<InterfaceVersionBinding> {
    if value.is_empty() || value.len() > 32 || value.trim() != value {
        return None;
    }
    let parsed = semver::Version::parse(value).ok()?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() {
        return None;
    }
    let axis = InterfaceVersionAxis::new(axis).ok()?;
    let version = InterfaceVersion::new(value).ok()?;
    Some(InterfaceVersionBinding::new(axis, version))
}

fn bind_claude_agent(value: &str) -> Option<InterfaceVersionBinding> {
    bind_stable_semver(CLAUDE_AGENT_AXIS, value)
}

/// Narrower generic ACP descriptor for Zed's `claude-agent-acp` adapter.
///
/// The specialised guarded Claude Agent ACP route (checked guarded launches,
/// custom callbacks and replay, structured runs, provider-data deletion, and
/// live HTTP MCP honouring) is retired. This descriptor preserves the unguarded
/// `0.53.0..=0.100.0` release claims (excluding `0.58.0`) on the narrowed
/// generic ACP surface and fails closed on `0.101.0..=0.113.0` (Research 493
/// guarded rulings) and newer releases until equivalent constraints are proven.
pub static CLAUDE_AGENT: AcpHarness = AcpHarness {
    route: "claude-agent.acp",
    driver_id: "swallowtail.claude-agent.acp",
    family: "claude-agent",
    label: "Claude Agent",
    scope_prefix: "claude-agent-acp",
    arguments: &[],
    agent_info: AgentInfo::Required {
        name: "@agentclientprotocol/claude-agent-acp",
    },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy::maintainer_subscription(
        "api.anthropic.com",
        "local-subscription",
        "claude-agent-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: "claude-agent-acp",
        probe_args: &["--version"],
        axis: CLAUDE_AGENT_AXIS,
        latest_qualified: Some(CLAUDE_AGENT_LATEST_QUALIFIED),
        claim: Some(claude_agent_claim),
        bind: bind_claude_agent,
        parse_stdout: parse_claude_agent_stdout,
    },
    probe_codes: installed_probe_codes!("swallowtail.claude-agent"),
    http_mcp: Some(http_mcp!(
        "swallowtail.claude-agent.acp",
        "Claude Agent",
        "swallowtail-claude-agent-acp",
        &[AcpMcpGate::InitializeAdvertisementUnproven]
    )),
    diagnostics: diagnostics!(
        "swallowtail.claude-agent.acp",
        "claude-agent.acp",
        "claude-agent-acp",
        "Claude Agent",
        claude_agent_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.claude-agent.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.claude-agent.acp",
            "Claude Agent",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn parse_claude_agent_stdout(output: &[u8]) -> Option<InterfaceVersionBinding> {
    let output = std::str::from_utf8(output).ok()?;
    let exact = output.strip_suffix('\n').unwrap_or(output);
    if exact.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    bind_claude_agent(exact)
}

fn claude_agent_auth_error(message: &str) -> Option<RuntimeFailure> {
    if message == "auth_required"
        || message.contains("Authentication required")
        || message.contains("not authenticated")
    {
        Some(route_failure!(
            "swallowtail.claude-agent.acp",
            "Claude Agent",
            "auth_required",
            " requires host-owned credentials before ACP work"
        ))
    } else {
        None
    }
}

const OPENCODE_AXIS: &str = "opencode.executable";

/// OpenCode 2 native ACP over the host-approved `opencode acp` entry point.
///
/// Fails closed with no qualified release under Contract 042 because shipped
/// OpenCode `2.4.5` retries internally without pre-launch suppression
/// (`lane:reframe-0-8`).
pub static OPENCODE: AcpHarness = AcpHarness {
    route: "opencode.acp",
    driver_id: "swallowtail.opencode.acp",
    family: "opencode",
    label: "OpenCode",
    scope_prefix: "opencode-acp",
    arguments: &["acp"],
    agent_info: AgentInfo::Required { name: "OpenCode" },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy::local(
        "opencode.acp.host-account",
        "host-account",
        "opencode-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: "opencode",
        probe_args: &["--version"],
        axis: OPENCODE_AXIS,
        latest_qualified: None,
        claim: None,
        bind: |value| bind_stable_semver(OPENCODE_AXIS, value),
        parse_stdout: parse_opencode_stdout,
    },
    probe_codes: installed_probe_codes!("swallowtail.opencode.acp"),
    http_mcp: Some(http_mcp!(
        "swallowtail.opencode.acp",
        "OpenCode",
        "swallowtail-opencode-acp",
        &[]
    )),
    diagnostics: diagnostics!(
        "swallowtail.opencode.acp",
        "opencode.acp",
        "opencode-acp",
        "OpenCode",
        opencode_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.opencode.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.opencode.acp",
            "OpenCode",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn parse_opencode_stdout(output: &[u8]) -> Option<InterfaceVersionBinding> {
    let output = std::str::from_utf8(output).ok()?;
    let exact = output.strip_suffix('\n').unwrap_or(output);
    let exact = exact
        .strip_prefix("opencode v")
        .or_else(|| exact.strip_prefix("opencode "))
        .unwrap_or(exact);
    bind_stable_semver(OPENCODE_AXIS, exact)
}

fn opencode_auth_error(message: &str) -> Option<RuntimeFailure> {
    if message == "auth_required"
        || message.contains("not authenticated")
        || message.contains("unauthorized")
    {
        Some(route_failure!(
            "swallowtail.opencode.acp",
            "OpenCode",
            "auth_required",
            " requires host-owned credentials before ACP work"
        ))
    } else {
        None
    }
}

const OH_MY_PI_RELEASES: SemanticReleases = SemanticReleases {
    executable: "omp",
    axis: "oh-my-pi.package",
    claim_id: "oh-my-pi.acp.package-window-1",
    behavior: "oh-my-pi.acp.stdio-v1",
    qualified: &["18.3.4"],
    newer: InterfaceNewerVersionPosture::QualifiedOnly,
};

/// Oh My Pi ACP over the host-approved `omp acp` entry point.
pub static OH_MY_PI: AcpHarness = AcpHarness {
    route: "oh-my-pi.acp",
    driver_id: "swallowtail.oh-my-pi.acp",
    family: "oh-my-pi",
    label: "Oh My Pi",
    scope_prefix: "oh-my-pi-acp",
    arguments: &["acp"],
    agent_info: AgentInfo::Required { name: "oh-my-pi" },
    post_initialize_auth: None,
    install_guidance: None,
    required_auth_method: None,
    supports_plan_mode: false,
    access: AccessPolicy::local(
        "oh-my-pi.local-account",
        "local-account",
        "oh-my-pi-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: OH_MY_PI_RELEASES.executable,
        probe_args: &["--version"],
        axis: OH_MY_PI_RELEASES.axis,
        latest_qualified: Some(OH_MY_PI_RELEASES.latest_qualified()),
        claim: Some(|| OH_MY_PI_RELEASES.claim()),
        bind: |value| bind_stable_semver(OH_MY_PI_RELEASES.axis, value),
        parse_stdout: parse_oh_my_pi_stdout,
    },
    probe_codes: installed_probe_codes!("swallowtail.oh-my-pi"),
    http_mcp: Some(http_mcp!(
        "swallowtail.oh-my-pi.acp",
        "Oh My Pi",
        "swallowtail-oh-my-pi-acp",
        &[]
    )),
    diagnostics: diagnostics!(
        "swallowtail.oh-my-pi.acp",
        "oh-my-pi.acp",
        "oh-my-pi-acp",
        "Oh My Pi",
        oh_my_pi_auth_error
    ),
    stop_reason_policy: StopReasonPolicy::Standard,
    auth_required_stop: None,
    code: |failure| route_code!("swallowtail.oh-my-pi.acp", failure),
    content_unsupported: || {
        route_failure!(
            "swallowtail.oh-my-pi.acp",
            "Oh My Pi",
            "content_unsupported",
            " returned unsupported ACP content"
        )
    },
};

fn parse_oh_my_pi_stdout(output: &[u8]) -> Option<InterfaceVersionBinding> {
    let output = std::str::from_utf8(output).ok()?;
    let exact = output.strip_suffix('\n').unwrap_or(output);
    let exact = exact.strip_prefix("omp/").unwrap_or(exact);
    bind_stable_semver(OH_MY_PI_RELEASES.axis, exact)
}

fn oh_my_pi_auth_error(message: &str) -> Option<RuntimeFailure> {
    if message == "auth_required"
        || message.contains("not authenticated")
        || message.contains("API key")
    {
        Some(route_failure!(
            "swallowtail.oh-my-pi.acp",
            "Oh My Pi",
            "auth_required",
            " requires host-owned credentials before ACP work"
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests;

mod cursor;
mod grok;
mod kimi;

pub use cursor::CURSOR;
pub use grok::GROK;
pub use kimi::KIMI;
