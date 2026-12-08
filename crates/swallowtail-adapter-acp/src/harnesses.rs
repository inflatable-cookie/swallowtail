use crate::{
    AcpHarness,
    access::AccessPolicy,
    descriptor::{AgentInfo, HttpMcp},
    mcp::AcpMcpGate,
    selection::VersionProbe,
};
use swallowtail_acp_client::{
    AcpActivityConfig, AcpDiagnostics, AcpMcpDiagnostics, MessageClassification, PlanProjection,
    default_permission_namespace,
};
use swallowtail_core::{InterfaceNewerVersionPosture, SafeDiagnostic};
use swallowtail_runtime::{RuntimeFailure, installed_probe_codes};

mod semantic_releases;

use semantic_releases::SemanticReleases;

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
        AcpDiagnostics {
            route_name: $route,
            activity: AcpActivityConfig {
                id_prefix: $scope,
                namespace_prefix: $route,
                plan_projection: PlanProjection::Ignore,
                message_classification: MessageClassification::Standard,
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
    access: AccessPolicy::local(
        "goose.local-config",
        "local-config",
        "goose-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: GOOSE_RELEASES.executable,
        probe_args: &["--version"],
        axis: GOOSE_RELEASES.axis,
        latest_qualified: GOOSE_RELEASES.latest_qualified(),
        claim: || GOOSE_RELEASES.claim(),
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
    access: AccessPolicy::local(
        "kiro.local-account",
        "local-account",
        "kiro-prepared-ambient-acp",
    ),
    version: VersionProbe {
        executable: KIRO_RELEASES.executable,
        probe_args: &["--version"],
        axis: KIRO_RELEASES.axis,
        latest_qualified: KIRO_RELEASES.latest_qualified(),
        claim: || KIRO_RELEASES.claim(),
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

#[cfg(test)]
mod tests;

mod cursor;
mod grok;
mod kimi;

pub use cursor::CURSOR;
pub use grok::GROK;
pub use kimi::KIMI;
