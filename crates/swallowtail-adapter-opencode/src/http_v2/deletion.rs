use super::sessions::{Session, session_path};
use super::{Attachment, Data, Read, ReadControl, binding_mismatch, delete, get, malformed};
use crate::access::AccessLeases;
use crate::driver::{OnInterrupt, race_controls};
use crate::failure::failure;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use swallowtail_core::{
    ProviderSessionAffectedScope, ProviderSessionDeletionStrength, ProviderSessionManagementAction,
    ProviderSessionManagementEffect, ResourceAccess, SafeDiagnostic, SessionAccessPolicy,
};
use swallowtail_runtime::{
    CleanupOutcome, DeleteProviderSessionRequest, HostServices, ImmediateCancellation,
    ProviderSessionManagementAgreement, ProviderSessionManagementOutcome,
    ProviderSessionManagementPlan, RuntimeFailure, ScopeId,
    validate_provider_session_management_request,
};
use swallowtail_transport_http::{HttpResponse, HttpTransport};

impl Attachment {
    pub(crate) async fn delete_session(
        &self,
        plan: &ProviderSessionManagementPlan,
        request: &DeleteProviderSessionRequest,
        services: &HostServices,
    ) -> Result<ProviderSessionManagementOutcome, RuntimeFailure> {
        let agreement = request.agreement();
        validate_provider_session_management_request(plan, agreement, services)?;
        let action = ProviderSessionManagementAction::Delete(
            ProviderSessionDeletionStrength::ProviderDataDeleted,
        );
        if agreement.action() != action {
            return Err(failure(
                "swallowtail.opencode.v2.lifecycle.deletion_strength_mismatch",
                "OpenCode v2 management plan requests a different deletion strength",
            ));
        }
        if agreement.affected_scope() != ProviderSessionAffectedScope::ProviderDefinedDescendants {
            return Err(failure(
                "swallowtail.opencode.v2.lifecycle.affected_scope_mismatch",
                "OpenCode v2 management plan requests a different affected scope",
            ));
        }
        let version = self.check_binding(plan.preflight(), services)?;
        let cancellation = request.cancellation();
        if cancelled_or_expired(agreement, cancellation, services)? {
            return Ok(outcome(
                agreement,
                ProviderSessionManagementEffect::failed_before_effect(action),
            ));
        }
        let resource = agreement
            .binding()
            .working_resource()
            .ok_or_else(binding_mismatch)?;
        let scope = ScopeId::new(format!(
            "opencode-v2.delete.{}",
            request.request_id().as_str()
        ))
        .map_err(|_| binding_mismatch())?;
        let policy = SessionAccessPolicy::ambient_harness(ResourceAccess::Read);
        let mut access = AccessLeases::acquire(
            plan.preflight(),
            scope.clone(),
            services,
            Some((resource, &policy)),
        )
        .await?;

        let matched = self.matches_endpoint(&access.endpoint)
            && access
                .resource
                .as_ref()
                .is_some_and(|lease| lease.scope() == &scope);
        let result = async {
            if !matched {
                return Err(binding_mismatch());
            }
            if cancelled_or_expired(agreement, cancellation, services)? {
                return Ok(outcome(
                    agreement,
                    ProviderSessionManagementEffect::failed_before_effect(action),
                ));
            }
            let read = Read {
                endpoint: &access.endpoint,
                auth: None,
                directory: access.directory.as_deref(),
                scope: scope.clone(),
                services,
                control: ReadControl {
                    cancellation: Some(cancellation),
                    deadline: agreement.deadline(),
                },
            };
            match read.verify_version(version).await {
                Ok(()) => {}
                Err(_) if cancelled_or_expired(agreement, cancellation, services)? => {
                    return Ok(outcome(
                        agreement,
                        ProviderSessionManagementEffect::failed_before_effect(action),
                    ));
                }
                Err(error) => return Err(error),
            }
            let session_ref = agreement.binding().provider_session_ref();
            let path = session_path(session_ref)?;
            let lookup_response = match read.execute_raw(get(path.as_str())).await {
                Ok(response) => response,
                Err(_) if cancelled_or_expired(agreement, cancellation, services)? => {
                    return Ok(outcome(
                        agreement,
                        ProviderSessionManagementEffect::failed_before_effect(action),
                    ));
                }
                Err(error) => return Err(error),
            };
            if lookup_response.status == 404 {
                return Ok(outcome(
                    agreement,
                    ProviderSessionManagementEffect::failed_before_effect(action),
                )
                .with_diagnostic(SafeDiagnostic::new(
                    "swallowtail.opencode.v2.lifecycle.delete_rejected",
                    "OpenCode v2 session was absent before deletion",
                )));
            }
            if lookup_response.status != 200 {
                return Err(failure(
                    "swallowtail.opencode.v2.lifecycle.lookup_failed",
                    "OpenCode v2 session lookup failed before deletion",
                ));
            }
            let Data { data }: Data<Session> =
                serde_json::from_slice(&lookup_response.body).map_err(|_| malformed())?;
            data.location.check(read.directory()?)?;
            if data.id != session_ref.as_provider_value() {
                return Err(binding_mismatch());
            }
            let active = match read.active().await {
                Ok(active) => active,
                Err(_) if cancelled_or_expired(agreement, cancellation, services)? => {
                    return Ok(outcome(
                        agreement,
                        ProviderSessionManagementEffect::failed_before_effect(action),
                    ));
                }
                Err(error) => return Err(error),
            };
            if active.contains_key(session_ref.as_provider_value()) {
                return Ok(outcome(
                    agreement,
                    ProviderSessionManagementEffect::failed_before_effect(action),
                )
                .with_diagnostic(SafeDiagnostic::new(
                    "swallowtail.opencode.v2.lifecycle.delete_active_session",
                    "OpenCode v2 refused to delete an active session",
                )));
            }
            if cancelled_or_expired(agreement, cancellation, services)? {
                return Ok(outcome(
                    agreement,
                    ProviderSessionManagementEffect::failed_before_effect(action),
                ));
            }

            let transport_cancelled = Arc::new(AtomicBool::new(false));
            let request_cancelled = Arc::clone(&transport_cancelled);
            let (response, interrupted) = wait_after_dispatch(
                async {
                    HttpTransport::new()
                        .execute(
                            scope.clone(),
                            &access.endpoint,
                            delete(path),
                            services,
                            request_cancelled,
                        )
                        .await
                        .map_err(crate::transport::transport_failure)
                },
                agreement,
                cancellation,
                services,
                transport_cancelled,
            )
            .await?;
            if interrupted {
                return Ok(outcome(
                    agreement,
                    ProviderSessionManagementEffect::unconfirmed_after_effect(action),
                ));
            }
            Ok(match response {
                Ok(response) if response.status == 204 && response.body.is_empty() => outcome(
                    agreement,
                    ProviderSessionManagementEffect::applied(
                        action,
                        ProviderSessionAffectedScope::ProviderDefinedDescendants,
                    ),
                ),
                Ok(response) if (400..500).contains(&response.status) => outcome(
                    agreement,
                    ProviderSessionManagementEffect::failed_before_effect(action),
                )
                .with_diagnostic(SafeDiagnostic::new(
                    "swallowtail.opencode.v2.lifecycle.delete_rejected",
                    "OpenCode v2 rejected session deletion before applying it",
                )),
                Ok(_) => outcome(
                    agreement,
                    ProviderSessionManagementEffect::unconfirmed_after_effect(action),
                )
                .with_diagnostic(SafeDiagnostic::new(
                    "swallowtail.opencode.v2.lifecycle.delete_unconfirmed",
                    "OpenCode v2 deletion response did not confirm HTTP 204",
                )),
                Err(error) => outcome(
                    agreement,
                    ProviderSessionManagementEffect::unconfirmed_after_effect(action),
                )
                .with_diagnostic(error.diagnostic().clone()),
            })
        }
        .await;

        let cleanup = access.release(services).await;
        match result {
            Ok(result) => Ok(with_cleanup(result, cleanup)),
            Err(error) => {
                let _ = cleanup;
                Err(error)
            }
        }
    }
}

