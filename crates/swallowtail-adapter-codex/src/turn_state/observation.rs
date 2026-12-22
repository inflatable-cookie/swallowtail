//! Strict `0.179.0` Codex turn observation parsing, correlation, and typed
//! failure classification.
//!
//! All diagnostics produced by this module use fixed safe messages and typed
//! [`FailureClassification`] values. Raw provider prose, account emails,
//! user IDs, workspace names, and auth tokens are never included.

use super::{malformed_notification, required_text};
use crate::chatgpt_preflight::evaluate::{AccountUpdatedDisposition, classify_account_updated};
use crate::chatgpt_preflight::wire::WireAccountUpdatedNotification;
use crate::rpc::failure;
use serde_json::Value;
use swallowtail_core::{
    FailureClassification, FailureKind, FailureOrigin, FailureRecovery, PreflightPlan,
    SafeDiagnostic,
};
use swallowtail_runtime::RuntimeFailure;

/// Exact qualified Codex app-server version pinned for strict turn observation.
///
/// Maintained independently from the general app-server qualification ceiling
/// so a future route qualification cannot silently widen strict observation.
pub(crate) const CODEX_STRICT_TURN_OBSERVATION_VERSION: &str = "0.179.0";

/// Controls whether a Codex app-server turn uses standard or opt-in strict
/// `0.179.0` observation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum TurnObservationMode {
    /// Existing default behavior across all qualified Codex versions.
    #[default]
    Standard,
    /// Opt-in strict `0.179.0` turn observation bound to the planned model.
    Strict {
        /// Exact model identifier bound by preflight and verified on thread open/resume.
        expected_model: String,
    },
}

impl TurnObservationMode {
    pub(crate) fn expected_model(&self) -> Option<&str> {
        match self {
            Self::Standard => None,
            Self::Strict { expected_model } => Some(expected_model.as_str()),
        }
    }

    pub(crate) const fn is_strict(&self) -> bool {
        matches!(self, Self::Strict { .. })
    }
}

/// Latched strict-mode failure evidence accumulated during an active turn.
///
/// Precedence when resolving terminal status:
/// 1. `rerouted` (never present substituted output as requested)
/// 2. `account_invalidated` (never release output after active account invalidation)
/// 3. `terminal_error` (typed non-retryable error from `error` or `turn/completed`)
#[derive(Default)]
pub(crate) struct StrictTurnEvidence {
    rerouted: Option<SafeDiagnostic>,
    account_invalidated: Option<SafeDiagnostic>,
    terminal_error: Option<(SafeDiagnostic, bool)>,
}

impl StrictTurnEvidence {
    pub(crate) const fn suppresses_output(&self) -> bool {
        self.rerouted.is_some()
            || self.account_invalidated.is_some()
            || self.terminal_error.is_some()
    }

    pub(crate) fn record_reroute(&mut self, diagnostic: SafeDiagnostic) {
        if self.rerouted.is_none() {
            self.rerouted = Some(diagnostic);
        }
    }

    pub(crate) fn record_account_invalidation(&mut self, diagnostic: SafeDiagnostic) {
        if self.account_invalidated.is_none() {
            self.account_invalidated = Some(diagnostic);
        }
    }

    pub(crate) fn record_terminal_error(&mut self, diagnostic: SafeDiagnostic, typed: bool) {
        match &self.terminal_error {
            None => self.terminal_error = Some((diagnostic, typed)),
            Some((_, false)) if typed => self.terminal_error = Some((diagnostic, true)),
            Some(_) => {}
        }
    }

    pub(crate) fn highest_priority_failure(&self) -> Option<SafeDiagnostic> {
        if let Some(diagnostic) = &self.rerouted {
            return Some(diagnostic.clone());
        }
        if let Some(diagnostic) = &self.account_invalidated {
            return Some(diagnostic.clone());
        }
        self.terminal_error
            .as_ref()
            .map(|(diagnostic, _)| diagnostic.clone())
    }
}

