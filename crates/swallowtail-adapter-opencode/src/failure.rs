use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::RuntimeFailure;

pub(crate) fn failure(code: &'static str, message: impl Into<String>) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}

/// Appends safe cleanup evidence while preserving the primary failure's identity.
pub(crate) fn with_cleanup_failure(
    error: RuntimeFailure,
    action: &str,
    cleanup: Option<&SafeDiagnostic>,
) -> RuntimeFailure {
    let Some(cleanup) = cleanup else {
        return error;
    };
    let diagnostic = error.diagnostic();
    let updated = failure(
        diagnostic.code(),
        format!(
            "{}. Cleanup issue during {action} ({})",
            diagnostic.message(),
            cleanup.code(),
        ),
    )
    .with_failure_classification(diagnostic.failure_classification());
    match error.provider_session_ref() {
        Some(session) => updated.with_provider_session_ref(session.clone()),
        None => updated,
    }
}

pub(crate) fn unsupported(feature: &'static str) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(
        "swallowtail.opencode.unsupported",
        format!("OpenCode HTTP does not support {feature}"),
    ))
}
