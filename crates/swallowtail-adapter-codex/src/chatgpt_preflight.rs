//! Credential-free Codex `0.179.0` ChatGPT account and model preflight.
//!
//! Runs `config/read`, `getAuthStatus(includeToken=false, refreshToken=false)`,
//! `account/read(refreshToken=false)`, and `model/list(includeHidden=false)`
//! on the real app-server RPC connection without requesting credentials,
//! persisting raw identifiers, or starting any thread or turn.
//!
//! Because pinned Codex `0.179.0` (`def35dcf1e9d26e96d542cbe87d9db15d088cb6b`)
//! serves `getAuthStatus` and `account/read` as separate RPCs without a shared
//! auth generation (MP-06), this preflight never infers atomic same-account
//! continuity and returns [`CodexChatgptPreflightOutcome::Unverified`] when
//! all individually observable checks pass.

mod driver;
pub(crate) mod evaluate;
pub(crate) mod wire;

#[cfg(test)]
mod tests;

use sha2::{Digest, Sha256};
use std::fmt;
use std::sync::Arc;
use swallowtail_core::{CancellationScope, ModelId, ReasoningMode};
use swallowtail_runtime::{
    BoxFuture, CancellationAcknowledgement, CancellationControl, CleanupOutcome, Deadline,
    ImmediateCancellation, RequestId, RuntimeFailure, WorkingResourceRef,
};

pub(crate) use driver::{
    SessionPreflightContext, TrustedChatgptGate, enforce_session_preflight_gate,
    validate_exact_preflight_version,
};
pub(crate) use evaluate::{
    AccountGuardOutcome, AccountUpdateSnapshot, AccountUpdateTracker, check_account_guard,
};

const IDENTITY_DOMAIN_SEPARATOR: &[u8] = b"swallowtail.codex.chatgpt.identity.v1\0";

/// Opaque, non-PII account fingerprint derived from stable server identifiers.
///
/// Computed from `userId` and optional `workspaceRouting.chatgptAccountId`
/// using a domain-separated SHA-256 digest. Never stores `account.email`,
/// `account.workspaceName`, raw `userId`, raw `chatgptAccountId`, or any
/// credential material.
#[derive(Clone, Eq, PartialEq)]
pub struct CodexAccountFingerprint {
    digest: [u8; 32],
    has_workspace_binding: bool,
}

impl CodexAccountFingerprint {
    pub(crate) fn derive(user_id: &str, workspace_account_id: Option<&str>) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(IDENTITY_DOMAIN_SEPARATOR);
        hasher.update(b"user:");
        hasher.update(user_id.as_bytes());
        hasher.update(b"\0workspace:");
        if let Some(workspace_id) = workspace_account_id {
            hasher.update(workspace_id.as_bytes());
        }
        let digest: [u8; 32] = hasher.finalize().into();
        Self {
            digest,
            has_workspace_binding: workspace_account_id.is_some(),
        }
    }

    /// Returns a redacted diagnostic token (`sha256:<16 hex chars>`).
    #[must_use]
    pub fn redacted_token(&self) -> String {
        let mut token = String::with_capacity("sha256:".len() + 16);
        token.push_str("sha256:");
        for byte in &self.digest[..8] {
            use std::fmt::Write as _;
            let _ = write!(&mut token, "{byte:02x}");
        }
        token
    }

    /// Reports whether this fingerprint includes a workspace account binding.
    #[must_use]
    pub const fn has_workspace_binding(&self) -> bool {
        self.has_workspace_binding
    }
}

impl fmt::Debug for CodexAccountFingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodexAccountFingerprint")
            .field("token", &self.redacted_token())
            .field("has_workspace_binding", &self.has_workspace_binding)
            .finish()
    }
}