fn cancelled_or_expired(
    agreement: &ProviderSessionManagementAgreement,
    cancellation: &ImmediateCancellation,
    services: &HostServices,
) -> Result<bool, RuntimeFailure> {
    if cancellation.is_requested() {
        return Ok(true);
    }
    let Some(deadline) = agreement.deadline() else {
        return Ok(false);
    };
    let time = services.time().ok_or_else(|| {
        failure(
            "swallowtail.opencode.v2.lifecycle.time_service_missing",
            "Deadline-bound OpenCode v2 deletion requires a time service",
        )
    })?;
    Ok(time.now() >= deadline.instant())
}

async fn wait_after_dispatch<F>(
    work: F,
    agreement: &ProviderSessionManagementAgreement,
    cancellation: &ImmediateCancellation,
    services: &HostServices,
    transport_cancelled: Arc<AtomicBool>,
) -> Result<(Result<HttpResponse, RuntimeFailure>, bool), RuntimeFailure>
where
    F: Future<Output = Result<HttpResponse, RuntimeFailure>>,
{
    let deadline = agreement
        .deadline()
        .map(|deadline| {
            services
                .time()
                .ok_or_else(|| {
                    failure(
                        "swallowtail.opencode.v2.lifecycle.time_service_missing",
                        "Deadline-bound OpenCode v2 deletion requires a time service",
                    )
                })
                .map(|time| time.wait_until(deadline))
        })
        .transpose()?;
    let race = race_controls(
        work,
        Some(cancellation),
        deadline,
        &transport_cancelled,
        OnInterrupt::Drain,
    )
    .await;
    let interrupted = race.interrupt.is_some();
    let result = race
        .value
        .expect("a draining race always completes its work");
    Ok((result, interrupted))
}

fn outcome(
    agreement: &ProviderSessionManagementAgreement,
    effect: ProviderSessionManagementEffect,
) -> ProviderSessionManagementOutcome {
    ProviderSessionManagementOutcome::new(agreement.binding().clone(), effect)
}

fn with_cleanup(
    outcome: ProviderSessionManagementOutcome,
    cleanup: CleanupOutcome,
) -> ProviderSessionManagementOutcome {
    match cleanup {
        CleanupOutcome::Clean | CleanupOutcome::NotApplicable => outcome,
        CleanupOutcome::Degraded(diagnostic) | CleanupOutcome::Failed(diagnostic) => {
            outcome.with_diagnostic(diagnostic)
        }
    }
}
