use crate::failure::failure;
use swallowtail_runtime::RuntimeFailure;
use swallowtail_transport_http::TransportError;

pub(crate) fn transport_failure(error: TransportError) -> RuntimeFailure {
    match error {
        TransportError::BlockingServiceMissing => failure(
            "swallowtail.opencode.blocking_service_missing",
            "OpenCode HTTP requires a blocking-work service",
        ),
        TransportError::BlockingResultMissing => failure(
            "swallowtail.opencode.blocking_result_missing",
            "OpenCode blocking HTTP work did not return a result",
        ),
        TransportError::EndpointInvalid => failure(
            "swallowtail.opencode.endpoint_invalid",
            "Host-approved OpenCode endpoint is not an eligible HTTP endpoint",
        ),
        TransportError::CredentialInvalid => failure(
            "swallowtail.opencode.credential_invalid",
            "OpenCode request carried an invalid credential",
        ),
        TransportError::ResponseLimit => failure(
            "swallowtail.opencode.response_limit",
            "OpenCode HTTP response exceeded the bounded input limit",
        ),
        TransportError::Cancelled => failure(
            "swallowtail.opencode.request_cancelled",
            "OpenCode HTTP request was cancelled",
        ),
        TransportError::Transport => failure(
            "swallowtail.opencode.transport_failed",
            "OpenCode HTTP transport failed",
        ),
    }
}
