//! TEST-ONLY SIMULATION: proposed trusted prepared opt-in ChatGPT account
//! identity verification, `account/updated` handling, and resume drift checks.
//!
//! Clearly labeled simulation: this logic lives exclusively in the isolated
//! `app_server_suite` evidence module and makes no public API or default
//! changes.

use super::protocol::{
    DEFAULT_OPENAI_PROVIDER, WireAccount, WireAccountUpdateReason, WireAccountUpdatedNotification,
    WireAuthMode, WireConfigReadResponse, WireGetAccountResponse, WireGetAuthStatusResponse,
    WirePlanType, WireThreadEffectiveResponse,
};
use sha2::{Digest, Sha256};

const IDENTITY_DOMAIN_SEPARATOR: &[u8] = b"swallowtail.codex.chatgpt.identity.v1\0";

/// Opaque, non-PII, non-credential fingerprint derived solely from stable
/// server-issued identifiers (`userId` and optional `workspaceRouting.chatgptAccountId`).
///
/// Explicitly excludes `account.email` (mutable PII), `account.workspaceName`
/// (mutable display label), and any credential or token material.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct StableAccountFingerprint {
    digest_hex: String,
    has_workspace_binding: bool,
}

impl StableAccountFingerprint {
    pub(super) fn derive(user_id: &str, workspace_account_id: Option<&str>) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(IDENTITY_DOMAIN_SEPARATOR);
        hasher.update(b"user:");
        hasher.update(user_id.as_bytes());
        hasher.update(b"\0workspace:");
        if let Some(workspace_id) = workspace_account_id {
            hasher.update(workspace_id.as_bytes());
        }
        let digest_hex = hex::encode(hasher.finalize());
        Self {
            digest_hex,
            has_workspace_binding: workspace_account_id.is_some(),
        }
    }

    pub(super) fn as_redacted_token(&self) -> String {
        format!("sha256:{}", &self.digest_hex[..16])
    }

    pub(super) const fn has_workspace_binding(&self) -> bool {
        self.has_workspace_binding
    }
}

/// Verified non-PII account evidence retained by the simulated trusted opt-in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct VerifiedChatgptIdentity {
    pub(super) fingerprint: StableAccountFingerprint,
    pub(super) plan_type: WirePlanType,
    pub(super) effective_provider: String,
}

/// Policy for the simulated trusted ChatGPT account opt-in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TrustedChatgptPolicy {
    pub(super) pinned_fingerprint: Option<StableAccountFingerprint>,
    pub(super) require_workspace_id_for_workspace_plans: bool,
}

impl TrustedChatgptPolicy {
    pub(super) fn cached_chatgpt_only() -> Self {
        Self {
            pinned_fingerprint: None,
            require_workspace_id_for_workspace_plans: true,
        }
    }

    pub(super) fn pinned(fingerprint: StableAccountFingerprint) -> Self {
        Self {
            pinned_fingerprint: Some(fingerprint),
            require_workspace_id_for_workspace_plans: true,
        }
    }
}

/// Fail-closed preflight and session-continuity errors for account identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum AccountGateError {
    Unauthenticated,
    NonChatgptAuthMode {
        observed_kind: &'static str,
    },
    /// `account/read` projects managed cached ChatGPT AND external token modes
    /// (`chatgptAuthTokens`, `agentIdentity`, `personalAccessToken`) into the
    /// same `Account::Chatgpt` variant. Without independent `authMode == chatgpt`
    /// proof, cached-only auth is unproven and must fail closed.
    UnprovenOrExternalAuthMode {
        observed_mode: Option<WireAuthMode>,
    },
    ThirdPartyOrNonOpenAiProvider {
        effective_provider: String,
        requires_openai_auth: bool,
    },
    InsufficientAccountIdentity,
    AmbiguousWorkspaceIdentity {
        plan_type: WirePlanType,
    },
    WrongAccountIdentity {
        expected: String,
        observed: String,
    },
    AccountSwitched {
        detail: &'static str,
    },
    ResumeDrift {
        reason: &'static str,
    },
}

