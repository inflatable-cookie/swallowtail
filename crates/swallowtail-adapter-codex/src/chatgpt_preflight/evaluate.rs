//! Pure evaluation and pump-invalidation tracking for Codex `0.179.0`
//! credential-free ChatGPT account and model preflight.

use super::wire::{
    DEFAULT_OPENAI_PROVIDER, WireAccount, WireAccountUpdateReason, WireAccountUpdatedNotification,
    WireAuthMode, WireConfigReadResponse, WireGetAccountResponse, WireGetAuthStatusResponse,
    WireModelEntry, WireThreadEffectiveResponse,
};
use super::{
    CodexAccountFingerprint, CodexAccountPlan, CodexModelCatalogEvidence, CodexPreflightRefusal,
};
use serde_json::Value;
use swallowtail_core::{ModelId, ReasoningMode};

/// Non-PII account observation produced when `config/read`, `getAuthStatus`,
/// and `account/read` each individually satisfy the cached-ChatGPT checks.
///
/// Does not imply atomic continuity across `getAuthStatus` and `account/read`
/// (MP-06).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VerifiedAccountObservation {
    pub(crate) fingerprint: CodexAccountFingerprint,
    pub(crate) plan: CodexAccountPlan,
    pub(crate) effective_provider: String,
}

/// Evaluates `config/read` + `getAuthStatus` + `account/read` without
/// collecting credentials or retaining raw identifiers.
pub(crate) fn verify_account_preflight(
    pinned: Option<&CodexAccountFingerprint>,
    config: &WireConfigReadResponse,
    auth_status: &WireGetAuthStatusResponse,
    account_read: &WireGetAccountResponse,
) -> Result<VerifiedAccountObservation, CodexPreflightRefusal> {
    let effective_provider = config
        .model_provider
        .as_deref()
        .filter(|provider| !provider.trim().is_empty())
        .unwrap_or(DEFAULT_OPENAI_PROVIDER);

    if effective_provider != DEFAULT_OPENAI_PROVIDER || !account_read.requires_openai_auth {
        return Err(CodexPreflightRefusal::NonOpenAiProvider {
            effective_provider: effective_provider.to_owned(),
            requires_openai_auth: account_read.requires_openai_auth,
        });
    }

    if auth_status.requires_openai_auth == Some(false) {
        return Err(CodexPreflightRefusal::ConflictingAuthEvidence {
            detail: "getAuthStatus reported requiresOpenaiAuth=false while account/read reported true",
        });
    }

    let plan = match account_read.account {
        None => {
            if auth_status.auth_method.is_some() {
                return Err(CodexPreflightRefusal::ConflictingAuthEvidence {
                    detail: "getAuthStatus reported an active authMethod while account/read reported unauthenticated",
                });
            }
            return Err(CodexPreflightRefusal::Unauthenticated);
        }
        Some(WireAccount::ApiKey) => {
            return match auth_status.auth_method {
                Some(WireAuthMode::ApiKey) | None => Err(CodexPreflightRefusal::ApiKeyAuth),
                Some(_) => Err(CodexPreflightRefusal::ConflictingAuthEvidence {
                    detail: "account/read reported apiKey while getAuthStatus reported a different authMethod",
                }),
            };
        }
        Some(WireAccount::AmazonBedrock) => {
            return Err(CodexPreflightRefusal::NonOpenAiProvider {
                effective_provider: "amazonBedrock".to_owned(),
                requires_openai_auth: account_read.requires_openai_auth,
            });
        }
        Some(WireAccount::Gcp) => {
            return Err(CodexPreflightRefusal::NonOpenAiProvider {
                effective_provider: "gcp".to_owned(),
                requires_openai_auth: account_read.requires_openai_auth,
            });
        }
        Some(WireAccount::Chatgpt { plan }) => plan,
    };

    // Independent non-credential proof of managed cached ChatGPT auth:
    // pinned 0.179.0 model-provider/src/provider.rs projects Chatgpt,
    // ChatgptAuthTokens, AgentIdentity, and PersonalAccessToken into Account::Chatgpt.
    match auth_status.auth_method {
        Some(WireAuthMode::Chatgpt) => {}
        Some(
            mode @ (WireAuthMode::ChatgptAuthTokens
            | WireAuthMode::AgentIdentity
            | WireAuthMode::PersonalAccessToken
            | WireAuthMode::Headers),
        ) => {
            return Err(CodexPreflightRefusal::ExternalTokenAuth {
                observed_mode: mode.as_wire(),
            });
        }
        Some(mode @ (WireAuthMode::BedrockApiKey | WireAuthMode::BedrockAccessKeys)) => {
            return Err(CodexPreflightRefusal::NonOpenAiProvider {
                effective_provider: mode.as_wire().to_owned(),
                requires_openai_auth: account_read.requires_openai_auth,
            });
        }
        Some(WireAuthMode::ApiKey) => {
            return Err(CodexPreflightRefusal::ConflictingAuthEvidence {
                detail: "getAuthStatus reported apikey while account/read reported chatgpt",
            });
        }
        None => {
            return Err(CodexPreflightRefusal::ConflictingAuthEvidence {
                detail: "getAuthStatus omitted authMethod while account/read reported chatgpt",
            });
        }
    }

    let Some(user_id) = account_read
        .user_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    else {
        return Err(CodexPreflightRefusal::MissingAccountIdentity);
    };

    let workspace_account_id = account_read
        .workspace_routing
        .as_ref()
        .map(|routing| routing.chatgpt_account_id.as_str())
        .filter(|id| !id.trim().is_empty());

    if plan.requires_workspace_binding() && workspace_account_id.is_none() {
        return Err(CodexPreflightRefusal::AmbiguousWorkspaceIdentity { plan });
    }

    let fingerprint = CodexAccountFingerprint::derive(user_id, workspace_account_id);
    if let Some(expected) = pinned
        && expected != &fingerprint
    {
        return Err(CodexPreflightRefusal::AccountMismatch {
            expected_redacted: expected.redacted_token(),
            observed_redacted: fingerprint.redacted_token(),
        });
    }

    Ok(VerifiedAccountObservation {
        fingerprint,
        plan,
        effective_provider: effective_provider.to_owned(),
    })
}