/// ChatGPT subscription plan reported by `account/read`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CodexAccountPlan {
    /// Free plan.
    Free,
    /// Go plan.
    Go,
    /// Plus plan.
    Plus,
    /// Pro plan.
    Pro,
    /// Pro Lite plan.
    ProLite,
    /// Pro Max plan.
    ProMax,
    /// Team workspace plan.
    Team,
    /// Business workspace plan.
    Business,
    /// Enterprise workspace plan.
    Enterprise,
    /// Education workspace plan.
    Edu,
    /// Science workspace plan.
    Sci,
    /// Science Plus workspace plan.
    SciPlus,
    /// Plan value unrecognized by the pinned `0.179.0` taxonomy.
    Unknown,
}

impl CodexAccountPlan {
    pub(crate) fn from_wire(raw: &str) -> Self {
        match raw {
            "free" => Self::Free,
            "go" => Self::Go,
            "plus" => Self::Plus,
            "pro" => Self::Pro,
            "prolite" => Self::ProLite,
            "promax" => Self::ProMax,
            "team" | "self_serve_business_prolite" | "self_serve_business_usage_based" => {
                Self::Team
            }
            "business"
            | "ent26"
            | "hc_consumption"
            | "law"
            | "finserv"
            | "enterprise_cbp_automation"
            | "enterprise_cbp_usage_based" => Self::Business,
            "enterprise" => Self::Enterprise,
            "edu" | "edu_plus" | "edu_pro" => Self::Edu,
            "sci" => Self::Sci,
            "sci_plus" => Self::SciPlus,
            _ => Self::Unknown,
        }
    }

    /// Reports whether official Codex `0.179.0` classifies this plan as a
    /// workspace account.
    #[must_use]
    pub const fn is_workspace_account(self) -> bool {
        matches!(
            self,
            Self::Team | Self::Business | Self::Enterprise | Self::Edu | Self::Sci | Self::SciPlus
        )
    }

    /// Reports whether this plan requires `workspaceRouting.chatgptAccountId`
    /// to avoid ambiguous workspace identity.
    #[must_use]
    pub const fn requires_workspace_binding(self) -> bool {
        self.is_workspace_account() || matches!(self, Self::Unknown)
    }

    /// Returns the wire-level plan identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Go => "go",
            Self::Plus => "plus",
            Self::Pro => "pro",
            Self::ProLite => "prolite",
            Self::ProMax => "promax",
            Self::Team => "team",
            Self::Business => "business",
            Self::Enterprise => "enterprise",
            Self::Edu => "edu",
            Self::Sci => "sci",
            Self::SciPlus => "sci_plus",
            Self::Unknown => "unknown",
        }
    }
}

/// Shared operation-scoped cancellation signal for credential-free preflight.
#[derive(Clone, Debug)]
pub struct CodexPreflightCancellation {
    inner: Arc<ImmediateCancellation>,
}

impl CodexPreflightCancellation {
    /// Creates an unrequested cancellation signal for one preflight call.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ImmediateCancellation::new(
                CancellationScope::DiscoveryProbe,
            )),
        }
    }

    /// Reports whether cancellation has been requested.
    #[must_use]
    pub fn is_requested(&self) -> bool {
        self.inner.is_requested()
    }

    pub(crate) fn inner(&self) -> &ImmediateCancellation {
        &self.inner
    }
}

impl Default for CodexPreflightCancellation {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationControl for CodexPreflightCancellation {
    fn scope(&self) -> CancellationScope {
        self.inner.scope()
    }

    fn request(&self) -> BoxFuture<'_, Result<CancellationAcknowledgement, RuntimeFailure>> {
        self.inner.request()
    }
}

/// Request for one credential-free Codex `0.179.0` account and model preflight.
#[derive(Clone, Debug)]
pub struct CodexChatgptPreflightRequest {
    request_id: RequestId,
    model_id: ModelId,
    reasoning_effort: Option<ReasoningMode>,
    pinned_account: Option<CodexAccountFingerprint>,
    working_resource: Option<WorkingResourceRef>,
    deadline: Option<Deadline>,
    cancellation: Option<CodexPreflightCancellation>,
}