/// Validates that the plan targets exact qualified Codex app-server `0.179.0`.
pub(crate) fn validate_exact_turn_observation_version(
    plan: &PreflightPlan,
) -> Result<(), RuntimeFailure> {
    let binding = crate::cli_version::bound_codex_cli_version(plan).ok_or_else(|| {
        failure(
            "swallowtail.codex.app_server.version_missing",
            "Codex plan is missing its exact executable version",
        )
    })?;
    if binding.version().as_str() != CODEX_STRICT_TURN_OBSERVATION_VERSION {
        return Err(failure(
            "swallowtail.codex.app_server.turn_observation_version_unsupported",
            "Codex strict turn observation requires exact qualified app-server version 0.179.0",
        ));
    }
    Ok(())
}

/// Verifies that `thread/start` or `thread/resume` bound the planned model
/// without silent substitution.
///
/// Only `model` is checked here because `thread/start` and `thread/resume`
/// send `model` while per-turn `effort` is sent later on `turn/start`.
pub(crate) fn verify_effective_thread_model(
    response: &Value,
    expected_model: &str,
) -> Result<(), RuntimeFailure> {
    let observed_model = response.get("model").and_then(Value::as_str);
    if observed_model != Some(expected_model) {
        return Err(RuntimeFailure::new(effective_model_drift_diagnostic(
            "Codex app-server thread response drifted from the requested model",
        )));
    }
    Ok(())
}

/// Validates the schema-required `Turn` fields on a `0.179.0` `turn/completed`
/// notification (`id`, `items` array, and a supported terminal `status`).
pub(crate) fn validate_strict_turn_completed_fields(
    turn: &Value,
) -> Result<(&str, &str), RuntimeFailure> {
    if !turn.is_object() {
        return Err(malformed_notification());
    }
    let turn_id = required_text(turn, "id")?;
    if turn_id.is_empty() {
        return Err(malformed_notification());
    }
    if !turn.get("items").is_some_and(Value::is_array) {
        return Err(malformed_notification());
    }
    let status = required_text(turn, "status")?;
    if !matches!(status, "completed" | "interrupted" | "failed") {
        return Err(malformed_notification());
    }
    Ok((turn_id, status))
}

/// Decoded `model/rerouted` notification fields (`v2/ModelReroutedNotification`).
pub(crate) struct WireModelRerouted<'a> {
    pub(crate) thread_id: &'a str,
    pub(crate) turn_id: &'a str,
    pub(crate) from_model: &'a str,
    pub(crate) to_model: &'a str,
}

impl<'a> WireModelRerouted<'a> {
    pub(crate) fn parse(params: &'a Value) -> Result<Self, RuntimeFailure> {
        let thread_id = required_text(params, "threadId")?;
        let turn_id = required_text(params, "turnId")?;
        let from_model = required_text(params, "fromModel")?;
        let to_model = required_text(params, "toModel")?;
        let reason = required_text(params, "reason")?;
        if thread_id.is_empty()
            || turn_id.is_empty()
            || from_model.is_empty()
            || to_model.is_empty()
            || reason.is_empty()
        {
            return Err(malformed_notification());
        }
        Ok(Self {
            thread_id,
            turn_id,
            from_model,
            to_model,
        })
    }

    pub(crate) fn indicates_substitution(&self, expected_model: &str) -> bool {
        self.from_model != self.to_model || self.to_model != expected_model
    }
}

/// Decoded `TurnError` payload (`v2/thread_data.rs`).
pub(crate) struct ParsedTurnError {
    pub(crate) diagnostic: SafeDiagnostic,
    pub(crate) typed: bool,
}

/// Parses and classifies a Codex `TurnError` object using only typed
/// `codexErrorInfo` evidence (never echoing raw provider message or details).
pub(crate) fn parse_and_classify_turn_error(
    error: &Value,
    default_code: &'static str,
    default_message: &'static str,
) -> Result<ParsedTurnError, RuntimeFailure> {
    if !error.is_object() {
        return Err(malformed_notification());
    }
    let _message = required_text(error, "message")?;
    if let Some(details) = error.get("additionalDetails")
        && !details.is_null()
        && !details.is_string()
    {
        return Err(malformed_notification());
    }
    match error.get("codexErrorInfo") {
        Some(Value::String(code)) => Ok(classify_codex_error_info_str(
            code,
            default_code,
            default_message,
        )),
        None | Some(Value::Null | Value::Object(_)) => Ok(ParsedTurnError {
            diagnostic: SafeDiagnostic::new(default_code, default_message)
                .with_failure_classification(FailureClassification::new(
                    FailureOrigin::Provider,
                    FailureKind::Unknown,
                    FailureRecovery::Unknown,
                )),
            typed: false,
        }),
        Some(_) => Err(malformed_notification()),
    }
}

