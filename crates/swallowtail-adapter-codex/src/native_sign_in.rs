//! Ordinary signed-in native Codex trusted-project support on exact `0.179.0`.
//!
//! Uses an existing first-party Codex-managed ChatGPT login with explicit
//! pre-prompt disclosure that account continuity (MP-06), model entitlement,
//! and effective metering remain unknown.

use crate::access::CODEX_CHATGPT_SUBSCRIPTION_AUDIENCE;
use crate::chatgpt_preflight::evaluate::{
    AccountUpdateInvalidation, AccountUpdateSnapshot, VerifiedAccountObservation,
    classify_decisive_auth_method_on_account_read_error, derive_user_digest,
    verify_account_preflight,
};
use crate::chatgpt_preflight::wire::{
    DEFAULT_OPENAI_PROVIDER, WireConfigReadResponse, WireGetAccountResponse,
    WireGetAuthStatusResponse,
};
use crate::chatgpt_preflight::{CodexAccountFingerprint, CodexAccountPlan, CodexPreflightRefusal};
use crate::rpc::{RpcConnection, failure};
use crate::session::CodexSessionHandle;
use serde_json::{Value, json};
use swallowtail_core::{
    AccessProfile, AccessProfileId, ConfiguredInstanceId, CredentialMechanism, EntitlementMetering,
    ExecutionHostId, PreflightPlan, ReasoningMode, SessionRef, SupportAuthority,
};
use swallowtail_runtime::{
    BoxFuture, CancellationControl, CleanupOutcome, HostServices, InteractiveSessionHandle,
    RequestId, RuntimeFailure, RuntimeSessionId, SessionCleanupRequest, SessionReasoningEffort,
    SessionResumeBinding, TurnHandle, TurnRequest, WorkingResourceRef,
};

/// Maximum bounded re-verification restarts on same-owner
/// `account/updated(authMode=chatgpt, reason=workspaceRoutingReady)`.
const MAX_ROUTING_READY_REVERIFICATIONS: usize = 2;

/// Truthful, non-PII auth observations recorded when an ordinary signed-in
/// native Codex session opened or resumed, before any prompt is dispatched.
///
/// Separates the host-selected profile and instantaneous wire observations
/// from account continuity, model entitlement, and effective metering, all of
/// which remain explicitly unknown on Codex `0.179.0`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexSignedInAuthEvidence {
    execution_host_id: ExecutionHostId,
    instance_id: ConfiguredInstanceId,
    access_profile_id: AccessProfileId,
    working_resource: WorkingResourceRef,
    fingerprint: CodexAccountFingerprint,
    plan: CodexAccountPlan,
    effective_provider: String,
}

impl CodexSignedInAuthEvidence {
    pub(crate) fn new(
        plan: &PreflightPlan,
        working_resource: WorkingResourceRef,
        observed: &VerifiedAccountObservation,
    ) -> Self {
        Self {
            execution_host_id: plan.execution_host_id().clone(),
            instance_id: plan.instance_id().clone(),
            access_profile_id: plan.access_profile_id().clone(),
            working_resource,
            fingerprint: observed.fingerprint.clone(),
            plan: observed.plan,
            effective_provider: observed.effective_provider.clone(),
        }
    }

    /// Returns the execution host bound to this attachment.
    #[must_use]
    pub const fn execution_host_id(&self) -> &ExecutionHostId {
        &self.execution_host_id
    }

    /// Returns the configured instance bound to this attachment.
    #[must_use]
    pub const fn instance_id(&self) -> &ConfiguredInstanceId {
        &self.instance_id
    }

    /// Returns the host-selected access profile bound to this attachment.
    #[must_use]
    pub const fn access_profile_id(&self) -> &AccessProfileId {
        &self.access_profile_id
    }

    /// Returns the opaque working resource bound to this attachment.
    #[must_use]
    pub const fn working_resource(&self) -> &WorkingResourceRef {
        &self.working_resource
    }