impl CodexChatgptPreflightRequest {
    /// Creates a preflight request for one exact model identifier.
    #[must_use]
    pub const fn new(request_id: RequestId, model_id: ModelId) -> Self {
        Self {
            request_id,
            model_id,
            reasoning_effort: None,
            pinned_account: None,
            working_resource: None,
            deadline: None,
            cancellation: None,
        }
    }

    /// Requires the listed model to advertise this exact reasoning effort.
    #[must_use]
    pub fn with_reasoning_effort(mut self, effort: ReasoningMode) -> Self {
        self.reasoning_effort = Some(effort);
        self
    }

    /// Requires the observed non-PII account fingerprint to match this pinned value.
    #[must_use]
    pub fn with_pinned_account(mut self, fingerprint: CodexAccountFingerprint) -> Self {
        self.pinned_account = Some(fingerprint);
        self
    }

    /// Scopes `config/read` and process startup to one host-approved working resource.
    #[must_use]
    pub fn with_working_resource(mut self, working_resource: WorkingResourceRef) -> Self {
        self.working_resource = Some(working_resource);
        self
    }

    /// Bounds preflight execution with a host-monotonic deadline.
    #[must_use]
    pub const fn with_deadline(mut self, deadline: Deadline) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// Attaches an explicit cancellation control to the preflight call.
    #[must_use]
    pub fn with_cancellation(mut self, cancellation: CodexPreflightCancellation) -> Self {
        self.cancellation = Some(cancellation);
        self
    }

    /// Returns the request identifier.
    #[must_use]
    pub const fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    /// Returns the requested model identifier.
    #[must_use]
    pub const fn model_id(&self) -> &ModelId {
        &self.model_id
    }

    /// Returns the optional requested reasoning effort.
    #[must_use]
    pub const fn reasoning_effort(&self) -> Option<&ReasoningMode> {
        self.reasoning_effort.as_ref()
    }

    /// Returns the optional pinned account fingerprint.
    #[must_use]
    pub const fn pinned_account(&self) -> Option<&CodexAccountFingerprint> {
        self.pinned_account.as_ref()
    }

    /// Returns the optional working resource reference.
    #[must_use]
    pub const fn working_resource(&self) -> Option<&WorkingResourceRef> {
        self.working_resource.as_ref()
    }

    /// Returns the optional preflight deadline.
    #[must_use]
    pub const fn deadline(&self) -> Option<Deadline> {
        self.deadline
    }

    /// Returns the optional preflight cancellation control.
    #[must_use]
    pub const fn cancellation(&self) -> Option<&CodexPreflightCancellation> {
        self.cancellation.as_ref()
    }
}

/// Truthful model-catalog observation from `model/list`.
///
/// Proves catalog membership and declared reasoning effort options only;
/// never establishes account entitlement, quota, or effective execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexModelCatalogEvidence {
    model_id: ModelId,
    hidden: bool,
    supported_efforts: Vec<ReasoningMode>,
    availability_nux_present: bool,
}

impl CodexModelCatalogEvidence {
    pub(crate) const fn new(
        model_id: ModelId,
        hidden: bool,
        supported_efforts: Vec<ReasoningMode>,
        availability_nux_present: bool,
    ) -> Self {
        Self {
            model_id,
            hidden,
            supported_efforts,
            availability_nux_present,
        }
    }

    /// Returns the matched model identifier.
    #[must_use]
    pub const fn model_id(&self) -> &ModelId {
        &self.model_id
    }

    /// Reports whether the catalog entry was marked hidden.
    #[must_use]
    pub const fn hidden(&self) -> bool {
        self.hidden
    }

    /// Returns the reasoning effort modes declared by the catalog entry.
    #[must_use]
    pub fn supported_efforts(&self) -> &[ReasoningMode] {
        &self.supported_efforts
    }

    /// Reports whether the catalog entry carried an availability NUX message.
    #[must_use]
    pub const fn availability_nux_present(&self) -> bool {
        self.availability_nux_present
    }