fn classify_codex_error_info_str(
    code: &str,
    default_code: &'static str,
    default_message: &'static str,
) -> ParsedTurnError {
    match code {
        "usageLimitExceeded"
        | "sessionBudgetExceeded"
        | "apiKeySpendLimitExceeded"
        | "projectSpendLimitExceeded"
        | "organizationSpendLimitExceeded"
        | "gatewaySpendLimitExceeded" => ParsedTurnError {
            diagnostic: SafeDiagnostic::new(
                "swallowtail.codex.app_server.quota_exceeded",
                "Codex app-server reported a quota or spend limit failure",
            )
            .with_failure_classification(FailureClassification::new(
                FailureOrigin::Provider,
                FailureKind::QuotaExhausted,
                FailureRecovery::ConfigurationChangeRequired,
            )),
            typed: true,
        },
        "rateLimitExceeded" => ParsedTurnError {
            diagnostic: SafeDiagnostic::new(
                "swallowtail.codex.app_server.rate_limit_exceeded",
                "Codex app-server reported a rate limit failure",
            )
            .with_failure_classification(FailureClassification::new(
                FailureOrigin::Provider,
                FailureKind::RateLimited,
                FailureRecovery::RetryMaySucceed,
            )),
            typed: true,
        },
        "modelNotFound" => ParsedTurnError {
            diagnostic: SafeDiagnostic::new(
                "swallowtail.codex.app_server.entitlement_denied",
                "Codex app-server reported that the requested model is unavailable",
            )
            .with_failure_classification(FailureClassification::new(
                FailureOrigin::Provider,
                FailureKind::ModelUnavailable,
                FailureRecovery::ConfigurationChangeRequired,
            )),
            typed: true,
        },
        "unauthorized" => ParsedTurnError {
            diagnostic: SafeDiagnostic::new(
                "swallowtail.codex.app_server.entitlement_denied",
                "Codex app-server reported an authorization or entitlement denial",
            )
            .with_failure_classification(FailureClassification::new(
                FailureOrigin::Provider,
                FailureKind::AuthorizationDenied,
                FailureRecovery::ReauthenticationRequired,
            )),
            typed: true,
        },
        "policyCapacityUnavailable" | "cyberPolicy" | "inferenceHookDenied" => ParsedTurnError {
            diagnostic: SafeDiagnostic::new(
                "swallowtail.codex.app_server.entitlement_denied",
                "Codex app-server reported a policy or entitlement denial",
            )
            .with_failure_classification(FailureClassification::new(
                FailureOrigin::Provider,
                FailureKind::EntitlementUnavailable,
                FailureRecovery::ConfigurationChangeRequired,
            )),
            typed: true,
        },
        _ => ParsedTurnError {
            diagnostic: SafeDiagnostic::new(default_code, default_message)
                .with_failure_classification(FailureClassification::new(
                    FailureOrigin::Provider,
                    FailureKind::Unknown,
                    FailureRecovery::Unknown,
                )),
            typed: false,
        },
    }
}

/// Disposition of an `account/updated` notification observed during an active
/// strict turn.
pub(crate) enum ActiveAccountUpdate {
    /// Same-owner `workspaceRoutingReady`; active turn may continue while
    /// subsequent turns remain gated for re-verification.
    ReverifyBeforeNextTurn,
    /// Account certainty was invalidated while active; active turn must fail
    /// without exposing account identifiers.
    Invalidated(SafeDiagnostic),
}

