//! Real RPC execution for credential-free Codex `0.179.0` account and model
//! preflight on `CodexPreparedIntegration` and `CodexAppServerDriver`.

use super::evaluate::{
    AccountUpdateInvalidation, AccountUpdateSnapshot,
    classify_decisive_auth_method_on_account_read_error, derive_user_digest,
    verify_account_preflight, verify_catalog_membership,
};
use super::wire::{
    WireConfigReadResponse, WireGetAccountResponse, WireGetAuthStatusResponse, WireModelEntry,
    WireModelListResponse,
};
use super::{
    CodexAccountFingerprint, CodexChatgptPreflightEvidence, CodexChatgptPreflightOutcome,
    CodexChatgptPreflightRequest, CodexPreflightBlocker, CodexPreflightCancellation,
    CodexPreflightRefusal,
};
use crate::app_server::{
    InitBound, MAXIMUM_MODEL_CATALOG_PAGES, cancel_connection, close_connection,
    initialize_control, scope,
};
use crate::prepared_profile::plan::{
    build_plan, descriptor, instance_with_capabilities, requirements,
};
use crate::process_close::{AppServerTask, close_budget};
use crate::rpc::{RpcConnection, failure};
use crate::{CodexAppServerDriver, CodexPreparedDriver, CodexPreparedIntegration};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;
use swallowtail_core::{
    Capability, CapabilityProfile, CapabilityRequirement, DriverRole, HarnessConfigurationPosture,
    HostServiceKind, ModelId, OperationShape, ReasoningMode, ResourceAccess,
    ResourceRepresentation,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, ControlPriority, Controlled, DeadlineObservation, HostServices,
    RequestId, ResourceLease, RuntimeFailure, WorkingResourceService, race_with_controls,
};

/// Internal trusted ChatGPT preflight gate for session open/load/resume.
///
/// Kept crate-private because MP-06 prevents proving atomic same-account
/// continuity on Codex `0.179.0`, so no public always-failing session mode is
/// exposed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TrustedChatgptGate {
    pinned_account: Option<CodexAccountFingerprint>,
    expected_effort: Option<ReasoningMode>,
}

impl TrustedChatgptGate {
    #[cfg(test)]
    pub(crate) fn new(
        pinned_account: Option<CodexAccountFingerprint>,
        expected_effort: Option<ReasoningMode>,
    ) -> Self {
        Self {
            pinned_account,
            expected_effort,
        }
    }
}

pub(crate) struct SessionPreflightContext<'a> {
    pub(crate) request_id: &'a RequestId,
    pub(crate) model: &'a ModelId,
    pub(crate) cwd: Option<&'a str>,
    pub(crate) cancellation: Option<&'a CodexPreflightCancellation>,
    pub(crate) deadline: Option<swallowtail_runtime::Deadline>,
}