    /// Returns the redacted non-PII account and workspace fingerprint observed
    /// at attachment time.
    #[must_use]
    pub const fn fingerprint(&self) -> &CodexAccountFingerprint {
        &self.fingerprint
    }

    /// Returns the ChatGPT plan classification observed from `account/read`.
    #[must_use]
    pub const fn plan(&self) -> CodexAccountPlan {
        self.plan
    }

    /// Returns the first-party effective provider confirmed by `config/read`.
    #[must_use]
    pub fn effective_provider(&self) -> &str {
        &self.effective_provider
    }

    /// Always returns `false`: Codex `0.179.0` carries no shared auth
    /// generation across `getAuthStatus`, `account/read`, and turn dispatch
    /// (MP-06), so atomic same-account continuity is not verified.
    #[must_use]
    pub const fn account_continuity_verified(&self) -> bool {
        false
    }

    /// Always returns `false`: observed sign-in and plan metadata never prove
    /// model entitlement, quota, or effective execution.
    #[must_use]
    pub const fn proves_entitlement_or_execution(&self) -> bool {
        false
    }

    /// Always returns [`EntitlementMetering::Unknown`]: instantaneous auth and
    /// plan observations do not establish effective billing or allowance.
    #[must_use]
    pub const fn effective_metering(&self) -> EntitlementMetering {
        EntitlementMetering::Unknown
    }
}

/// Interactive handle for an ordinary signed-in native Codex trusted-project
/// session on exact `0.179.0`.
///
/// Exposes redacted pre-prompt [`CodexSignedInAuthEvidence`] alongside the
/// standard [`InteractiveSessionHandle`] operations and rechecks first-party
/// config, managed auth, and bound account identity before every turn dispatch.
pub struct CodexSignedInTrustedProjectSessionHandle {
    inner: CodexSessionHandle,
    auth_evidence: CodexSignedInAuthEvidence,
}

impl CodexSignedInTrustedProjectSessionHandle {
    pub(crate) const fn new(
        inner: CodexSessionHandle,
        auth_evidence: CodexSignedInAuthEvidence,
    ) -> Self {
        Self {
            inner,
            auth_evidence,
        }
    }

    /// Returns the redacted pre-prompt auth observations and explicit unknowns
    /// recorded when this session opened or resumed.
    #[must_use]
    pub const fn auth_evidence(&self) -> &CodexSignedInAuthEvidence {
        &self.auth_evidence
    }

    /// Inspects native instruction and skill discovery on this connection.
    ///
    /// Opening, resuming and prompting never run discovery. This call rechecks
    /// the managed account, reads the effective configuration, forces one
    /// `skills/list` reload and reads the matching files through the session's
    /// own lease. `services` authorizes those reads and must come from the
    /// session's execution host with its working-resource I/O service.
    ///
    /// A refusal returns no partial evidence and leaves the session open. Call
    /// it between turns. An active turn is refused.
    #[cfg(unix)]
    pub fn discover_native_context(
        &mut self,
        request: crate::CodexNativeDiscoveryRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<crate::CodexNativeDiscoveryEvidence, RuntimeFailure>> {
        Box::pin(async move { self.inner.discover_native_context(request, &services).await })
    }

    /// Repeats every discovery check and refuses evidence that changed, was
    /// invalidated by `skills/changed`, or came from another connection.
    ///
    /// A resumed session is another connection and needs fresh discovery.
    #[cfg(unix)]
    pub fn revalidate_native_context<'a>(
        &'a mut self,
        evidence: &'a crate::CodexNativeDiscoveryEvidence,
        deadline: swallowtail_runtime::Deadline,
        services: HostServices,
    ) -> BoxFuture<'a, Result<(), RuntimeFailure>> {
        Box::pin(async move {
            self.inner
                .revalidate_native_context(evidence, deadline, &services)
                .await
        })
    }

    /// Closes the session and joins process and working-resource cleanup.
    pub fn close(
        self,
        request: SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        Box::new(self.inner).close(request, services)
    }
}

