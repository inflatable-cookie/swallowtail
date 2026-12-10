use super::{
    OpenCodeOwnedPreparedSession, OwnedConnection, configured_instance, owned_descriptor,
    preparation, startup_controls,
};
use crate::failure::failure;
use crate::http_v2::{ReadControl, V2SessionHandle, observe_owned_reconciliation, operation_scope};
use crate::{OpenCodePreparationProbe, OpenCodeSessionReconciliationInput};
use std::sync::{Arc, Mutex};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityProfile, CapabilityRequirement, Diagnostic,
    DriverRole, HarnessConfigurationPosture, HarnessIsolation, ModelRoute, OperationRequirements,
    OperationShape, ResourceAccess, SessionAccessPolicy, SessionProviderStatePolicy, preflight,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, HostServices, InterruptedTurnState, LoadSessionRequest,
    PreparationFailure, PreparationStage, PreparedSettledSessionRestoration,
    ProviderSessionBindingOrigin, ProviderSessionReconciliationAgreement,
    ProviderSessionReconciliationOutcome, ProviderSessionReconciliationPlan,
    ProviderSessionReconciliationRequest, RuntimeFailure, SettledSessionAttachment,
    SettledSessionAttachmentKind, SettledSessionAttachmentOperation,
    SettledSessionReconciliationOperation, settled_session_plans_share_binding,
    validate_provider_session_reconciliation_execution,
};

impl OpenCodeOwnedPreparedSession {
    /// Prepares bounded observation followed by load of the same durable owned session.
    ///
    /// The session input binds load's request identity, working resource and
    /// deadline. The observation has its own caller-supplied probe and replay
    /// bounds. Both operations use the exact store generation bound by this
    /// prepared plan. Only an eligible settled observation can yield a handle.
    ///
    /// # Errors
    ///
    /// Refuses ephemeral targets, imported bindings and drift from the binding's
    /// original attachment plan before launching OpenCode.
    pub fn prepare_settled_session_restoration(
        self,
        input: OpenCodeSessionReconciliationInput,
        probe: OpenCodePreparationProbe,
        services: &HostServices,
    ) -> Result<PreparedSettledSessionRestoration, PreparationFailure> {
        let route = self
            .durable_route
            .as_ref()
            .ok_or_else(|| preparation(binding_mismatch()))?;
        let (id, model, binding, turn, reference, bounds, deadline) = input.into_parts();
        let (route_id, route_revision, provider, model_id, _) = model.into_parts();
        let session_plan = self.plan();
        let resource = self
            .request
            .working_resource()
            .ok_or_else(|| preparation(binding_mismatch()))?;
        let policy = session_plan
            .requirements()
            .session_access_policy()
            .ok_or_else(|| preparation(binding_mismatch()))?;
        if binding.origin() == ProviderSessionBindingOrigin::ExplicitlyImported
            || !binding.matches_attachment(session_plan, resource, policy)
            || binding.export_persisted(session_plan).is_err()
        {
            return Err(preparation(binding_mismatch()));
        }

        let capabilities = [
            CapabilityRequirement::new(
                Capability::ProviderSessionReconciliation,
                [
                    CapabilityConstraint::ReplayMaximumItems(bounds.maximum_replay_items().get()),
                    CapabilityConstraint::ReplayMaximumBytes(bounds.maximum_replay_bytes().get()),
                ],
            ),
            CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
            crate::prepared::working_resource_capability(ResourceAccess::Read),
        ];
        let mut instance = route.instance.clone();
        instance.capabilities = CapabilityProfile::new(capabilities.clone());
        let version = session_plan
            .interface_versions()
            .next()
            .cloned()
            .ok_or_else(|| preparation(binding_mismatch()))?;
        let instance = configured_instance(instance, version);
        let model = ModelRoute::new(
            route_id,
            route_revision,
            instance.id().clone(),
            model_id,
            CapabilityProfile::new(capabilities.clone()),
        )
        .with_provider_id(provider);
        let attachment_requirements = session_plan.requirements();
        let requirements = OperationRequirements::new(
            attachment_requirements.execution_layer(),
            OperationShape::ProviderSessionReconciliation,
            DriverRole::ProviderSessionReconciliation,
            session_plan.execution_host_id().clone(),
            attachment_requirements.access().clone(),
        )
        .with_ownership_modes([session_plan.ownership()])
        .with_host_services(attachment_requirements.host_services())
        .with_interface_versions(session_plan.interface_versions().cloned())
        .with_harness_isolation(HarnessIsolation::AmbientHost)
        .with_harness_configuration_posture(HarnessConfigurationPosture::ProviderSuppressed)
        .with_session_access_policy(SessionAccessPolicy::ambient_harness(ResourceAccess::Read))
        .with_session_provider_state_policy(
            SessionProviderStatePolicy::DurableProviderSessionPreserved,
        )
        .with_capabilities(capabilities)
        .require_model_route();
        let descriptor = owned_descriptor(true);
        let context = swallowtail_core::PreflightContext::new(
            &descriptor,
            &instance,
            &route.access_profile,
            self.evidence.access().status(),
            services.available_kinds(),
        )
        .with_model_route(&model);
        let preflight = preflight(&context, &requirements).map_err(|error| {
            PreparationFailure::new(
                PreparationStage::Preflight,
                Diagnostic::new(error.diagnostic().clone()),
            )
        })?;
        if !settled_session_plans_share_binding(&preflight, session_plan) {
            return Err(preparation(binding_mismatch()));
        }

        let attachment = LoadSessionRequest::from_plan(
            session_plan,
            self.request.request_id().clone(),
            binding.clone(),
            resource.clone(),
            self.request.deadline(),
        )?;
        let plan = ProviderSessionReconciliationPlan::new(
            preflight,
            ProviderSessionReconciliationAgreement::new(binding, turn, reference, bounds, deadline),
        )
        .map_err(preparation)?;
        let request =
            ProviderSessionReconciliationRequest::from_plan(id, &plan).map_err(preparation)?;
        let session = Arc::new(self);
        let connection = Arc::new(Mutex::new(None));
        Ok(PreparedSettledSessionRestoration::new(
            OwnedObservation {
                session: Arc::clone(&session),
                probe,
                plan,
                request,
                connection: Arc::clone(&connection),
            },
            OwnedLoad {
                session,
                request: attachment,
                connection,
            },
        ))
    }
}