pub(crate) fn classify_active_account_update(
    params: &Value,
) -> Result<ActiveAccountUpdate, RuntimeFailure> {
    let notification = WireAccountUpdatedNotification::from_value(params).map_err(|_| {
        RuntimeFailure::new(
            SafeDiagnostic::new(
                "swallowtail.codex.app_server.account_invalidation_decode_failed",
                "Codex app-server emitted a malformed account/updated notification",
            )
            .with_failure_classification(FailureClassification::new(
                FailureOrigin::Protocol,
                FailureKind::MalformedData,
                FailureRecovery::ReauthenticationRequired,
            )),
        )
    })?;
    match classify_account_updated(&notification) {
        AccountUpdatedDisposition::ReverifyViaAccountRead => {
            Ok(ActiveAccountUpdate::ReverifyBeforeNextTurn)
        }
        AccountUpdatedDisposition::Invalidated(_) => Ok(ActiveAccountUpdate::Invalidated(
            account_invalidated_diagnostic(),
        )),
    }
}

pub(crate) fn model_rerouted_diagnostic() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.codex.app_server.model_rerouted",
        "Codex app-server rerouted the active turn away from the requested model",
    )
    .with_failure_classification(FailureClassification::new(
        FailureOrigin::Provider,
        FailureKind::ModelUnavailable,
        FailureRecovery::SameRequestNotRetryable,
    ))
}

pub(crate) fn effective_model_drift_diagnostic(message: &'static str) -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.codex.app_server.effective_model_drift",
        message,
    )
    .with_failure_classification(FailureClassification::new(
        FailureOrigin::Provider,
        FailureKind::ModelUnavailable,
        FailureRecovery::ConfigurationChangeRequired,
    ))
}

pub(crate) fn turn_interrupted_diagnostic() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.codex.app_server.turn_interrupted",
        "Codex app-server interrupted the active turn",
    )
    .with_failure_classification(FailureClassification::new(
        FailureOrigin::Provider,
        FailureKind::TransportInterrupted,
        FailureRecovery::Unknown,
    ))
}

pub(crate) fn missing_terminal_evidence_diagnostic() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.codex.app_server.missing_terminal_evidence",
        "Codex app-server connection ended without matching turn/completed",
    )
    .with_failure_classification(FailureClassification::new(
        FailureOrigin::Transport,
        FailureKind::TransportInterrupted,
        FailureRecovery::Unknown,
    ))
}

pub(crate) fn account_invalidated_diagnostic() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.codex.app_server.account_invalidated",
        "Codex app-server invalidated account state during the active turn",
    )
    .with_failure_classification(FailureClassification::new(
        FailureOrigin::Provider,
        FailureKind::AuthenticationRejected,
        FailureRecovery::ReauthenticationRequired,
    ))
}

pub(crate) fn duplicate_terminal_notification() -> RuntimeFailure {
    RuntimeFailure::new(
        SafeDiagnostic::new(
            "swallowtail.codex.app_server.duplicate_terminal_notification",
            "Codex app-server emitted a duplicate turn/completed notification",
        )
        .with_failure_classification(FailureClassification::new(
            FailureOrigin::Protocol,
            FailureKind::ProtocolIncompatible,
            FailureRecovery::Unknown,
        )),
    )
}

pub(crate) fn unexpected_terminal_notification() -> RuntimeFailure {
    RuntimeFailure::new(
        SafeDiagnostic::new(
            "swallowtail.codex.app_server.unexpected_terminal_notification",
            "Codex app-server emitted turn/completed with no active turn",
        )
        .with_failure_classification(FailureClassification::new(
            FailureOrigin::Protocol,
            FailureKind::ProtocolIncompatible,
            FailureRecovery::Unknown,
        )),
    )
}

pub(crate) fn unexpected_turn_notification() -> RuntimeFailure {
    RuntimeFailure::new(
        SafeDiagnostic::new(
            "swallowtail.codex.app_server.unexpected_turn_notification",
            "Codex app-server emitted a turn-scoped notification with no active turn",
        )
        .with_failure_classification(FailureClassification::new(
            FailureOrigin::Protocol,
            FailureKind::ProtocolIncompatible,
            FailureRecovery::Unknown,
        )),
    )
}

pub(crate) fn post_terminal_notification() -> RuntimeFailure {
    RuntimeFailure::new(
        SafeDiagnostic::new(
            "swallowtail.codex.app_server.post_terminal_notification",
            "Codex app-server emitted a turn notification after operation termination",
        )
        .with_failure_classification(FailureClassification::new(
            FailureOrigin::Protocol,
            FailureKind::ProtocolIncompatible,
            FailureRecovery::Unknown,
        )),
    )
}