impl InteractiveSessionHandle for CodexSignedInTrustedProjectSessionHandle {
    fn request_id(&self) -> &RequestId {
        self.inner.request_id()
    }

    fn session_id(&self) -> &RuntimeSessionId {
        self.inner.session_id()
    }

    fn provider_session_ref(&self) -> Option<&SessionRef> {
        self.inner.provider_session_ref()
    }

    fn resume_binding(&self) -> Option<&SessionResumeBinding> {
        self.inner.resume_binding()
    }

    fn reasoning_effort(&self) -> Option<SessionReasoningEffort> {
        self.inner.reasoning_effort()
    }

    fn set_reasoning_effort(
        &mut self,
        effort: ReasoningMode,
    ) -> BoxFuture<'_, Result<SessionReasoningEffort, RuntimeFailure>> {
        self.inner.set_reasoning_effort(effort)
    }

    fn start_turn<'a>(
        &'a mut self,
        request: TurnRequest,
        services: HostServices,
    ) -> BoxFuture<'a, Result<Box<dyn TurnHandle>, RuntimeFailure>> {
        self.inner.start_turn(request, services)
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        self.inner.cancellation()
    }

    fn close(
        self: Box<Self>,
        request: SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        Box::new(self.inner).close(request, services)
    }
}

/// Bound attachment identity rechecked before every turn dispatch on an
/// ordinary signed-in native Codex session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SignedInTurnGuard {
    pub(crate) fingerprint: CodexAccountFingerprint,
    pub(crate) plan: CodexAccountPlan,
}

/// Reports whether an access profile explicitly selects Codex's provider-owned
/// cached ChatGPT login without alternate credential references.
pub(crate) fn is_ordinary_signed_in_profile(profile: &AccessProfile) -> bool {
    profile.credential_mechanism() == &CredentialMechanism::InteractiveOauth
        && profile.entitlement_metering() == &EntitlementMetering::SubscriptionAllowance
        && profile.endpoint_audience().as_str() == CODEX_CHATGPT_SUBSCRIPTION_AUDIENCE
        && profile.support_authority() == SupportAuthority::ProviderSupported
        && profile.credential_reference().is_none()
}