/// Runs the real RPC preflight gate before `thread/start` or `thread/resume`.
///
/// Always fails closed (closing and joining the connection before returning) on
/// refusal OR when MP-06 continuity cannot be proven, ensuring zero thread or
/// prompt effects.
pub(crate) async fn enforce_session_preflight_gate(
    gate: &TrustedChatgptGate,
    ctx: SessionPreflightContext<'_>,
    connection: &Arc<RpcConnection>,
    task: AppServerTask,
    services: &HostServices,
) -> Result<(Arc<RpcConnection>, AppServerTask), RuntimeFailure> {
    let mut preflight_request =
        CodexChatgptPreflightRequest::new(ctx.request_id.clone(), ctx.model.clone());
    if let Some(effort) = &gate.expected_effort {
        preflight_request = preflight_request.with_reasoning_effort(effort.clone());
    }
    if let Some(pinned) = &gate.pinned_account {
        preflight_request = preflight_request.with_pinned_account(pinned.clone());
    }
    let budget = close_budget(services, ctx.deadline);
    let deadline_future = match ctx.deadline {
        Some(deadline) => match services.time() {
            Some(time) => Some(time.wait_until(deadline)),
            None => {
                let cleanup = close_connection(connection, task, budget).await;
                return Err(failure(
                    "swallowtail.codex.app_server.time_service_missing",
                    "Codex preflight deadline requires a time service",
                )
                .with_cleanup(cleanup));
            }
        },
        None => None,
    };
    let mut controls = PreflightControl {
        cancelled: ctx.cancellation.map(|c| c.inner().wait_requested()),
        deadline: deadline_future,
    };
    let result =
        run_preflight_on_connection(connection, &preflight_request, ctx.cwd, &mut controls).await;
    match result {
        Ok(Ok(_evidence)) => {
            let cleanup = close_connection(connection, task, budget).await;
            let blocker = CodexPreflightBlocker::UnverifiedAuthIdentityContinuity;
            Err(failure(blocker.diagnostic_code(), blocker.summary()).with_cleanup(cleanup))
        }
        Ok(Err(refusal)) => {
            let cleanup = close_connection(connection, task, budget).await;
            Err(failure(refusal.diagnostic_code(), refusal.summary()).with_cleanup(cleanup))
        }
        Err(ControlEnd::Cancelled) => {
            let cleanup = cancel_connection(
                connection,
                task,
                budget,
                "swallowtail.codex.app_server.preflight_cancel_cleanup_failed",
                "Codex app-server preflight cancellation cleanup failed",
            )
            .await;
            Err(failure(
                "swallowtail.codex.app_server.preflight_cancelled",
                "Codex app-server account and model preflight was cancelled",
            )
            .with_cleanup(cleanup))
        }
        Err(ControlEnd::TimedOut) => {
            let cleanup = cancel_connection(
                connection,
                task,
                budget,
                "swallowtail.codex.app_server.preflight_timeout_cleanup_failed",
                "Codex app-server preflight timeout cleanup failed",
            )
            .await;
            Err(failure(PREFLIGHT_TIMED_OUT.0, PREFLIGHT_TIMED_OUT.1).with_cleanup(cleanup))
        }
    }
}

/// Exact qualified Codex app-server version targeted by this preflight slice.
pub(crate) const CODEX_CHATGPT_PREFLIGHT_VERSION: &str = "0.179.0";

/// Maximum bounded re-verification restarts on same-owner
/// `account/updated(authMode=chatgpt, reason=workspaceRoutingReady)`.
const MAX_ROUTING_READY_REVERIFICATIONS: usize = 2;

const PREFLIGHT_TIMED_OUT: (&str, &str) = (
    "swallowtail.codex.app_server.preflight_timed_out",
    "Codex app-server account and model preflight timed out",
);

struct PreflightControl<'a> {
    cancelled: Option<BoxFuture<'a, ()>>,
    deadline: Option<BoxFuture<'static, DeadlineObservation>>,
}

enum ControlEnd {
    Cancelled,
    TimedOut,
}

impl PreflightControl<'_> {
    async fn run<T>(
        &mut self,
        work: impl Future<Output = Result<T, RuntimeFailure>>,
    ) -> Result<Result<T, RuntimeFailure>, ControlEnd> {
        match race_with_controls(
            work,
            self.cancelled.as_mut(),
            self.deadline.as_mut(),
            ControlPriority::ControlsFirst,
        )
        .await
        {
            Controlled::Completed(result) => Ok(result),
            Controlled::Cancelled => Err(ControlEnd::Cancelled),
            Controlled::Deadline => Err(ControlEnd::TimedOut),
        }
    }
}

