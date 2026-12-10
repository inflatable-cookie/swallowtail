//! Persistent-session driver for the source-tagged Pi SDK Node sidecar.
//!
//! The driver owns no launch argv: the application-approved launch recipe
//! (host-local interpreted Node plus the sidecar entry point) comes from the
//! bound instance target, and application-provisioned paths arrive through
//! the approved environment. New, load, and resume stay distinct: a fresh
//! session returns its initial durable binding, load attaches with bounded
//! typed replay before readiness, and resume attaches without replay.

use self::guardian::CleanupGuardian;
use self::session::{ActiveSlot, PiSdkSidecarSessionHandle};
use self::validation::validate_open;
use crate::failure::failure;
use crate::sidecar::connection::SidecarConnection;
use std::sync::atomic::AtomicU32;
use std::sync::{Arc, Mutex};
use swallowtail_core::PreflightPlan;
use swallowtail_runtime::{
    BoxFuture, EnvironmentRef, ExecutableRef, HostServices, InteractiveSessionDriver,
    InteractiveSessionHandle, LoadSessionRequest, LoadedSession, OpenSessionRequest,
    ProcessRequest, ResourceAccess, ResourceRepresentation, ResumeSessionRequest, RuntimeFailure,
    RuntimeSessionId, ScopeId, SessionResumeBinding, WorkingResourceRef,
    validate_session_resource_lease,
};

mod catalogue;
mod continuity;
mod descriptor;
mod guardian;
mod handle;
mod input;
mod session;
mod startup;
mod validation;

pub(super) const SIDECAR_DRIVER_ID: &str = "swallowtail.pi.sdk-sidecar";

/// Low-level driver for persistent Pi SDK sidecar sessions.
pub struct PiSdkSidecarDriver {
    environment: EnvironmentRef,
    credential: swallowtail_core::CredentialRef,
}

impl PiSdkSidecarDriver {
    /// Binds the host-private environment and delegated harness credential.
    #[must_use]
    pub const fn new(
        environment: EnvironmentRef,
        credential: swallowtail_core::CredentialRef,
    ) -> Self {
        Self {
            environment,
            credential,
        }
    }
}

/// One spawned, verified sidecar attachment before readiness.
pub(super) struct PendingSession {
    pub(super) request_id: swallowtail_runtime::RequestId,
    pub(super) connection: Arc<SidecarConnection>,
    pub(super) services: HostServices,
    guardian: CleanupGuardian,
    pub(super) leased_cwd: String,
}

impl PendingSession {
    /// Closes and joins the sidecar, then releases the resource and
    /// credential leases in contract order. Used when readiness fails.
    pub(in crate::sidecar::driver) async fn abort(self) -> swallowtail_runtime::CleanupOutcome {
        self.guardian.finish().await
    }

    /// Builds the ready session handle, aborting the pending attachment when the
    /// derived runtime session id is rejected so no process, pump task or lease
    /// outlives the failed open.
    pub(in crate::sidecar::driver) async fn into_handle(
        mut self,
        plan: &PreflightPlan,
        binding: SessionResumeBinding,
        reasoning_mode: Option<swallowtail_core::ReasoningMode>,
    ) -> Result<PiSdkSidecarSessionHandle, RuntimeFailure> {
        let runtime_id =
            match RuntimeSessionId::new(format!("pi-sdk-sidecar:{}", self.request_id.as_str())) {
                Ok(runtime_id) => runtime_id,
                Err(_) => {
                    let cleanup = self.abort().await;
                    return Err(with_cleanup(
                        failure(
                            "swallowtail.pi.sdk-sidecar.runtime_session_id_invalid",
                            "Pi SDK sidecar runtime session id was invalid",
                        ),
                        cleanup,
                    ));
                }
            };
        let active: ActiveSlot = Arc::new(Mutex::new(None));
        self.guardian.owned.active = Some(Arc::clone(&active));
        self.guardian.owned.native_close = true;
        Ok(PiSdkSidecarSessionHandle {
            request_id: self.request_id.clone(),
            runtime_id,
            execution_host_id: plan.execution_host_id().clone(),
            binding,
            connection: Arc::clone(&self.connection),
            cancellation: handle::SessionCancellation::new(
                Arc::clone(&self.connection),
                Arc::clone(&active),
            ),
            guardian: self.guardian,
            active,
            completed_prompts: Arc::new(AtomicU32::new(0)),
            image_attachments: plan
                .requirements()
                .capabilities()
                .any(|required| required.capability() == swallowtail_core::Capability::Attachments),
            reasoning_mode,
        })
    }
}

