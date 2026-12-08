use super::wire::ClaudeAgentSdkFailureCode;
use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::RuntimeFailure;

pub(crate) fn failure(code: &'static str, message: impl Into<String>) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}

pub(crate) fn protocol_failure() -> RuntimeFailure {
    failure(
        "swallowtail.claude-agent.sdk.protocol_failed",
        "Claude Agent SDK sidecar stream did not match the qualified protocol",
    )
}

pub(crate) fn command_rejected(
    route_code: &'static str,
    message: &'static str,
    sidecar_code: ClaudeAgentSdkFailureCode,
) -> RuntimeFailure {
    failure(route_code, format!("{message}: {}", sidecar_code.as_str()))
}

pub(crate) fn session_rejected_terminal(
    original_code: ClaudeAgentSdkFailureCode,
) -> RuntimeFailure {
    failure(
        "swallowtail.claude-agent.sdk.session_rejected_terminal",
        format!(
            "Claude Agent SDK session is terminal after first-turn rejection: {}",
            original_code.as_str()
        ),
    )
}

pub(crate) fn terminal_failure(code: ClaudeAgentSdkFailureCode) -> RuntimeFailure {
    failure(
        "swallowtail.claude-agent.sdk.sidecar_terminated",
        format!(
            "Claude Agent SDK sidecar reported terminal failure: sidecar_terminated: {}",
            code.as_str()
        ),
    )
}

pub(crate) fn unsupported(feature: &str) -> RuntimeFailure {
    failure(
        "swallowtail.claude-agent.sdk.unsupported_input",
        format!("Claude Agent SDK sidecar does not support {feature}"),
    )
}