/// Checks `model/list` entries for the requested model and optional reasoning effort.
pub(crate) fn verify_catalog_membership(
    requested_model: &ModelId,
    requested_effort: Option<&ReasoningMode>,
    entries: &[WireModelEntry],
) -> Result<CodexModelCatalogEvidence, CodexPreflightRefusal> {
    let Some(entry) = entries.iter().find(|entry| {
        entry.model == requested_model.as_str() || entry.id == requested_model.as_str()
    }) else {
        return Err(CodexPreflightRefusal::ModelNotListed {
            requested_model: requested_model.clone(),
        });
    };

    let supported_efforts = entry
        .supported_reasoning_efforts
        .iter()
        .map(|effort| {
            ReasoningMode::new(effort.clone()).map_err(|_| {
                CodexPreflightRefusal::MalformedResponse {
                    stage: "model/list",
                }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    if let Some(requested_effort) = requested_effort
        && !supported_efforts
            .iter()
            .any(|effort| effort == requested_effort)
    {
        return Err(CodexPreflightRefusal::EffortUnsupported {
            requested_model: requested_model.clone(),
            requested_effort: requested_effort.clone(),
        });
    }

    let matched_model = ModelId::new(entry.model.clone()).map_err(|_| {
        CodexPreflightRefusal::MalformedResponse {
            stage: "model/list",
        }
    })?;

    Ok(CodexModelCatalogEvidence::new(
        matched_model,
        entry.hidden,
        supported_efforts,
        entry.availability_nux_present,
    ))
}

/// Disposition of one `account/updated` notification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AccountUpdatedDisposition {
    /// Same-owner workspace routing completed; caller must still re-verify via
    /// fresh `config/read` + `getAuthStatus` + `account/read`.
    ReverifyViaAccountRead,
    /// Auth mode changed, logged out, or carried an unknown/missing reason.
    Invalidated(&'static str),
}

pub(crate) fn classify_account_updated(
    notification: &WireAccountUpdatedNotification,
) -> AccountUpdatedDisposition {
    match (notification.auth_mode, notification.reason) {
        (Some(WireAuthMode::Chatgpt), Some(WireAccountUpdateReason::WorkspaceRoutingReady)) => {
            AccountUpdatedDisposition::ReverifyViaAccountRead
        }
        (None, _) => AccountUpdatedDisposition::Invalidated(
            "account/updated reported logout (authMode=null)",
        ),
        (Some(WireAuthMode::ApiKey), _) => AccountUpdatedDisposition::Invalidated(
            "account/updated switched from ChatGPT to API key",
        ),
        (Some(WireAuthMode::Chatgpt), None) => AccountUpdatedDisposition::Invalidated(
            "account/updated changed ChatGPT auth without same-owner routing reason",
        ),
        (Some(WireAuthMode::Chatgpt), Some(WireAccountUpdateReason::Unknown)) => {
            AccountUpdatedDisposition::Invalidated("account/updated carried unknown update reason")
        }
        (Some(_), _) => AccountUpdatedDisposition::Invalidated(
            "account/updated switched to non-ChatGPT auth mode",
        ),
    }
}

/// Sticky invalidation cause recorded by the RPC pump.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AccountUpdateInvalidation {
    /// A decoded `account/updated` switched or invalidated auth certainty.
    Switched(&'static str),
    /// A malformed `account/updated` or inbound JSON-RPC frame revoked certainty.
    DecodeFailed,
}

/// Snapshot of pump-observed `account/updated` and decode-failure state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct AccountUpdateSnapshot {
    pub(crate) generation: u64,
    pub(crate) reverify_required: bool,
    pub(crate) invalidated: Option<AccountUpdateInvalidation>,
}

/// Connection-scoped tracker updated by the `RpcConnection` pump on every
/// `account/updated` notification and inbound decode failure.
#[derive(Default)]
pub(crate) struct AccountUpdateTracker {
    generation: u64,
    reverify_required: bool,
    invalidated: Option<AccountUpdateInvalidation>,
}

impl AccountUpdateTracker {
    pub(crate) fn record_account_updated(&mut self, params: &Value) {
        self.generation = self.generation.saturating_add(1);
        match WireAccountUpdatedNotification::from_value(params) {
            Ok(notification) => match classify_account_updated(&notification) {
                AccountUpdatedDisposition::ReverifyViaAccountRead => {
                    self.reverify_required = true;
                }
                AccountUpdatedDisposition::Invalidated(detail) => {
                    if self.invalidated.is_none() {
                        self.invalidated = Some(AccountUpdateInvalidation::Switched(detail));
                    }
                }
            },
            Err(_) => {
                self.invalidated = Some(AccountUpdateInvalidation::DecodeFailed);
            }
        }
    }

    pub(crate) fn record_decode_failure(&mut self) {
        self.generation = self.generation.saturating_add(1);
        self.invalidated = Some(AccountUpdateInvalidation::DecodeFailed);
    }

    pub(crate) const fn snapshot(&self) -> AccountUpdateSnapshot {
        AccountUpdateSnapshot {
            generation: self.generation,
            reverify_required: self.reverify_required,
            invalidated: self.invalidated,
        }
    }
}

/// Checks whether a session's pump-observed `account/updated` state allows
/// dispatching another turn.
pub(crate) fn check_account_guard(
    baseline: AccountUpdateSnapshot,
    current: AccountUpdateSnapshot,
) -> Result<(), CodexPreflightRefusal> {
    match current.invalidated {
        Some(AccountUpdateInvalidation::DecodeFailed) => {
            return Err(CodexPreflightRefusal::AccountUpdateDecodeFailed);
        }
        Some(AccountUpdateInvalidation::Switched(detail)) => {
            return Err(CodexPreflightRefusal::AccountChanged { detail });
        }
        None => {}
    }
    if current.reverify_required || current.generation != baseline.generation {
        return Err(CodexPreflightRefusal::AccountChanged {
            detail: "account/updated perturbed session identity before turn/start",
        });
    }
    Ok(())
}

/// Verifies that `thread/start` or `thread/resume` bound the requested provider,
/// model, and optional reasoning effort.
#[allow(
    dead_code,
    reason = "used by internal trusted session/resume verification and tests until MP-06 is closed upstream"
)]
pub(crate) fn verify_effective_thread_binding(
    requested_model: &str,
    requested_effort: Option<&str>,
    thread: &WireThreadEffectiveResponse,
) -> Result<(), CodexPreflightRefusal> {
    if thread.model_provider != DEFAULT_OPENAI_PROVIDER {
        return Err(CodexPreflightRefusal::ResumeDrift {
            reason: "effective modelProvider is not openai",
        });
    }
    if thread.model != requested_model {
        return Err(CodexPreflightRefusal::ResumeDrift {
            reason: "effective model differed from requested selection",
        });
    }
    if let Some(expected_effort) = requested_effort
        && thread.reasoning_effort.as_deref() != Some(expected_effort)
    {
        return Err(CodexPreflightRefusal::ResumeDrift {
            reason: "effective reasoningEffort differed from requested selection",
        });
    }
    Ok(())
}

/// Client-side resume drift check required because Codex `0.179.0`
/// `thread_resume_account.rs` exempts non-`codex-tui`/`codex_exec` clients.
#[allow(
    dead_code,
    reason = "used by internal trusted resume verification and tests until MP-06 is closed upstream"
)]
pub(crate) fn verify_resume_drift(
    expected_thread_id: &str,
    pinned_fingerprint: &CodexAccountFingerprint,
    resumed_fingerprint: &CodexAccountFingerprint,
    pinned_model: &str,
    pinned_effort: Option<&str>,
    resumed_thread: &WireThreadEffectiveResponse,
) -> Result<(), CodexPreflightRefusal> {
    if resumed_thread.thread_id != expected_thread_id {
        return Err(CodexPreflightRefusal::ResumeDrift {
            reason: "resumed thread id did not match requested pinned thread id",
        });
    }
    if pinned_fingerprint != resumed_fingerprint {
        return Err(CodexPreflightRefusal::ResumeDrift {
            reason: "resumed under a different ChatGPT account or workspace fingerprint",
        });
    }
    verify_effective_thread_binding(pinned_model, pinned_effort, resumed_thread)
}