    /// Always returns `false`: a catalog listing cannot establish entitlement,
    /// quota, or effective execution.
    #[must_use]
    pub const fn proves_entitlement_or_execution(&self) -> bool {
        false
    }
}

/// Truthful, non-PII evidence observed during credential-free preflight.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexChatgptPreflightEvidence {
    fingerprint: CodexAccountFingerprint,
    plan: CodexAccountPlan,
    effective_provider: String,
    catalog: CodexModelCatalogEvidence,
}

impl CodexChatgptPreflightEvidence {
    pub(crate) const fn new(
        fingerprint: CodexAccountFingerprint,
        plan: CodexAccountPlan,
        effective_provider: String,
        catalog: CodexModelCatalogEvidence,
    ) -> Self {
        Self {
            fingerprint,
            plan,
            effective_provider,
            catalog,
        }
    }

    /// Returns the opaque non-PII account fingerprint.
    #[must_use]
    pub const fn fingerprint(&self) -> &CodexAccountFingerprint {
        &self.fingerprint
    }

    /// Returns the observed ChatGPT plan classification.
    #[must_use]
    pub const fn plan(&self) -> CodexAccountPlan {
        self.plan
    }

    /// Returns the effective provider confirmed by `config/read`.
    #[must_use]
    pub fn effective_provider(&self) -> &str {
        &self.effective_provider
    }

    /// Returns the observed `model/list` evidence.
    #[must_use]
    pub const fn catalog(&self) -> &CodexModelCatalogEvidence {
        &self.catalog
    }
}

/// Protocol blocker preventing full verification on the qualified `0.179.0` route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CodexPreflightBlocker {
    /// MP-06: Codex `0.179.0` exposes `getAuthStatus` (auth mode without
    /// `userId` or generation) and `account/read` (`userId` without `authMode`
    /// or generation) as separate RPCs, so atomic same-account continuity
    /// cannot be proven.
    UnverifiedAuthIdentityContinuity,
}

impl CodexPreflightBlocker {
    /// Returns the stable safe diagnostic code for this blocker.
    #[must_use]
    pub const fn diagnostic_code(self) -> &'static str {
        match self {
            Self::UnverifiedAuthIdentityContinuity => {
                "swallowtail.codex.app_server.preflight_continuity_unverified"
            }
        }
    }

    /// Returns a concise, non-PII description of the protocol blocker.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::UnverifiedAuthIdentityContinuity => {
                "Codex 0.179.0 getAuthStatus and account/read carry no shared auth generation, so atomic same-account continuity (MP-06) cannot be proven"
            }
        }
    }
}