impl AccountGateError {
    /// Safe diagnostic code guaranteed to contain no email, workspace name,
    /// raw user ID, or credential material.
    pub(super) fn safe_diagnostic_code(&self) -> &'static str {
        match self {
            Self::Unauthenticated => "sim.codex.account.unauthenticated",
            Self::NonChatgptAuthMode { .. } => "sim.codex.account.non_chatgpt_auth_mode",
            Self::UnprovenOrExternalAuthMode { .. } => {
                "sim.codex.account.unproven_or_external_auth_mode"
            }
            Self::ThirdPartyOrNonOpenAiProvider { .. } => "sim.codex.account.non_openai_provider",
            Self::InsufficientAccountIdentity => "sim.codex.account.identity_insufficient",
            Self::AmbiguousWorkspaceIdentity { .. } => "sim.codex.account.workspace_ambiguous",
            Self::WrongAccountIdentity { .. } => "sim.codex.account.wrong_account",
            Self::AccountSwitched { .. } => "sim.codex.account.switched",
            Self::ResumeDrift { .. } => "sim.codex.account.resume_drift",
        }
    }

    pub(super) fn safe_diagnostic_summary(&self) -> String {
        match self {
            Self::Unauthenticated => {
                "Cached ChatGPT login required; account/read reported no active account".to_owned()
            }
            Self::NonChatgptAuthMode { observed_kind } => {
                format!("Cached ChatGPT login required; observed auth mode {observed_kind}")
            }
            Self::UnprovenOrExternalAuthMode { observed_mode } => format!(
                "Managed cached ChatGPT auth mode unproven (observed authMethod={observed_mode:?}); account/read alone cannot distinguish cached ChatGPT from external token auth"
            ),
            Self::ThirdPartyOrNonOpenAiProvider {
                effective_provider,
                requires_openai_auth,
            } => format!(
                "Effective provider {effective_provider} (requiresOpenaiAuth={requires_openai_auth}) is not first-party OpenAI ChatGPT"
            ),
            Self::InsufficientAccountIdentity => {
                "account/read omitted stable userId; email and planType alone cannot prove stable identity"
                    .to_owned()
            }
            Self::AmbiguousWorkspaceIdentity { plan_type } => format!(
                "Workspace or unknown plan {} lacks workspaceRouting.chatgptAccountId; workspace identity is ambiguous",
                plan_type.as_wire()
            ),
            Self::WrongAccountIdentity { expected, observed } => {
                format!("Pinned account mismatch: expected {expected}, observed {observed}")
            }
            Self::AccountSwitched { detail } => {
                format!("Active account changed mid-session: {detail}")
            }
            Self::ResumeDrift { reason } => {
                format!("Resumed thread drifted from pinned trusted selection: {reason}")
            }
        }
    }
}

/// Evaluates `config/read` + `getAuthStatus` (non-credential auth-mode proof) +
/// `account/read` before any thread or turn effect.
///
/// Fails closed whenever evidence is missing, external/unproven auth mode,
/// non-ChatGPT, third-party, ambiguous, or mismatched. Never collects
/// credentials or retains PII.
pub(super) fn verify_account_preflight(
    policy: &TrustedChatgptPolicy,
    config: &WireConfigReadResponse,
    auth_status: Option<&WireGetAuthStatusResponse>,
    account_read: &WireGetAccountResponse,
) -> Result<VerifiedChatgptIdentity, AccountGateError> {
    let effective_provider = config
        .model_provider
        .as_deref()
        .filter(|provider| !provider.trim().is_empty())
        .unwrap_or(DEFAULT_OPENAI_PROVIDER);

    if effective_provider != DEFAULT_OPENAI_PROVIDER || !account_read.requires_openai_auth {
        return Err(AccountGateError::ThirdPartyOrNonOpenAiProvider {
            effective_provider: effective_provider.to_owned(),
            requires_openai_auth: account_read.requires_openai_auth,
        });
    }

    let plan_type = match &account_read.account {
        None => return Err(AccountGateError::Unauthenticated),
        Some(WireAccount::ApiKey) => {
            return Err(AccountGateError::NonChatgptAuthMode {
                observed_kind: "apiKey",
            });
        }
        Some(WireAccount::AmazonBedrock { .. }) => {
            return Err(AccountGateError::NonChatgptAuthMode {
                observed_kind: "amazonBedrock",
            });
        }
        Some(WireAccount::Gcp) => {
            return Err(AccountGateError::NonChatgptAuthMode {
                observed_kind: "gcp",
            });
        }
        Some(WireAccount::Chatgpt { plan_type, .. }) => *plan_type,
    };

    // Independent non-credential proof of managed cached ChatGPT auth:
    // upstream provider.rs projects Chatgpt, ChatgptAuthTokens, AgentIdentity,
    // and PersonalAccessToken into the same Account::Chatgpt variant.
    match auth_status {
        Some(status)
            if status.auth_method == Some(WireAuthMode::Chatgpt)
                && status.requires_openai_auth != Some(false) => {}
        Some(status) => {
            return Err(AccountGateError::UnprovenOrExternalAuthMode {
                observed_mode: status.auth_method,
            });
        }
        None => {
            return Err(AccountGateError::UnprovenOrExternalAuthMode {
                observed_mode: None,
            });
        }
    }

    let Some(user_id) = account_read
        .user_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    else {
        return Err(AccountGateError::InsufficientAccountIdentity);
    };

    let workspace_account_id = account_read
        .workspace_routing
        .as_ref()
        .map(|routing| routing.chatgpt_account_id.as_str())
        .filter(|id| !id.trim().is_empty());

    if policy.require_workspace_id_for_workspace_plans
        && plan_type.requires_workspace_binding()
        && workspace_account_id.is_none()
    {
        return Err(AccountGateError::AmbiguousWorkspaceIdentity { plan_type });
    }

    let fingerprint = StableAccountFingerprint::derive(user_id, workspace_account_id);
    if let Some(expected) = &policy.pinned_fingerprint
        && expected != &fingerprint
    {
        return Err(AccountGateError::WrongAccountIdentity {
            expected: expected.as_redacted_token(),
            observed: fingerprint.as_redacted_token(),
        });
    }

    Ok(VerifiedChatgptIdentity {
        fingerprint,
        plan_type,
        effective_provider: effective_provider.to_owned(),
    })
}

