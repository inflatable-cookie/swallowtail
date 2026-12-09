fn callback_resource_access(
    capabilities: CapabilityProfile,
    provider_callbacks: bool,
) -> CapabilityProfile {
    if !provider_callbacks {
        return capabilities;
    }
    CapabilityProfile::new(capabilities.iter().map(|(capability, constraints)| {
        if capability == Capability::WorkingResource {
            CapabilityRequirement::new(
                Capability::WorkingResource,
                [
                    CapabilityConstraint::ResourceAccess(ResourceAccess::ReadWrite),
                    CapabilityConstraint::ResourceRepresentation(
                        ResourceRepresentation::Filesystem,
                    ),
                ],
            )
        } else {
            CapabilityRequirement::new(capability, constraints.iter().cloned())
        }
    }))
}

fn lifecycle_management_instance(
    prepared: &OpenCodePreparedIntegration,
) -> swallowtail_core::ConfiguredInstance {
    instance_with_capabilities(
        prepared,
        CapabilityProfile::new([CapabilityRequirement::new(
            Capability::ProviderSessionDelete,
            [],
        )]),
    )
}

#[expect(clippy::expect_used, reason = "invariant established by validation earlier on this path")]
fn wrap_management_handle(
    handle: Box<dyn InteractiveSessionHandle>,
    instance: swallowtail_core::ConfiguredInstance,
    access: PreparedAccessEvidence,
    working_resource: Option<WorkingResourceRef>,
    origin: ProviderSessionBindingOrigin,
) -> Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure> {
    let Some(provider_ref) = handle.provider_session_ref().cloned() else {
        return Ok(handle);
    };
    let binding = ProviderSessionManagementBinding::from_bound_session(
        provider_ref,
        &crate::opencode_http_descriptor(),
        &instance,
        access,
        working_resource,
        origin,
    )
    .expect("management context was validated before provider session work");
    Ok(Box::new(ManagedOpenCodeSessionHandle {
        inner: handle,
        binding,
    }))
}

pub(super) fn validate_management_context(
    instance: &swallowtail_core::ConfiguredInstance,
    access: &PreparedAccessEvidence,
) -> Result<(), RuntimeFailure> {
    ProviderSessionManagementBinding::validate_bound_session_context(
        &crate::opencode_http_descriptor(),
        instance,
        access,
    )
    .map_err(|error| RuntimeFailure::new(error.diagnostic().clone()))
}

struct ManagedOpenCodeSessionHandle {
    inner: Box<dyn InteractiveSessionHandle>,
    binding: ProviderSessionManagementBinding,
}

impl InteractiveSessionHandle for ManagedOpenCodeSessionHandle {
    fn request_id(&self) -> &swallowtail_runtime::RequestId {
        self.inner.request_id()
    }

    fn session_id(&self) -> &swallowtail_runtime::RuntimeSessionId {
        self.inner.session_id()
    }

    fn provider_session_ref(&self) -> Option<&swallowtail_core::SessionRef> {
        self.inner.provider_session_ref()
    }

    fn resume_binding(&self) -> Option<&SessionResumeBinding> {
        self.inner.resume_binding()
    }

    fn management_binding(&self) -> Option<&ProviderSessionManagementBinding> {
        Some(&self.binding)
    }

    fn negotiated_model_options(&self) -> Option<&swallowtail_runtime::NegotiatedSessionModelOptions> {
        self.inner.negotiated_model_options()
    }

    fn reasoning_effort(&self) -> Option<swallowtail_runtime::SessionReasoningEffort> {
        self.inner.reasoning_effort()
    }

    fn set_reasoning_effort(
        &mut self,
        effort: swallowtail_core::ReasoningMode,
    ) -> BoxFuture<'_, Result<swallowtail_runtime::SessionReasoningEffort, RuntimeFailure>> {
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
        request: swallowtail_runtime::SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        self.inner.close(request, services)
    }
}
