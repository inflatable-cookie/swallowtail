use super::AcpPreparedIntegration;
use crate::{AcpDriver, AcpHarness, AcpMcpPlacement};
use swallowtail_core::{
    CancellationScope, Capability, CapabilityConstraint, CapabilityProfile, CapabilityRequirement,
    ConfiguredInstance, DriverRole, ExecutionLayer, HarnessConfigurationPosture, HarnessIsolation,
    HostServiceKind, OperationRequirements, OperationShape, PreflightContext, PreflightPlan,
    ResourceAccess, ResourceRepresentation, SessionProviderStatePolicy, preflight,
};
use swallowtail_runtime::{
    BoxFuture, HostServices, InteractiveSessionDriver, InteractiveSessionHandle,
    OpenSessionRequest, PreparationFailure, PreparationStage, PreparedOperationEvidence,
    PreparedWorkingStateRestoration, RequestId, RuntimeFailure, RuntimeTurnId, SessionAccessPolicy,
    WorkingResourceRef,
};

#[derive(Clone, Debug, Eq, PartialEq)]
/// Working resource for one bounded ACP session.
pub struct AcpSessionProfileInput {
    request_id: RequestId,
    working_resource: WorkingResourceRef,
    http_mcp: Option<AcpMcpPlacement>,
}

impl AcpSessionProfileInput {
    #[must_use]
    /// Creates read-only session input with no open deadline.
    pub const fn new(request_id: RequestId, working_resource: WorkingResourceRef) -> Self {
        Self {
            request_id,
            working_resource,
            http_mcp: None,
        }
    }

    /// Binds one admitted streamable-HTTP MCP declaration to this session.
    #[must_use]
    pub fn with_http_mcp_placement(mut self, server: AcpMcpPlacement) -> Self {
        self.http_mcp = Some(server);
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Prepared ACP session ready for initialize plus one bounded prompt.
pub struct AcpPreparedSession {
    harness: &'static AcpHarness,
    evidence: PreparedOperationEvidence,
    request: OpenSessionRequest,
    environment: swallowtail_runtime::EnvironmentRef,
    http_mcp: Option<AcpMcpPlacement>,
}

impl AcpPreparedIntegration {
    /// Validates and prepares one read-only ACP session without starting provider work.
    pub fn prepare_session(
        &self,
        input: AcpSessionProfileInput,
    ) -> Result<AcpPreparedSession, PreparationFailure> {
        let activity = super::activity::profile(self.harness(), self.observation())?;
        let capabilities = super::activity::with_activity(advertised_capabilities(), &activity);
        let instance = instance_with_capabilities(self.instance(), capabilities.clone());
        let mut host_services = vec![
            HostServiceKind::Task,
            HostServiceKind::Process,
            HostServiceKind::WorkingResource,
        ];
        if self.harness().access.requires_credential_reference {
            host_services.push(HostServiceKind::Credential);
        }
        let requirements = OperationRequirements::new(
            ExecutionLayer::HarnessInteraction,
            OperationShape::InteractiveSession,
            DriverRole::InteractiveSession,
            self.instance().execution_host_id().clone(),
            self.harness()
                .access
                .requirement(self.access_profile().id()),
        )
        .with_ownership_modes([self.instance().ownership()])
        .with_host_services(host_services)
        .with_capabilities(capabilities.iter().map(|(capability, constraints)| {
            CapabilityRequirement::new(capability, constraints.iter().cloned())
        }))
        .with_interface_versions([self.observation().version().clone()])
        .with_harness_isolation(HarnessIsolation::AmbientHost)
        .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient)
        .with_session_access_policy(SessionAccessPolicy::ambient_harness(ResourceAccess::Read))
        .with_session_provider_state_policy(SessionProviderStatePolicy::Prohibited);
        let descriptor = self.harness().driver_descriptor();
        let context = PreflightContext::new(
            &descriptor,
            &instance,
            self.access_profile(),
            self.access_evidence().status(),
            self.available_host_services(),
        );
        let plan = preflight(&context, &requirements).map_err(|error| {
            PreparationFailure::new(
                PreparationStage::Preflight,
                swallowtail_core::Diagnostic::new(error.diagnostic().clone()),
            )
        })?;
        let request =
            OpenSessionRequest::from_plan(&plan, input.request_id, input.working_resource, None)?;
        Ok(AcpPreparedSession {
            harness: self.harness(),
            evidence: PreparedOperationEvidence::from_plan_with_activity_profile(
                plan,
                self.access_evidence().clone(),
                activity,
            )?,
            request,
            environment: self.environment().clone(),
            http_mcp: input.http_mcp,
        })
    }
}

impl AcpPreparedSession {
    /// Returns the selected harness descriptor.
    #[must_use]
    pub const fn harness(&self) -> &'static AcpHarness {
        self.harness
    }

    #[must_use]
    /// Returns prepared operation and activity evidence.
    pub const fn evidence(&self) -> &PreparedOperationEvidence {
        &self.evidence
    }

    #[must_use]
    /// Returns the immutable interactive preflight plan.
    pub const fn plan(&self) -> &PreflightPlan {
        self.evidence.plan()
    }

    #[must_use]
    /// Returns the plan-derived session-open request.
    pub const fn request(&self) -> &OpenSessionRequest {
        &self.request
    }

    /// Returns the prepared HTTP MCP placement when the session bound one.
    #[must_use]
    pub(crate) fn http_mcp(&self) -> Option<&AcpMcpPlacement> {
        self.http_mcp.as_ref()
    }

    /// Opens the prepared ACP session: initialize plus `session/new`.
    pub fn open_session(
        &self,
        services: HostServices,
    ) -> BoxFuture<'static, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        let mut driver = self.bound_driver();
        if let Some(server) = self.http_mcp.clone() {
            driver = match driver.with_http_mcp_placement(server) {
                Ok(driver) => driver,
                Err(error) => return Box::pin(async move { Err(error) }),
            };
        }
        let plan = self.plan().clone();
        let request = self.request.clone();
        Box::pin(async move { driver.open_session(plan, request, services).await })
    }

    #[must_use]
    /// Prepares a context-losing replacement after an interrupted turn.
    pub fn prepare_working_state_restoration(
        &self,
        interrupted_turn_id: RuntimeTurnId,
    ) -> PreparedWorkingStateRestoration {
        PreparedWorkingStateRestoration::fresh_session_replacement(
            interrupted_turn_id,
            self.bound_driver()
                .with_prepared_http_mcp(self.http_mcp.clone()),
            self.plan().clone(),
            self.request.clone(),
        )
    }
    fn bound_driver(&self) -> AcpDriver {
        AcpDriver::new(self.harness, self.environment.clone())
            .with_credential_reference(self.plan().credential_reference().cloned())
    }
}

pub(super) fn advertised_capabilities() -> CapabilityProfile {
    CapabilityProfile::new([
        CapabilityRequirement::new(Capability::InteractiveSession, []),
        CapabilityRequirement::new(Capability::StreamingEvents, []),
        CapabilityRequirement::new(
            Capability::Interruption,
            [CapabilityConstraint::CancellationScope(
                CancellationScope::ActiveTurn,
            )],
        ),
        CapabilityRequirement::new(
            Capability::WorkingResource,
            [
                CapabilityConstraint::ResourceAccess(ResourceAccess::Read),
                CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
            ],
        ),
    ])
}

fn instance_with_capabilities(
    base: &ConfiguredInstance,
    capabilities: CapabilityProfile,
) -> ConfiguredInstance {
    swallowtail_runtime::instance_with_capabilities(base, capabilities)
        .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient)
}