/// Disposition of an `account/updated` notification received on an open
/// app-server connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum AccountUpdatedDisposition {
    /// `reason == Some(WorkspaceRoutingReady)` with `authMode == Some(Chatgpt)`:
    /// routing completed for the same owner generation, but the caller must
    /// still re-read `config/read` + `getAuthStatus` + `account/read` to verify
    /// the stable fingerprint.
    ReverifyViaAccountRead,
    /// Auth mode changed, logged out, or switched without a same-owner routing
    /// reason; fail closed before the next prompt.
    FailClosed(AccountGateError),
}

pub(super) fn classify_account_updated(
    notification: &WireAccountUpdatedNotification,
) -> AccountUpdatedDisposition {
    match (notification.auth_mode, notification.reason) {
        (Some(WireAuthMode::Chatgpt), Some(WireAccountUpdateReason::WorkspaceRoutingReady)) => {
            AccountUpdatedDisposition::ReverifyViaAccountRead
        }
        (None, _) => AccountUpdatedDisposition::FailClosed(AccountGateError::AccountSwitched {
            detail: "account/updated reported logout (authMode=null)",
        }),
        (Some(WireAuthMode::ApiKey), _) => {
            AccountUpdatedDisposition::FailClosed(AccountGateError::AccountSwitched {
                detail: "account/updated switched from ChatGPT to API key",
            })
        }
        (Some(WireAuthMode::Chatgpt), None) => {
            AccountUpdatedDisposition::FailClosed(AccountGateError::AccountSwitched {
                detail: "account/updated changed ChatGPT auth without same-owner routing reason",
            })
        }
        (Some(WireAuthMode::Chatgpt), Some(WireAccountUpdateReason::Unknown)) => {
            AccountUpdatedDisposition::FailClosed(AccountGateError::AccountSwitched {
                detail: "account/updated carried unknown update reason",
            })
        }
        (Some(_other_mode), _) => {
            AccountUpdatedDisposition::FailClosed(AccountGateError::AccountSwitched {
                detail: "account/updated switched to non-ChatGPT auth mode",
            })
        }
    }
}

/// Client-side resume drift check required because official
/// `thread_resume_account.rs` exempts non-`codex-tui`/`codex_exec` clients.
pub(super) fn verify_resume_drift(
    expected_thread_id: &str,
    pinned_identity: &VerifiedChatgptIdentity,
    resumed_identity: &VerifiedChatgptIdentity,
    pinned_model: &str,
    pinned_effort: Option<&str>,
    resumed_thread: &WireThreadEffectiveResponse,
) -> Result<(), AccountGateError> {
    if resumed_thread.thread_id != expected_thread_id {
        return Err(AccountGateError::ResumeDrift {
            reason: "resumed thread id did not match requested pinned thread id",
        });
    }
    if pinned_identity.fingerprint != resumed_identity.fingerprint {
        return Err(AccountGateError::ResumeDrift {
            reason: "resumed under a different ChatGPT account or workspace fingerprint",
        });
    }
    if resumed_thread.model_provider != DEFAULT_OPENAI_PROVIDER {
        return Err(AccountGateError::ResumeDrift {
            reason: "resumed thread effective modelProvider is not openai",
        });
    }
    if resumed_thread.model != pinned_model {
        return Err(AccountGateError::ResumeDrift {
            reason: "resumed thread effective model drifted from pinned selection",
        });
    }
    if let Some(expected_effort) = pinned_effort
        && resumed_thread.reasoning_effort.as_deref() != Some(expected_effort)
    {
        return Err(AccountGateError::ResumeDrift {
            reason: "resumed thread effective reasoningEffort drifted from pinned selection",
        });
    }
    Ok(())
}