struct OwnedObservation {
    session: Arc<OpenCodeOwnedPreparedSession>,
    probe: OpenCodePreparationProbe,
    plan: ProviderSessionReconciliationPlan,
    request: ProviderSessionReconciliationRequest,
    connection: Arc<Mutex<Option<OwnedConnection>>>,
}

impl SettledSessionReconciliationOperation for OwnedObservation {
    fn reconcile(
        self: Box<Self>,
        services: HostServices,
    ) -> BoxFuture<'static, Result<ProviderSessionReconciliationOutcome, RuntimeFailure>> {
        Box::pin(async move {
            validate_provider_session_reconciliation_execution(
                &self.plan,
                &self.request,
                &services,
            )?;
            let startup =
                startup_controls(&self.probe, self.plan.agreement().deadline(), &services)?;
            let scope = operation_scope("reconciliation", self.request.request_id().as_str())?;
            let connection = self
                .session
                .connect(&services, &startup, &self.probe.scope_id)
                .await?;
            let result = async {
                let observation = observe_owned_reconciliation(
                    &self.plan,
                    &connection.endpoint,
                    connection
                        .access
                        .directory
                        .as_deref()
                        .ok_or_else(binding_mismatch)?,
                    scope,
                    &services,
                    ReadControl {
                        cancellation: Some(&startup.cancellation),
                        deadline: Some(startup.deadline),
                    },
                )
                .await?;
                ProviderSessionReconciliationOutcome::new(
                    &self.plan,
                    &self.request,
                    observation,
                    CleanupOutcome::NotApplicable,
                )
            }
            .await;
            match result {
                Ok(outcome) => {
                    if outcome.state().is_terminal()
                        || outcome.state() == InterruptedTurnState::InactiveUnresolved
                    {
                        // Keep the same process and store custody across both phases.
                        self.connection.lock_unpoisoned().replace(connection);
                    } else {
                        connection.close(&services).await?;
                    }
                    Ok(outcome)
                }
                Err(error) => Err(connection.close_after_failure(&services, error).await),
            }
        })
    }
}

struct OwnedLoad {
    session: Arc<OpenCodeOwnedPreparedSession>,
    request: LoadSessionRequest,
    connection: Arc<Mutex<Option<OwnedConnection>>>,
}

impl SettledSessionAttachmentOperation for OwnedLoad {
    fn kind(&self) -> SettledSessionAttachmentKind {
        SettledSessionAttachmentKind::Load
    }

    fn attach(
        self: Box<Self>,
        services: HostServices,
    ) -> BoxFuture<'static, Result<SettledSessionAttachment, RuntimeFailure>> {
        Box::pin(async move {
            let connection = self
                .connection
                .lock_unpoisoned()
                .take()
                .ok_or_else(binding_mismatch)?;
            let setup = (|| {
                let startup =
                    startup_controls(&self.session.probe, self.request.deadline(), &services)?;
                startup.check()?;
                let (config, scope) = self.session.session_config(
                    &connection,
                    startup.deadline,
                    Some(self.request.resume_binding().clone()),
                )?;
                Ok((config, scope, startup.cancellation))
            })();
            let (config, scope, cancellation) = match setup {
                Ok(parts) => parts,
                Err(error) => return Err(connection.close_after_failure(&services, error).await),
            };
            V2SessionHandle::load_owned_bound(
                config,
                services,
                connection.access,
                connection.endpoint,
                scope,
                connection.managed,
                &cancellation,
            )
            .await
            .map(SettledSessionAttachment::Loaded)
        })
    }
}

fn binding_mismatch() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.managed.durable_binding_mismatch",
        "OpenCode restoration requires the exact durable owned session binding",
    )
}
