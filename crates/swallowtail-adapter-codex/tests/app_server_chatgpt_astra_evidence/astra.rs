//! TEST-ONLY SIMULATION: `gpt-6.3-astra` catalog membership vs actual effective
//! model/effort verification, `model/rerouted` fail-closed handling, and
//! quota/entitlement failure classification.
//!
//! Clearly labeled simulation: lives exclusively in the isolated
//! `app_server_suite` evidence module and never retries with a fallback model.

use super::protocol::{
    DEFAULT_OPENAI_PROVIDER, WireCodexErrorInfo, WireModelListResponse,
    WireModelReroutedNotification, WireThreadEffectiveResponse, WireTurnError,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct AstraSelectionRequest {
    pub(super) model: String,
    pub(super) reasoning_effort: Option<String>,
}

impl AstraSelectionRequest {
    pub(super) fn new(model: impl Into<String>, reasoning_effort: Option<&str>) -> Self {
        Self {
            model: model.into(),
            reasoning_effort: reasoning_effort.map(str::to_owned),
        }
    }
}

/// Observation derived from `model/list`.
///
/// Proves ONLY catalog visibility and declared reasoning effort options;
/// does NOT prove account entitlement, quota, or actual effective execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CatalogMembershipEvidence {
    pub(super) model: String,
    pub(super) hidden: bool,
    pub(super) supported_efforts: Vec<String>,
    pub(super) availability_nux_present: bool,
    pub(super) proves_entitlement_or_execution: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum AstraPreflightError {
    NotListedInCatalog {
        requested_model: String,
    },
    RequestedEffortUnsupportedByCatalog {
        requested_model: String,
        requested_effort: String,
    },
    EffectiveProviderMismatch {
        expected_provider: &'static str,
        observed_provider: String,
    },
    EffectiveModelSubstituted {
        requested_model: String,
        effective_model: String,
    },
    EffectiveEffortMismatch {
        requested_effort: String,
        effective_effort: Option<String>,
    },
}

/// Checks `model/list` membership without conflating list presence with
/// entitlement or actual execution.
pub(super) fn verify_catalog_membership(
    request: &AstraSelectionRequest,
    catalog: &WireModelListResponse,
) -> Result<CatalogMembershipEvidence, AstraPreflightError> {
    let Some(entry) = catalog
        .data
        .iter()
        .find(|entry| entry.model == request.model || entry.id == request.model)
    else {
        return Err(AstraPreflightError::NotListedInCatalog {
            requested_model: request.model.clone(),
        });
    };

    if let Some(requested_effort) = &request.reasoning_effort
        && !entry
            .supported_reasoning_efforts
            .iter()
            .any(|effort| effort == requested_effort)
    {
        return Err(AstraPreflightError::RequestedEffortUnsupportedByCatalog {
            requested_model: request.model.clone(),
            requested_effort: requested_effort.clone(),
        });
    }

    Ok(CatalogMembershipEvidence {
        model: entry.model.clone(),
        hidden: entry.hidden,
        supported_efforts: entry.supported_reasoning_efforts.clone(),
        availability_nux_present: entry.availability_nux_message.is_some(),
        // Catalog membership alone never proves entitlement, quota, or execution.
        proves_entitlement_or_execution: false,
    })
}

/// Verifies that `thread/start` or `thread/resume` actually bound the
/// requested model, provider, and reasoning effort BEFORE any `turn/start`.
pub(super) fn verify_effective_thread_binding(
    request: &AstraSelectionRequest,
    thread_response: &WireThreadEffectiveResponse,
) -> Result<(), AstraPreflightError> {
    if thread_response.model_provider != DEFAULT_OPENAI_PROVIDER {
        return Err(AstraPreflightError::EffectiveProviderMismatch {
            expected_provider: DEFAULT_OPENAI_PROVIDER,
            observed_provider: thread_response.model_provider.clone(),
        });
    }
    if thread_response.model != request.model {
        return Err(AstraPreflightError::EffectiveModelSubstituted {
            requested_model: request.model.clone(),
            effective_model: thread_response.model.clone(),
        });
    }
    if let Some(requested_effort) = &request.reasoning_effort
        && thread_response.reasoning_effort.as_deref() != Some(requested_effort.as_str())
    {
        return Err(AstraPreflightError::EffectiveEffortMismatch {
            requested_effort: requested_effort.clone(),
            effective_effort: thread_response.reasoning_effort.clone(),
        });
    }
    Ok(())
}

/// Terminal failure taxonomy for an active turn under the simulated trusted
/// Astra opt-in. None of these outcomes permit silent success or fallback retry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum AstraTurnFailure {
    ModelRerouted {
        from_model: String,
        to_model: String,
        reason: String,
    },
    QuotaOrSpendExceeded {
        code: WireCodexErrorInfo,
    },
    EntitlementOrAccessDenied {
        code: WireCodexErrorInfo,
    },
    TurnInterrupted,
    TurnMissingCompletion,
    OtherProviderFailure {
        code: Option<WireCodexErrorInfo>,
    },
}

impl AstraTurnFailure {
    pub(super) const fn permits_fallback_retry(&self) -> bool {
        false
    }
}

pub(super) fn classify_reroute(
    reroute: &WireModelReroutedNotification,
) -> Option<AstraTurnFailure> {
    if reroute.from_model != reroute.to_model {
        Some(AstraTurnFailure::ModelRerouted {
            from_model: reroute.from_model.clone(),
            to_model: reroute.to_model.clone(),
            reason: reroute.reason.clone(),
        })
    } else {
        None
    }
}

pub(super) fn classify_turn_error(error: &WireTurnError) -> AstraTurnFailure {
    match &error.codex_error_info {
        Some(
            code @ (WireCodexErrorInfo::UsageLimitExceeded
            | WireCodexErrorInfo::RateLimitExceeded
            | WireCodexErrorInfo::SessionBudgetExceeded
            | WireCodexErrorInfo::ApiKeySpendLimitExceeded
            | WireCodexErrorInfo::ProjectSpendLimitExceeded
            | WireCodexErrorInfo::OrganizationSpendLimitExceeded
            | WireCodexErrorInfo::GatewaySpendLimitExceeded),
        ) => AstraTurnFailure::QuotaOrSpendExceeded { code: code.clone() },
        Some(
            code @ (WireCodexErrorInfo::ModelNotFound
            | WireCodexErrorInfo::Unauthorized
            | WireCodexErrorInfo::PolicyCapacityUnavailable
            | WireCodexErrorInfo::CyberPolicy
            | WireCodexErrorInfo::InferenceHookDenied),
        ) => AstraTurnFailure::EntitlementOrAccessDenied { code: code.clone() },
        other => AstraTurnFailure::OtherProviderFailure {
            code: other.clone(),
        },
    }
}