/// Bounded, non-PII refusal reason returned by credential-free preflight.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CodexPreflightRefusal {
    /// No active account was reported by `account/read`.
    Unauthenticated,
    /// Active authentication is API-key rather than cached ChatGPT.
    ApiKeyAuth,
    /// Active authentication uses externally supplied or programmatic tokens
    /// rather than Codex-managed cached ChatGPT login.
    ExternalTokenAuth {
        /// Wire `authMethod` name observed from `getAuthStatus`.
        observed_mode: &'static str,
    },
    /// Effective provider or account is not first-party OpenAI ChatGPT.
    NonOpenAiProvider {
        /// Effective provider name from config or account variant.
        effective_provider: String,
        /// Value of `requiresOpenaiAuth` observed on the wire.
        requires_openai_auth: bool,
    },
    /// Effective Codex config overrides a first-party OpenAI or ChatGPT endpoint URL
    /// (any non-empty `openai_base_url` or `model_providers.openai.base_url`, or a
    /// `chatgpt_base_url` other than Codex's first-party `https://chatgpt.com/backend-api/`
    /// default, with or without trailing slash).
    RedirectedProviderEndpoint {
        /// Static config key carrying the redirected URL override (URL is never echoed).
        field: &'static str,
    },
    /// `account/read` omitted a non-empty stable `userId`.
    MissingAccountIdentity,
    /// Workspace or unknown plan lacked `workspaceRouting.chatgptAccountId`.
    AmbiguousWorkspaceIdentity {
        /// Observed ChatGPT plan classification.
        plan: CodexAccountPlan,
    },
    /// `getAuthStatus` and `account/read` reported missing or conflicting
    /// authentication evidence.
    ConflictingAuthEvidence {
        /// Static safe explanation of the conflict.
        detail: &'static str,
    },
    /// Observed account fingerprint did not match the caller's pinned account.
    AccountMismatch {
        /// Redacted token of the expected fingerprint.
        expected_redacted: String,
        /// Redacted token of the observed fingerprint.
        observed_redacted: String,
    },
    /// An `account/updated` notification invalidated account certainty.
    AccountChanged {
        /// Static safe explanation of the change.
        detail: &'static str,
    },
    /// A malformed `account/updated` or inbound frame revoked account certainty.
    AccountUpdateDecodeFailed,
    /// Requested model was not present in `model/list`.
    ModelNotListed {
        /// Requested model identifier.
        requested_model: ModelId,
    },
    /// Requested model was listed but does not advertise the requested effort.
    EffortUnsupported {
        /// Requested model identifier.
        requested_model: ModelId,
        /// Requested reasoning effort.
        requested_effort: ReasoningMode,
    },
    /// Effective thread or resume response drifted from the pinned selection.
    ResumeDrift {
        /// Static safe explanation of the drift.
        reason: &'static str,
    },
    /// One of the preflight RPC requests was rejected by app-server.
    RpcRequestRejected {
        /// Static name of the preflight stage that was rejected.
        stage: &'static str,
    },
    /// One of the preflight RPC responses failed schema validation.
    MalformedResponse {
        /// Static name of the preflight stage that failed to decode.
        stage: &'static str,
    },
}