/// Runs the real RPC preflight sequence on an initialized `RpcConnection`.
///
/// Executes:
/// 1. `config/read` (`includeLayers: false`, optional `cwd`)
/// 2. `getAuthStatus` (`includeToken: false`, `refreshToken: false`)
/// 3. `account/read` (`refreshToken: false`)
/// 4. `model/list` (`includeHidden: false`, bounded pagination)
///
/// Checks `RpcConnection`'s pump-maintained `AccountUpdateTracker` across the
/// sequence so interleaved `account/updated` notifications or decode failures
/// fail closed before returning.
async fn run_preflight_on_connection(
    connection: &RpcConnection,
    request: &CodexChatgptPreflightRequest,
    cwd: Option<&str>,
    controls: &mut PreflightControl<'_>,
) -> Result<Result<CodexChatgptPreflightEvidence, CodexPreflightRefusal>, ControlEnd> {
    let mut prior_user_digest: Option<[u8; 32]> = None;
    let mut prior_workspace_fingerprint: Option<CodexAccountFingerprint> = None;

    for attempt in 0..=MAX_ROUTING_READY_REVERIFICATIONS {
        let before = connection.account_update_snapshot();
        if let Some(refusal) = check_invalidation(before) {
            return Ok(Err(refusal));
        }

        let mut config_params = json!({ "includeLayers": false });
        if let Some(cwd) = cwd
            && let Some(obj) = config_params.as_object_mut()
        {
            obj.insert("cwd".to_owned(), Value::String(cwd.to_owned()));
        }
        let config_raw = match controls
            .run(connection.request("config/read", config_params))
            .await?
        {
            Ok(value) => value,
            Err(_) => {
                if let Some(refusal) = check_invalidation(connection.account_update_snapshot()) {
                    return Ok(Err(refusal));
                }
                return Ok(Err(CodexPreflightRefusal::RpcRequestRejected {
                    stage: "config/read",
                }));
            }
        };
        let config = match WireConfigReadResponse::from_value(&config_raw) {
            Ok(config) => config,
            Err(_) => {
                return Ok(Err(CodexPreflightRefusal::MalformedResponse {
                    stage: "config/read",
                }));
            }
        };

        let auth_raw = match controls
            .run(connection.request(
                "getAuthStatus",
                json!({ "includeToken": false, "refreshToken": false }),
            ))
            .await?
        {
            Ok(value) => value,
            Err(_) => {
                if let Some(refusal) = check_invalidation(connection.account_update_snapshot()) {
                    return Ok(Err(refusal));
                }
                return Ok(Err(CodexPreflightRefusal::RpcRequestRejected {
                    stage: "getAuthStatus",
                }));
            }
        };
        let auth_status = match WireGetAuthStatusResponse::from_value(&auth_raw) {
            Ok(status) => status,
            Err(_) => {
                return Ok(Err(CodexPreflightRefusal::MalformedResponse {
                    stage: "getAuthStatus",
                }));
            }
        };

        let account_raw = match controls
            .run(connection.request("account/read", json!({ "refreshToken": false })))
            .await?
        {
            Ok(value) => value,
            Err(_) => {
                if let Some(refusal) = check_invalidation(connection.account_update_snapshot()) {
                    return Ok(Err(refusal));
                }
                if let Some(refusal) =
                    classify_decisive_auth_method_on_account_read_error(&auth_status)
                {
                    return Ok(Err(refusal));
                }
                return Ok(Err(CodexPreflightRefusal::RpcRequestRejected {
                    stage: "account/read",
                }));
            }
        };
        let account_read = match WireGetAccountResponse::from_value(&account_raw) {
            Ok(account) => account,
            Err(_) => {
                return Ok(Err(CodexPreflightRefusal::MalformedResponse {
                    stage: "account/read",
                }));
            }
        };

        let after_account = connection.account_update_snapshot();
        if let Some(refusal) = check_invalidation(after_account) {
            return Ok(Err(refusal));
        }
        if after_account.generation != before.generation {
            // Only same-owner `workspaceRoutingReady` advances generation
            // without setting `invalidated`. Record any non-PII identity from
            // this pass and restart within the bound.
            record_prior_identity(
                &account_read,
                &mut prior_user_digest,
                &mut prior_workspace_fingerprint,
            );
            if attempt < MAX_ROUTING_READY_REVERIFICATIONS {
                continue;
            }
            return Ok(Err(CodexPreflightRefusal::AccountChanged {
                detail: "account/updated workspaceRoutingReady exceeded re-verification bound",
            }));
        }

        let account = match verify_account_preflight(
            request.pinned_account(),
            &config,
            &auth_status,
            &account_read,
        ) {
            Ok(account) => account,
            Err(refusal) => return Ok(Err(refusal)),
        };

        if let Some(expected_user) = prior_user_digest
            && expected_user != account.user_digest
        {
            return Ok(Err(CodexPreflightRefusal::AccountChanged {
                detail: "post-routing account/read user identity diverged from prior read",
            }));
        }
        if let Some(expected_fp) = &prior_workspace_fingerprint
            && expected_fp != &account.fingerprint
        {
            return Ok(Err(CodexPreflightRefusal::AccountChanged {
                detail: "post-routing account/read workspace fingerprint diverged from prior read",
            }));
        }

        let entries = match read_catalog_entries(connection, controls).await? {
            Ok(entries) => entries,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let after_catalog = connection.account_update_snapshot();
        if let Some(refusal) = check_invalidation(after_catalog) {
            return Ok(Err(refusal));
        }
        if after_catalog.generation != before.generation {
            prior_user_digest.get_or_insert(account.user_digest);
            if account.fingerprint.has_workspace_binding() {
                prior_workspace_fingerprint.get_or_insert(account.fingerprint);
            }
            if attempt < MAX_ROUTING_READY_REVERIFICATIONS {
                continue;
            }
            return Ok(Err(CodexPreflightRefusal::AccountChanged {
                detail: "account/updated workspaceRoutingReady exceeded re-verification bound",
            }));
        }

        let catalog = match verify_catalog_membership(
            request.model_id(),
            request.reasoning_effort(),
            &entries,
        ) {
            Ok(catalog) => catalog,
            Err(refusal) => return Ok(Err(refusal)),
        };

        return Ok(Ok(CodexChatgptPreflightEvidence::new(
            account.fingerprint,
            account.plan,
            account.effective_provider,
            catalog,
        )));
    }

    Ok(Err(CodexPreflightRefusal::AccountChanged {
        detail: "account/updated workspaceRoutingReady exceeded re-verification bound",
    }))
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

async fn read_catalog_entries(
    connection: &RpcConnection,
    controls: &mut PreflightControl<'_>,
) -> Result<Result<Vec<WireModelEntry>, CodexPreflightRefusal>, ControlEnd> {
    let mut entries = Vec::new();
    let mut cursor: Option<String> = None;
    let mut issued = BTreeSet::new();
    for _ in 0..MAXIMUM_MODEL_CATALOG_PAGES {
        let response = match controls
            .run(connection.request(
                "model/list",
                json!({ "cursor": cursor, "includeHidden": false }),
            ))
            .await?
        {
            Ok(value) => value,
            Err(_) => {
                if let Some(refusal) = check_invalidation(connection.account_update_snapshot()) {
                    return Ok(Err(refusal));
                }
                return Ok(Err(CodexPreflightRefusal::RpcRequestRejected {
                    stage: "model/list",
                }));
            }
        };
        let page = match WireModelListResponse::from_value(&response) {
            Ok(page) => page,
            Err(_) => {
                return Ok(Err(CodexPreflightRefusal::MalformedResponse {
                    stage: "model/list",
                }));
            }
        };
        entries.extend(page.data);
        let Some(next) = page.next_cursor else {
            return Ok(Ok(entries));
        };
        if !issued.insert(next.clone()) {
            return Ok(Err(CodexPreflightRefusal::MalformedResponse {
                stage: "model/list",
            }));
        }
        cursor = Some(next);
    }
    Ok(Err(CodexPreflightRefusal::MalformedResponse {
        stage: "model/list",
    }))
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

impl CodexAppServerDriver {
    /// Runs a credential-free ChatGPT account and model preflight against the
    /// exact qualified `0.179.0` local app-server, closing and joining the
    /// connection before returning.
    pub(crate) async fn run_chatgpt_model_preflight(
        &self,
        plan: &swallowtail_core::PreflightPlan,
        request: &CodexChatgptPreflightRequest,
        services: &HostServices,
    ) -> Result<CodexChatgptPreflightOutcome, RuntimeFailure> {
        let behavior = self.validate_plan(plan)?;
        validate_exact_preflight_version(plan)?;

        let deadline_future = request
            .deadline()
            .map(|deadline| {
                services
                    .time()
                    .ok_or_else(|| {
                        failure(
                            "swallowtail.codex.app_server.time_service_missing",
                            "Codex preflight deadline requires a time service",
                        )
                    })
                    .map(|time| time.wait_until(deadline))
            })
            .transpose()?;

        let scope = scope("preflight", request.request_id());
        let lease: Option<(Arc<dyn WorkingResourceService>, ResourceLease)> =
            if let Some(working_resource) = request.working_resource() {
                let resource_service = services.working_resource().cloned().ok_or_else(|| {
                failure(
                    "swallowtail.codex.app_server.working_resource_service_missing",
                    "Codex preflight with a working resource requires a working-resource service",
                )
            })?;
                let lease = resource_service
                    .resolve(
                        scope.clone(),
                        working_resource.clone(),
                        ResourceAccess::Read,
                        ResourceRepresentation::Filesystem,
                    )
                    .await?;
                Some((resource_service, lease))
            } else {
                None
            };

        let cwd = lease
            .as_ref()
            .and_then(|(_, resolved)| resolved.filesystem())
            .map(|fs| fs.as_driver_value().to_owned());

        let started = self
            .start_connection(
                plan,
                behavior,
                scope,
                request.working_resource().cloned(),
                services,
                InitBound {
                    experimental_api: true,
                    cancellation: request
                        .cancellation()
                        .map(CodexPreflightCancellation::inner),
                    deadline: request.deadline(),
                    timed_out: PREFLIGHT_TIMED_OUT,
                },
            )
            .await;

        let (connection, task) = match started {
            Ok(pair) => pair,
            Err(error) => {
                let lease_cleanup = release_lease(lease).await;
                let existing_cleanup = error.cleanup().cloned();
                let error = match initialize_control(&error) {
                    Some(crate::app_server::InitControl::Cancelled) => {
                        let base = failure(
                            "swallowtail.codex.app_server.preflight_cancelled",
                            "Codex app-server account and model preflight was cancelled",
                        );
                        attach_cleanup(base, existing_cleanup)
                    }
                    Some(crate::app_server::InitControl::TimedOut) => {
                        let base = failure(PREFLIGHT_TIMED_OUT.0, PREFLIGHT_TIMED_OUT.1);
                        attach_cleanup(base, existing_cleanup)
                    }
                    None => error,
                };
                return Err(merge_failure_cleanup(error, lease_cleanup));
            }
        };

        let mut controls = PreflightControl {
            cancelled: request.cancellation().map(|c| c.inner().wait_requested()),
            deadline: deadline_future,
        };

        let result =
            run_preflight_on_connection(&connection, request, cwd.as_deref(), &mut controls).await;

        let budget = close_budget(services, request.deadline());
        match result {
            Ok(Ok(evidence)) => {
                let process_cleanup = close_connection(&connection, task, budget).await;
                let cleanup = process_cleanup.merge(release_lease(lease).await);
                Ok(CodexChatgptPreflightOutcome::Unverified {
                    evidence,
                    blocker: CodexPreflightBlocker::UnverifiedAuthIdentityContinuity,
                    cleanup,
                })
            }
            Ok(Err(reason)) => {
                let process_cleanup = close_connection(&connection, task, budget).await;
                let cleanup = process_cleanup.merge(release_lease(lease).await);
                Ok(CodexChatgptPreflightOutcome::Refused { reason, cleanup })
            }
            Err(ControlEnd::Cancelled) => {
                let process_cleanup = cancel_connection(
                    &connection,
                    task,
                    budget,
                    "swallowtail.codex.app_server.preflight_cancel_cleanup_failed",
                    "Codex app-server preflight cancellation cleanup failed",
                )
                .await;
                let cleanup = process_cleanup.merge(release_lease(lease).await);
                Err(failure(
                    "swallowtail.codex.app_server.preflight_cancelled",
                    "Codex app-server account and model preflight was cancelled",
                )
                .with_cleanup(cleanup))
            }
            Err(ControlEnd::TimedOut) => {
                let process_cleanup = cancel_connection(
                    &connection,
                    task,
                    budget,
                    "swallowtail.codex.app_server.preflight_timeout_cleanup_failed",
                    "Codex app-server preflight timeout cleanup failed",
                )
                .await;
                let cleanup = process_cleanup.merge(release_lease(lease).await);
                Err(failure(PREFLIGHT_TIMED_OUT.0, PREFLIGHT_TIMED_OUT.1).with_cleanup(cleanup))
            }
        }
    }
}

impl CodexPreparedIntegration {
    /// Runs a credential-free ChatGPT account and model preflight against the
    /// exact qualified `0.179.0` local `codex.app-server`.
    ///
    /// Executes `config/read`, `getAuthStatus(includeToken=false, refreshToken=false)`,
    /// `account/read(refreshToken=false)`, and `model/list(includeHidden=false)`
    /// without requesting secrets, persisting raw identifiers, or starting any
    /// thread or turn. Because Codex `0.179.0` lacks a shared auth generation
    /// across `getAuthStatus` and `account/read` (MP-06), passing checks return
    /// [`CodexChatgptPreflightOutcome::Unverified`] with truthful non-PII
    /// evidence and joined cleanup.
    pub fn preflight_chatgpt_model(
        &self,
        request: CodexChatgptPreflightRequest,
        services: HostServices,
    ) -> BoxFuture<'static, Result<CodexChatgptPreflightOutcome, RuntimeFailure>> {
        let prepared = self.clone();
        Box::pin(async move {
            if prepared.driver() != CodexPreparedDriver::AppServer {
                return Err(failure(
                    "swallowtail.codex.app_server.preflight_driver_unsupported",
                    "Codex ChatGPT account preflight requires the app-server driver",
                ));
            }
            if prepared.observation().version().version().as_str()
                != CODEX_CHATGPT_PREFLIGHT_VERSION
            {
                return Err(failure(
                    "swallowtail.codex.app_server.preflight_version_unsupported",
                    "Codex ChatGPT account preflight requires exact qualified app-server version 0.179.0",
                ));
            }
            let plan = build_preflight_plan(&prepared, &request)?;
            let driver = CodexAppServerDriver::new(prepared.environment().clone());
            driver
                .run_chatgpt_model_preflight(&plan, &request, &services)
                .await
        })
    }
}

pub(crate) fn validate_exact_preflight_version(
    plan: &swallowtail_core::PreflightPlan,
) -> Result<(), RuntimeFailure> {
    let binding = crate::cli_version::bound_codex_cli_version(plan).ok_or_else(|| {
        failure(
            "swallowtail.codex.app_server.version_missing",
            "Codex plan is missing its exact executable version",
        )
    })?;
    if binding.version().as_str() != CODEX_CHATGPT_PREFLIGHT_VERSION {
        return Err(failure(
            "swallowtail.codex.app_server.preflight_version_unsupported",
            "Codex ChatGPT account preflight requires exact qualified app-server version 0.179.0",
        ));
    }
    Ok(())
}

fn build_preflight_plan(
    prepared: &CodexPreparedIntegration,
    request: &CodexChatgptPreflightRequest,
) -> Result<swallowtail_core::PreflightPlan, RuntimeFailure> {
    let capability = CapabilityRequirement::new(Capability::ModelCatalog, []);
    let capabilities = CapabilityProfile::new([capability.clone()]);
    let instance = instance_with_capabilities(prepared, capabilities);
    let mut host_services = vec![HostServiceKind::Task, HostServiceKind::Process];
    if request.deadline().is_some() {
        host_services.push(HostServiceKind::Time);
    }
    if request.working_resource().is_some() {
        host_services.push(HostServiceKind::WorkingResource);
    }
    let reqs = requirements(
        prepared,
        OperationShape::InteractiveSession,
        DriverRole::ModelCatalog,
        host_services,
        [capability],
    )
    .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient);
    build_plan(prepared, &descriptor(prepared), &instance, None, &reqs).map_err(|_| {
        failure(
            "swallowtail.codex.app_server.preflight_plan_invalid",
            "Codex ChatGPT account preflight plan failed validation",
        )
    })
}

async fn release_lease(
    lease: Option<(Arc<dyn WorkingResourceService>, ResourceLease)>,
) -> CleanupOutcome {
    let Some((service, lease)) = lease else {
        return CleanupOutcome::NotApplicable;
    };
    service.release(lease).await
}

fn attach_cleanup(error: RuntimeFailure, cleanup: Option<CleanupOutcome>) -> RuntimeFailure {
    match cleanup {
        Some(cleanup) => error.with_cleanup(cleanup),
        None => error,
    }
}

fn merge_failure_cleanup(error: RuntimeFailure, extra: CleanupOutcome) -> RuntimeFailure {
    let merged = match error.cleanup() {
        Some(existing) => existing.clone().merge(extra),
        None => extra,
    };
    error.with_cleanup(merged)
}