impl InteractiveSessionDriver for PiSdkSidecarDriver {
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    fn open_session(
        &self,
        plan: PreflightPlan,
        request: OpenSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async move {
            validate_open(&plan, &request, &services, &self.credential)?;
            if request.deadline().is_some_and(|deadline| {
                services
                    .time()
                    .expect("validated sidecar time service")
                    .now()
                    >= deadline.instant()
            }) {
                return Err(failure(
                    "swallowtail.pi.sdk-sidecar.open_deadline_elapsed",
                    "Pi SDK sidecar session deadline elapsed before startup",
                ));
            }
            let deadline = request.deadline();
            let pending = self
                .spawn_session(
                    &plan,
                    request.request_id().clone(),
                    request
                        .working_resource()
                        .expect("validated sidecar working resource")
                        .clone(),
                    request.access_policy(),
                    "session",
                    deadline,
                    "swallowtail.pi.sdk-sidecar.open_deadline_elapsed",
                    services,
                )
                .await?;
            let session_ref = match crate::driver::run_before_deadline(
                startup::bootstrap(
                    &pending.connection,
                    &plan,
                    &pending.leased_cwd,
                    request.options(),
                ),
                deadline,
                &pending.services,
                "swallowtail.pi.sdk-sidecar.open_deadline_elapsed",
                "Pi SDK sidecar session deadline elapsed during bootstrap",
            )
            .await
            {
                Ok(session_ref) => session_ref,
                Err(error) => {
                    let cleanup = pending.abort().await;
                    return Err(with_cleanup(error, cleanup));
                }
            };
            if let Err(error) = crate::driver::run_before_deadline(
                startup::check_state(
                    &pending.connection,
                    &plan,
                    &pending.leased_cwd,
                    request.options(),
                    Some(&session_ref),
                ),
                deadline,
                &pending.services,
                "swallowtail.pi.sdk-sidecar.open_deadline_elapsed",
                "Pi SDK sidecar session deadline elapsed during startup verification",
            )
            .await
            {
                let cleanup = pending.abort().await;
                return Err(with_cleanup(error, cleanup));
            }
            let binding = match session_binding(
                &plan,
                &session_ref,
                request
                    .working_resource()
                    .expect("validated sidecar working resource"),
                request.access_policy(),
            ) {
                Ok(binding) => binding,
                Err(error) => {
                    let cleanup = pending.abort().await;
                    return Err(with_cleanup(error, cleanup));
                }
            };
            let handle = pending
                .into_handle(&plan, binding, request.options().reasoning_mode().cloned())
                .await?;
            Ok(Box::new(handle) as Box<dyn InteractiveSessionHandle>)
        })
    }

    fn load_session(
        &self,
        plan: PreflightPlan,
        request: LoadSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<LoadedSession, RuntimeFailure>> {
        Box::pin(async move {
            let Some(working_resource) = request.working_resource().cloned() else {
                return Err(crate::sidecar::failure::unsupported(
                    "resource-free session load",
                ));
            };
            let attachment = continuity::AttachmentRequest {
                request_id: request.request_id().clone(),
                binding: request.resume_binding().clone(),
                working_resource,
                deadline: request.deadline(),
                plan_agreement: request.plan_agreement().clone(),
                options: request.options().clone(),
            };
            let attached = self.attach(plan, attachment, services, true).await?;
            Ok(LoadedSession::new(attached.replay, attached.handle))
        })
    }

    fn resume_session(
        &self,
        plan: PreflightPlan,
        request: ResumeSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async move {
            let attachment = continuity::AttachmentRequest {
                request_id: request.request_id().clone(),
                binding: request.resume_binding().clone(),
                working_resource: request.working_resource().clone(),
                deadline: request.deadline(),
                plan_agreement: request.plan_agreement().clone(),
                options: request.options().clone(),
            };
            let attached = self.attach(plan, attachment, services, false).await?;
            Ok(attached.handle)
        })
    }
}