impl CodexPreflightRefusal {
    /// Returns a stable, non-PII diagnostic code for this refusal.
    #[must_use]
    pub const fn diagnostic_code(&self) -> &'static str {
        match self {
            Self::Unauthenticated => "swallowtail.codex.preflight.unauthenticated",
            Self::ApiKeyAuth => "swallowtail.codex.preflight.api_key_auth",
            Self::ExternalTokenAuth { .. } => "swallowtail.codex.preflight.external_token_auth",
            Self::NonOpenAiProvider { .. } => "swallowtail.codex.preflight.non_openai_provider",
            Self::RedirectedProviderEndpoint { .. } => {
                "swallowtail.codex.preflight.redirected_provider_endpoint"
            }
            Self::MissingAccountIdentity => "swallowtail.codex.preflight.missing_account_identity",
            Self::AmbiguousWorkspaceIdentity { .. } => {
                "swallowtail.codex.preflight.ambiguous_workspace_identity"
            }
            Self::ConflictingAuthEvidence { .. } => {
                "swallowtail.codex.preflight.conflicting_auth_evidence"
            }
            Self::AccountMismatch { .. } => "swallowtail.codex.preflight.account_mismatch",
            Self::AccountChanged { .. } => "swallowtail.codex.preflight.account_changed",
            Self::AccountUpdateDecodeFailed => {
                "swallowtail.codex.preflight.account_update_decode_failed"
            }
            Self::ModelNotListed { .. } => "swallowtail.codex.preflight.model_not_listed",
            Self::EffortUnsupported { .. } => "swallowtail.codex.preflight.effort_unsupported",
            Self::ResumeDrift { .. } => "swallowtail.codex.preflight.resume_drift",
            Self::RpcRequestRejected { .. } => "swallowtail.codex.preflight.rpc_request_rejected",
            Self::MalformedResponse { .. } => "swallowtail.codex.preflight.malformed_response",
        }
    }

    /// Returns a safe, non-PII summary of the refusal.
    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Self::Unauthenticated => {
                "cached ChatGPT login required; account/read reported no active account".to_owned()
            }
            Self::ApiKeyAuth => {
                "cached ChatGPT login required; active authentication is apiKey".to_owned()
            }
            Self::ExternalTokenAuth { observed_mode } => format!(
                "cached ChatGPT login required; observed external or programmatic authMethod `{observed_mode}`"
            ),
            Self::NonOpenAiProvider {
                effective_provider,
                requires_openai_auth,
            } => format!(
                "effective provider `{effective_provider}` (requiresOpenaiAuth={requires_openai_auth}) is not first-party OpenAI ChatGPT"
            ),
            Self::RedirectedProviderEndpoint { field } => {
                format!("effective Codex config overrides first-party endpoint via `{field}`")
            }
            Self::MissingAccountIdentity => {
                "account/read omitted stable userId; email and planType cannot establish stable identity"
                    .to_owned()
            }
            Self::AmbiguousWorkspaceIdentity { plan } => format!(
                "workspace or unknown plan `{}` lacks workspaceRouting.chatgptAccountId",
                plan.as_str()
            ),
            Self::ConflictingAuthEvidence { detail } => {
                format!("missing or conflicting authentication evidence: {detail}")
            }
            Self::AccountMismatch {
                expected_redacted,
                observed_redacted,
            } => format!(
                "pinned account mismatch: expected {expected_redacted}, observed {observed_redacted}"
            ),
            Self::AccountChanged { detail } => {
                format!("account certainty invalidated by account/updated: {detail}")
            }
            Self::AccountUpdateDecodeFailed => {
                "account certainty invalidated by malformed account/updated or inbound decode failure"
                    .to_owned()
            }
            Self::ModelNotListed { requested_model } => {
                format!("requested model `{}` was not listed by model/list", requested_model.as_str())
            }
            Self::EffortUnsupported {
                requested_model,
                requested_effort,
            } => format!(
                "requested model `{}` does not advertise reasoning effort `{}`",
                requested_model.as_str(),
                requested_effort.as_str()
            ),
            Self::ResumeDrift { reason } => {
                format!("resumed thread drifted from pinned selection: {reason}")
            }
            Self::RpcRequestRejected { stage } => {
                format!("Codex app-server rejected `{stage}` during preflight")
            }
            Self::MalformedResponse { stage } => {
                format!("Codex app-server returned a malformed `{stage}` response")
            }
        }
    }
}

/// Bounded outcome of one credential-free Codex `0.179.0` preflight.
///
/// Always closes and joins the app-server connection before returning, and
/// never starts a thread or turn.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CodexChatgptPreflightOutcome {
    /// All individually observable checks passed, but atomic same-account
    /// continuity (MP-06) cannot be proven on Codex `0.179.0`.
    Unverified {
        /// Truthful non-PII evidence observed before closing the connection.
        evidence: CodexChatgptPreflightEvidence,
        /// Exact protocol blocker preventing verified trust.
        blocker: CodexPreflightBlocker,
        /// Joined teardown outcome for the preflight connection.
        cleanup: CleanupOutcome,
    },
    /// Preflight refused the route before any thread or prompt effect.
    Refused {
        /// Bounded typed refusal reason.
        reason: CodexPreflightRefusal,
        /// Joined teardown outcome for the preflight connection.
        cleanup: CleanupOutcome,
    },
}

impl CodexChatgptPreflightOutcome {
    /// Returns the joined cleanup outcome for the preflight connection.
    #[must_use]
    pub const fn cleanup(&self) -> &CleanupOutcome {
        match self {
            Self::Unverified { cleanup, .. } | Self::Refused { cleanup, .. } => cleanup,
        }
    }

    /// Reports whether preflight ended in the MP-06 unverified state.
    #[must_use]
    pub const fn is_unverified(&self) -> bool {
        matches!(self, Self::Unverified { .. })
    }

    /// Reports whether preflight refused the route.
    #[must_use]
    pub const fn is_refused(&self) -> bool {
        matches!(self, Self::Refused { .. })
    }
}