/// Verifies first-party config/endpoint and coherent unmasked Codex-managed
/// ChatGPT auth observations before open, resume, or turn dispatch.
pub(crate) async fn verify_ordinary_signed_in_account(
    connection: &RpcConnection,
    access: &crate::session_access::CodexSessionAccess,
    expected: Option<(&CodexAccountFingerprint, Option<CodexAccountPlan>)>,
) -> Result<(VerifiedAccountObservation, AccountUpdateSnapshot), RuntimeFailure> {
    let root = access.signed_in_verification_root()?;
    let mut prior_user_digest: Option<[u8; 32]> = None;
    let mut prior_workspace_fingerprint: Option<CodexAccountFingerprint> = None;

    for attempt in 0..=MAX_ROUTING_READY_REVERIFICATIONS {
        let before = connection.account_update_snapshot();
        if let Some(refusal) = check_invalidation(before) {
            return Err(refusal_failure(&refusal));
        }

        let config_raw = connection
            .request(
                "config/read",
                json!({ "includeLayers": false, "cwd": root }),
            )
            .await
            .map_err(|_| {
                if let Some(refusal) = check_invalidation(connection.account_update_snapshot()) {
                    refusal_failure(&refusal)
                } else {
                    refusal_failure(&CodexPreflightRefusal::RpcRequestRejected {
                        stage: "config/read",
                    })
                }
            })?;
        let config = WireConfigReadResponse::from_value(&config_raw).map_err(|_| {
            refusal_failure(&CodexPreflightRefusal::MalformedResponse {
                stage: "config/read",
            })
        })?;
        if access.is_read_only_trusted_project() {
            verify_read_only_native_config(&config_raw["config"])?;
        }

        let auth_raw = connection
            .request(
                "getAuthStatus",
                json!({ "includeToken": false, "refreshToken": false }),
            )
            .await
            .map_err(|_| {
                if let Some(refusal) = check_invalidation(connection.account_update_snapshot()) {
                    refusal_failure(&refusal)
                } else {
                    refusal_failure(&CodexPreflightRefusal::RpcRequestRejected {
                        stage: "getAuthStatus",
                    })
                }
            })?;
        let auth_status = WireGetAuthStatusResponse::from_value(&auth_raw).map_err(|_| {
            refusal_failure(&CodexPreflightRefusal::MalformedResponse {
                stage: "getAuthStatus",
            })
        })?;
        // Pinned 0.179.0 masks authMethod when requiresOpenaiAuth is false or absent.
        if auth_status.requires_openai_auth != Some(true) {
            let detail = if auth_status.requires_openai_auth == Some(false) {
                "getAuthStatus reported requiresOpenaiAuth=false"
            } else {
                "getAuthStatus omitted requiresOpenaiAuth"
            };
            return Err(refusal_failure(
                &CodexPreflightRefusal::ConflictingAuthEvidence { detail },
            ));
        }

        let account_raw = connection
            .request("account/read", json!({ "refreshToken": false }))
            .await
            .map_err(|_| {
                if let Some(refusal) = check_invalidation(connection.account_update_snapshot()) {
                    refusal_failure(&refusal)
                } else if let Some(refusal) =
                    classify_decisive_auth_method_on_account_read_error(&auth_status)
                {
                    refusal_failure(&refusal)
                } else {
                    refusal_failure(&CodexPreflightRefusal::RpcRequestRejected {
                        stage: "account/read",
                    })
                }
            })?;
        let account_read = WireGetAccountResponse::from_value(&account_raw).map_err(|_| {
            refusal_failure(&CodexPreflightRefusal::MalformedResponse {
                stage: "account/read",
            })
        })?;

        let after = connection.account_update_snapshot();
        if let Some(refusal) = check_invalidation(after) {
            return Err(refusal_failure(&refusal));
        }
        if after.generation != before.generation {
            record_prior_identity(
                &account_read,
                &mut prior_user_digest,
                &mut prior_workspace_fingerprint,
            );
            if attempt < MAX_ROUTING_READY_REVERIFICATIONS {
                continue;
            }
            return Err(refusal_failure(&CodexPreflightRefusal::AccountChanged {
                detail: "account/updated workspaceRoutingReady exceeded re-verification bound",
            }));
        }

        let expected_fp = expected.map(|(fp, _)| fp);
        let observed = verify_account_preflight(expected_fp, &config, &auth_status, &account_read)
            .map_err(|refusal| refusal_failure(&refusal))?;

        if let Some(expected_user) = prior_user_digest
            && expected_user != observed.user_digest
        {
            return Err(refusal_failure(&CodexPreflightRefusal::AccountChanged {
                detail: "post-routing account/read user identity diverged from prior read",
            }));
        }
        if let Some(prior_fp) = &prior_workspace_fingerprint
            && prior_fp != &observed.fingerprint
        {
            return Err(refusal_failure(&CodexPreflightRefusal::AccountChanged {
                detail: "post-routing account/read workspace fingerprint diverged from prior read",
            }));
        }
        if let Some((_, Some(expected_plan))) = expected
            && observed.plan != expected_plan
        {
            return Err(refusal_failure(&CodexPreflightRefusal::AccountChanged {
                detail: "observed ChatGPT plan changed from the attached session",
            }));
        }

        return Ok((observed, after));
    }

    Err(refusal_failure(&CodexPreflightRefusal::AccountChanged {
        detail: "account/updated workspaceRoutingReady exceeded re-verification bound",
    }))
}

