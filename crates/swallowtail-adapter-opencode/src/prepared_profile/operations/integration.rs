impl OpenCodePreparedIntegration {
    fn prepare_catalogue_inner(
        &self,
        input: OpenCodeCatalogueProfileInput,
    ) -> Result<OpenCodePreparedCatalogue, PreparationFailure> {
        let capabilities =
            CapabilityProfile::new([CapabilityRequirement::new(Capability::ModelCatalog, [])]);
        let instance = instance_with_capabilities(self, capabilities.clone());
        let requirements = requirements(
            self,
            DriverRole::ModelCatalog,
            capabilities.iter().map(|(capability, constraints)| {
                CapabilityRequirement::new(capability, constraints.iter().cloned())
            }),
            false,
            false,
        );
        let plan = build_plan(self, &instance, None, &requirements)?;
        let (request_id, deadline) = input.into_parts();
        let request = match deadline {
            Some(deadline) => ModelCatalogRequest::new(request_id).with_deadline(deadline),
            None => ModelCatalogRequest::new(request_id),
        };
        Ok(OpenCodePreparedCatalogue {
            evidence: OpenCodePreparedEvidence::from_prepared(self, plan)?,
            request,
        })
    }

    fn prepare_session_inner(
        &self,
        input: OpenCodeSessionProfileInput,
    ) -> Result<OpenCodePreparedSession, PreparationFailure> {
        let (
            request_id,
            model,
            working_resource,
            deadline,
            image_attachments,
            provider_callbacks,
            active_turn_detachment,
        ) = input.into_parts();
        if active_turn_detachment && provider_callbacks {
            return Err(failure(
                "swallowtail.opencode.preparation.detachment_callbacks_unsupported",
                "OpenCode active-turn detachment cannot retain consumer-mediated callbacks",
            ));
        }
        if active_turn_detachment && !self.server().is_qualified() {
            return Err(failure(
                "swallowtail.opencode.preparation.detachment_version_unsupported",
                "OpenCode active-turn detachment requires a qualified server version",
            ));
        }
        let capabilities = crate::prepared::all_capabilities();
        let activity_profile = crate::activity::profile::activity_profile(self)?;
        let session_capabilities = crate::activity::profile::with_activity(
            callback_resource_access(
                CapabilityProfile::new(
                    capabilities
                        .iter()
                        .filter(|(capability, _)| {
                            !matches!(
                                *capability,
                                Capability::ModelCatalog | Capability::ProviderSessionDelete
                            ) && (image_attachments || *capability != Capability::Attachments)
                                && (active_turn_detachment
                                    || !matches!(
                                        *capability,
                                        Capability::ActiveOperationDetachment
                                            | Capability::ProviderDurableRetention
                                    ))
                        })
                        .map(|(capability, constraints)| {
                            CapabilityRequirement::new(capability, constraints.iter().cloned())
                        }),
                ),
                provider_callbacks,
            ),
            &activity_profile,
        );
        let instance = instance_with_capabilities(self, session_capabilities.clone());
        let (route_id, route_revision, provider_id, model_id, _) = model.into_parts();
        let route = ModelRoute::new(
            route_id,
            route_revision,
            self.instance().id().clone(),
            model_id,
            session_capabilities.clone(),
        )
        .with_provider_id(provider_id);
        let requirements = requirements(
            self,
            DriverRole::InteractiveSession,
            session_capabilities
                .iter()
                .map(|(capability, constraints)| {
                    CapabilityRequirement::new(capability, constraints.iter().cloned())
                }),
            image_attachments,
            provider_callbacks,
        );
        let plan = build_plan(self, &instance, Some(&route), &requirements)?;
        let request = OpenSessionRequest::from_plan(&plan, request_id, working_resource, deadline)?;
        Ok(OpenCodePreparedSession {
            evidence: OpenCodePreparedEvidence::from_prepared_with_activity(
                self,
                plan,
                activity_profile,
            )?,
            request,
            management_instance: lifecycle_management_instance(self),
        })
    }

    fn prepare_delete_session_inner(
        &self,
        input: OpenCodeSessionManagementInput,
    ) -> Result<OpenCodePreparedDelete, PreparationFailure> {
        let (request_id, binding, deadline) = input.into_parts();
        let action = ProviderSessionManagementAction::Delete(
            ProviderSessionDeletionStrength::ProviderDataDeleted,
        );
        let capability = CapabilityRequirement::new(Capability::ProviderSessionDelete, []);
        let instance =
            instance_with_capabilities(self, CapabilityProfile::new([capability.clone()]));
        let requirements = management_requirements(self, [capability]);
        let preflight = build_plan(self, &instance, None, &requirements)?;
        let agreement = ProviderSessionManagementAgreement::new(
            binding,
            action,
            ProviderSessionInitialStateRequirement::UnarchivedOrArchived,
            ProviderSessionAffectedScope::ProviderDefinedDescendants,
            ProviderSessionActivityEvidence::CallerAssertedInactive,
            ProviderSessionCancellationPosture::BeforeDispatchOnly,
            deadline,
        );
        let plan = ProviderSessionManagementPlan::new(preflight, agreement).map_err(|_| {
            failure(
                "swallowtail.opencode.preparation.lifecycle_binding_mismatch",
                "OpenCode session-management binding does not match this prepared integration",
            )
        })?;
        let request = DeleteProviderSessionRequest::from_plan(request_id, &plan).map_err(|_| {
            failure(
                "swallowtail.opencode.preparation.lifecycle_request_invalid",
                "OpenCode delete request could not be prepared",
            )
        })?;
        Ok(OpenCodePreparedDelete {
            endpoint: self.server().endpoint().clone(),
            evidence: PreparedProviderSessionManagementEvidence::from_plan(plan)?,
            request,
        })
    }
}