impl PiSdkSidecarDriver {
    /// Acquires the credential and resource leases, spawns the sidecar
    /// process, and starts the protocol pump, releasing leases in order on
    /// any failure.
    #[allow(
        clippy::too_many_arguments,
        reason = "internal step that threads independent per-operation state; a parameter struct would only rename the arguments"
    )]
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(super) async fn spawn_session(
        &self,
        plan: &PreflightPlan,
        request_id: swallowtail_runtime::RequestId,
        working_resource: WorkingResourceRef,
        access_policy: &swallowtail_core::SessionAccessPolicy,
        kind: &str,
        deadline: Option<swallowtail_runtime::Deadline>,
        deadline_code: &'static str,
        services: HostServices,
    ) -> Result<PendingSession, RuntimeFailure> {
        let wire = super::selection::plan_wire(plan)?;
        let scope = ScopeId::new(format!("pi-sdk-sidecar:{kind}:{}", request_id.as_str()))
            .map_err(|_| {
                failure(
                    "swallowtail.pi.sdk-sidecar.scope_invalid",
                    "Pi SDK sidecar scope was invalid",
                )
            })?;
        let mut guardian = CleanupGuardian::arm(&services, scope.clone())?;
        let start: Result<_, RuntimeFailure> = async {
            guardian
                .acquire_credential(&self.credential, plan.endpoint_audience())
                .await?;
            let resource_service = services
                .working_resource()
                .expect("validated sidecar working-resource service");
            let resource = resource_service
                .resolve(
                    scope.clone(),
                    working_resource.clone(),
                    ResourceAccess::Read,
                    ResourceRepresentation::Filesystem,
                )
                .await?;
            guardian.owned.resource = Some(resource);
            let resource = guardian.owned.resource.as_ref().expect("recorded resource");
            validate_session_resource_lease(&scope, access_policy, &working_resource, resource)?;
            let leased_cwd = resource
                .filesystem()
                .expect("validated sidecar filesystem lease exposes a root")
                .as_driver_value()
                .to_owned();
            let process_request = ProcessRequest::new(ExecutableRef::from_instance_target(
                plan.instance_target_ref(),
            ))
            .with_environment([self.environment.clone()])
            .with_working_resource(working_resource);
            let connection = guardian
                .launch(
                    process_request,
                    wire,
                    deadline,
                    deadline_code,
                    "Pi SDK sidecar deadline elapsed during process start",
                )
                .await?;
            Ok((connection, leased_cwd))
        }
        .await;
        let (connection, leased_cwd) = match start {
            Ok(started) => started,
            Err(error) => {
                let cleanup = guardian.finish().await;
                return Err(with_cleanup(error, cleanup));
            }
        };
        Ok(PendingSession {
            request_id,
            connection,
            guardian,
            services,
            leased_cwd,
        })
    }
}

// RuntimeFailure has one diagnostic, so retain cleanup severity, code and
// safe message alongside the original diagnostic until it has typed cleanup.
fn with_cleanup(
    error: RuntimeFailure,
    cleanup: swallowtail_runtime::CleanupOutcome,
) -> RuntimeFailure {
    let (severity, diagnostic) = match cleanup {
        swallowtail_runtime::CleanupOutcome::Degraded(diagnostic) => ("degraded", diagnostic),
        swallowtail_runtime::CleanupOutcome::Failed(diagnostic) => ("failed", diagnostic),
        swallowtail_runtime::CleanupOutcome::Clean
        | swallowtail_runtime::CleanupOutcome::NotApplicable => return error,
    };
    let primary = error.diagnostic();
    let combined = swallowtail_core::SafeDiagnostic::new(
        primary.code(),
        format!(
            "{}; cleanup {severity} ({}): {}",
            primary.message(),
            diagnostic.code(),
            diagnostic.message()
        ),
    )
    .with_failure_classification(primary.failure_classification());
    let mut result = RuntimeFailure::new(combined);
    if let Some(reference) = error.provider_session_ref() {
        result = result.with_provider_session_ref(reference.clone());
    }
    result
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(super) fn session_binding(
    plan: &PreflightPlan,
    session_ref: &str,
    working_resource: &WorkingResourceRef,
    access_policy: &swallowtail_core::SessionAccessPolicy,
) -> Result<SessionResumeBinding, RuntimeFailure> {
    let provider_ref = swallowtail_core::SessionRef::new(session_ref).map_err(|_| {
        failure(
            "swallowtail.pi.sdk-sidecar.session_reference_invalid",
            "Pi SDK sidecar returned an invalid provider session reference",
        )
    })?;
    Ok(SessionResumeBinding::new(
        provider_ref,
        plan.instance_id().clone(),
        plan.execution_host_id().clone(),
        plan.model_route_id()
            .expect("validated sidecar model route")
            .clone(),
        plan.model_id().expect("validated sidecar model").clone(),
        working_resource.clone(),
        access_policy.clone(),
    ))
}

pub use descriptor::{pi_sdk_sidecar_descriptor, pi_sdk_sidecar_descriptor_for_wire};