fn verify_read_only_native_config(config: &Value) -> Result<(), RuntimeFailure> {
    let features = &config["features"];
    let writable = &config["sandbox_workspace_write"];
    let reviewer = &config["approvals_reviewer"];
    if config["sandbox_mode"] == "read-only"
        && config["approval_policy"] == "never"
        && config["web_search"] == "disabled"
        && (reviewer.is_null() || reviewer == "user")
        && config["allow_login_shell"] == false
        && (config["experimental_use_unified_exec_tool"].is_null()
            || config["experimental_use_unified_exec_tool"] == false)
        && [
            "apps",
            "auto_review",
            "browser_use",
            "code_mode",
            "computer_use",
            "default_permissions",
            "desktop",
            "hooks",
            "notify",
            "orchestrator",
            "permissions",
        ]
        .iter()
        .all(|key| config[*key].is_null())
        && (writable.is_null()
            || (writable.is_object()
                && (writable["network_access"].is_null() || writable["network_access"] == false)
                && (writable["writable_roots"].is_null()
                    || writable["writable_roots"] == json!([]))))
        && [
            "hooks",
            "apps",
            "plugins",
            "remote_plugin",
            "shell_snapshot",
        ]
        .iter()
        .all(|name| features[*name] == false)
        && [
            "shell_snapshot_v2",
            "code_mode",
            "exec_permission_approvals",
            "request_permissions_tool",
        ]
        .iter()
        .all(|name| features[*name].is_null() || features[*name] == false)
        && config["mcp_servers"]
            .as_object()
            .is_some_and(|servers| servers.values().all(|server| server["enabled"] == false))
    {
        Ok(())
    } else {
        Err(failure(
            "swallowtail.codex.app_server.trusted_project_config_unsafe",
            "Codex ambient configuration does not match the required native read-only settings",
        ))
    }
}

/// Verifies that `thread/start` or `thread/resume` bound first-party OpenAI as
/// its effective `modelProvider`.
pub(crate) fn verify_signed_in_thread_provider(response: &Value) -> Result<(), RuntimeFailure> {
    if response.get("modelProvider").and_then(Value::as_str) == Some(DEFAULT_OPENAI_PROVIDER) {
        Ok(())
    } else {
        Err(refusal_failure(&CodexPreflightRefusal::ResumeDrift {
            reason: "effective modelProvider is missing or not first-party openai",
        }))
    }
}

fn check_invalidation(snapshot: AccountUpdateSnapshot) -> Option<CodexPreflightRefusal> {
    match snapshot.invalidated {
        Some(AccountUpdateInvalidation::DecodeFailed) => {
            Some(CodexPreflightRefusal::AccountUpdateDecodeFailed)
        }
        Some(AccountUpdateInvalidation::Switched(detail)) => {
            Some(CodexPreflightRefusal::AccountChanged { detail })
        }
        None => None,
    }
}

fn record_prior_identity(
    account_read: &WireGetAccountResponse,
    prior_user_digest: &mut Option<[u8; 32]>,
    prior_workspace_fingerprint: &mut Option<CodexAccountFingerprint>,
) {
    let Some(user_id) = account_read
        .user_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    else {
        return;
    };
    prior_user_digest.get_or_insert_with(|| derive_user_digest(user_id));
    if let Some(ws_id) = account_read
        .workspace_routing
        .as_ref()
        .map(|routing| routing.chatgpt_account_id.as_str())
        .filter(|id| !id.trim().is_empty())
    {
        prior_workspace_fingerprint
            .get_or_insert_with(|| CodexAccountFingerprint::derive(user_id, Some(ws_id)));
    }
}

fn refusal_failure(refusal: &CodexPreflightRefusal) -> RuntimeFailure {
    failure(refusal.diagnostic_code(), refusal.summary())
}
