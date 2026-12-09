use std::cell::Cell;
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessRequirement, AccessStatus, AdapterId, AdapterIdentity,
    AdapterVersion, Capability, CapabilityConstraint, CapabilityProfile, CapabilityRequirement,
    ConfiguredInstance, ConfiguredInstanceId, CredentialMechanism, CredentialState,
    DriverDescriptor, DriverRole, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, ExecutionLayer, ExtensionNamespace,
    HarnessConfigurationPosture, HostServiceKind, InstanceOwnership, InstancePolicyId,
    InstanceRevision, InstanceTargetRef, IntegrationFamilyId, ModelId, ModelRoute, ModelRouteId,
    ModelRouteRevision, OperationRequirements, OperationShape, PreflightContext, PreflightFailure,
    PreflightPlan, ProtocolFacadeId, ResourceAccess, ResourceRepresentation, RuntimeReadiness,
    SessionAccessPolicy, SessionProviderStatePolicy, SupportAuthority, TransportFamilyId,
    preflight,
};
use swallowtail_runtime::WorkingResourceRef;

const ACCESS_ID: &str = "fixture.access.session";
const DRIVER_ID: &str = "fixture.session.driver";
const INSTANCE_ID: &str = "fixture.session.instance";
const ROUTE_ID: &str = "fixture.session.route";
const OBSERVED_EXTENSION: &str = "fixture.session/provider-request-v1";

/// Session working-resource access scenario used by pure preflight fixtures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionAccessFixtureCase {
    /// Session uses no working resource.
    ResourceFree,
    /// Session receives read-only working-resource access.
    ReadOnly,
    /// Read-only session declares consumer tool calls.
    ReadOnlyWithToolCalls,
    /// Ambient read/write session declares consumer tool calls.
    AmbientReadWriteWithToolCalls,
    /// Ambient read/write session mediates provider requests and declares consumer tool calls.
    AmbientMediatedReadWriteWithToolCalls,
    /// Session receives bounded read/write workspace access.
    BoundedWorkspace,
    /// Bounded read/write workspace declares consumer tool calls.
    BoundedWorkspaceWithToolCalls,
    /// Instance omits the bounded-workspace write capability.
    MissingWriteCapability,
    /// Host omits the working-resource service.
    MissingWorkingResourceService,
    /// Requirements omit the provider-request extension namespace.
    UnboundProviderRequest,
}

/// Pure session-access preflight fixture with side-effect accounting.
pub struct SessionAccessPreflightFixture {
    driver: DriverDescriptor,
    instance: ConfiguredInstance,
    route: ModelRoute,
    access_profile: AccessProfile,
    access_status: AccessStatus,
    requirements: OperationRequirements,
    available_services: Vec<HostServiceKind>,
    policy: SessionAccessPolicy,
    working_resource: WorkingResourceRef,
    provider_side_effects: Cell<usize>,
}

impl SessionAccessPreflightFixture {
    /// Builds one access scenario under an exact execution host.
    #[must_use]
    pub fn for_case(case: SessionAccessFixtureCase, host_id: ExecutionHostId) -> Self {
        let access_id = AccessProfileId::new(ACCESS_ID).expect("fixture access id is valid");
        let extension =
            ExtensionNamespace::new(OBSERVED_EXTENSION).expect("fixture extension is valid");
        let resource_free = case == SessionAccessFixtureCase::ResourceFree;
        let read_only = matches!(
            case,
            SessionAccessFixtureCase::ReadOnly | SessionAccessFixtureCase::ReadOnlyWithToolCalls
        );
        let consumer_mediated =
            case == SessionAccessFixtureCase::AmbientMediatedReadWriteWithToolCalls;
        let ambient_read_write =
            case == SessionAccessFixtureCase::AmbientReadWriteWithToolCalls || consumer_mediated;
        let bounded = !resource_free && !read_only && !ambient_read_write;
        let read_write = bounded || ambient_read_write;
        let tool_calls = matches!(
            case,
            SessionAccessFixtureCase::ReadOnlyWithToolCalls
                | SessionAccessFixtureCase::AmbientReadWriteWithToolCalls
                | SessionAccessFixtureCase::AmbientMediatedReadWriteWithToolCalls
                | SessionAccessFixtureCase::BoundedWorkspaceWithToolCalls
        );
        let policy = if resource_free {
            SessionAccessPolicy::resource_free()
        } else if consumer_mediated {
            SessionAccessPolicy::ambient_harness_with_consumer_mediated_requests(
                ResourceAccess::ReadWrite,
                [extension.clone()],
            )
        } else if ambient_read_write {
            SessionAccessPolicy::ambient_harness(ResourceAccess::ReadWrite)
        } else if bounded {
            SessionAccessPolicy::bounded_workspace([extension.clone()])
        } else {
            SessionAccessPolicy::read_only()
        };

        let mut capabilities = vec![CapabilityRequirement::new(
            Capability::InteractiveSession,
            [],
        )];
        if read_write && case != SessionAccessFixtureCase::MissingWriteCapability {
            capabilities.push(CapabilityRequirement::new(
                Capability::WorkingResource,
                [
                    CapabilityConstraint::ResourceAccess(ResourceAccess::ReadWrite),
                    CapabilityConstraint::ResourceRepresentation(
                        ResourceRepresentation::Filesystem,
                    ),
                ],
            ));
        }
        if tool_calls {
            capabilities.push(CapabilityRequirement::new(Capability::ToolCalls, []));
        }
        let capability_profile = CapabilityProfile::new(capabilities.clone());
        let descriptor = DriverDescriptor::new(
            AdapterIdentity::new(
                AdapterId::new(DRIVER_ID).expect("fixture driver id is valid"),
                AdapterVersion::new("fixture-version-1").expect("fixture version is valid"),
            ),
            IntegrationFamilyId::new("fixture-session-family").expect("fixture family is valid"),
            TransportFamilyId::new("fixture-session-transport")
                .expect("fixture transport is valid"),
        )
        .with_roles([DriverRole::InteractiveSession])
        .with_execution_layers([ExecutionLayer::HarnessInteraction])
        .with_operation_shapes([OperationShape::InteractiveSession])
        .with_required_host_services(
            DriverRole::InteractiveSession,
            [HostServiceKind::Task, HostServiceKind::Process],
        )
        .with_extension_namespaces([extension.clone()]);
        let instance_id =
            ConfiguredInstanceId::new(INSTANCE_ID).expect("fixture instance id is valid");
        let instance = swallowtail_core::ConfiguredInstanceBuilder {
            id: instance_id.clone(),
            revision: InstanceRevision::new("fixture-revision-1")
                .expect("fixture revision is valid"),
            driver_id: descriptor.identity().id().clone(),
            execution_host_id: host_id.clone(),
            target_reference: InstanceTargetRef::new("fixture-session-target")
                .expect("fixture target is valid"),
            ownership: InstanceOwnership::HostOwnedPersistent,
            access_profile_id: access_id.clone(),
            support_authority: SupportAuthority::ProviderSupported,
            protocol_facade_id: ProtocolFacadeId::new("fixture-session-facade")
                .expect("fixture facade is valid"),
            policy_id: InstancePolicyId::new("fixture-session-policy")
                .expect("fixture policy is valid"),
            capabilities: capability_profile.clone(),
        }
        .build();
        let route = ModelRoute::new(
            ModelRouteId::new(ROUTE_ID).expect("fixture route id is valid"),
            ModelRouteRevision::new("fixture-route-revision-1")
                .expect("fixture route revision is valid"),
            instance_id,
            ModelId::new("fixture-session-model").expect("fixture model id is valid"),
            capability_profile,
        );
        let access_profile = AccessProfile::new(
            access_id.clone(),
            CredentialMechanism::InteractiveOauth,
            EntitlementMetering::SubscriptionAllowance,
            EndpointAudience::new("fixture-session-audience").expect("fixture audience is valid"),
            SupportAuthority::ProviderSupported,
        );
        let access_status = AccessStatus::new(
            access_id.clone(),
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            SupportAuthority::ProviderSupported,
        );
        let access_requirement = AccessRequirement::new(access_id)
            .with_credential_states([CredentialState::Ready])
            .with_entitlement_states([EntitlementState::Available])
            .with_endpoint_authorizations([EndpointAuthorization::Allowed])
            .with_runtime_readiness([RuntimeReadiness::Ready])
            .with_support_authorities([SupportAuthority::ProviderSupported]);
        let mut required_services = vec![HostServiceKind::Task, HostServiceKind::Process];
        if read_write && case != SessionAccessFixtureCase::MissingWorkingResourceService {
            required_services.push(HostServiceKind::WorkingResource);
        }
        let mut requirements = OperationRequirements::new(
            ExecutionLayer::HarnessInteraction,
            OperationShape::InteractiveSession,
            DriverRole::InteractiveSession,
            host_id,
            access_requirement,
        )
        .with_ownership_modes([InstanceOwnership::HostOwnedPersistent])
        .with_host_services(required_services.clone())
        .with_capabilities(capabilities)
        .with_session_access_policy(policy.clone())
        .with_session_provider_state_policy(SessionProviderStatePolicy::Prohibited)
        .require_model_route();
        if (bounded || consumer_mediated)
            && case != SessionAccessFixtureCase::UnboundProviderRequest
        {
            requirements = requirements.with_extension_namespaces([extension]);
        }

        Self {
            driver: descriptor,
            instance,
            route,
            access_profile,
            access_status,
            requirements,
            available_services: required_services,
            policy,
            working_resource: WorkingResourceRef::new("fixture.session.resource")
                .expect("fixture resource is valid"),
            provider_side_effects: Cell::new(0),
        }
    }

    /// Runs pure preflight against the fixture context.
    pub fn preflight(&self) -> Result<PreflightPlan, PreflightFailure> {
        preflight(
            &PreflightContext::new(
                &self.driver,
                &self.instance,
                &self.access_profile,
                &self.access_status,
                self.available_services.iter().copied(),
            )
            .with_model_route(&self.route),
            &self.requirements,
        )
    }

    /// Sets exact provider-state and harness-configuration plan echoes.
    #[must_use]
    pub fn with_session_plan_echoes(
        mut self,
        provider_state: SessionProviderStatePolicy,
        configuration: HarnessConfigurationPosture,
    ) -> Self {
        self.instance = self
            .instance
            .with_harness_configuration_posture(configuration);
        self.requirements = self
            .requirements
            .with_session_provider_state_policy(provider_state)
            .with_harness_configuration_posture(configuration);
        self
    }

    /// Returns the selected session access policy.
    #[must_use]
    pub const fn policy(&self) -> &SessionAccessPolicy {
        &self.policy
    }

    /// Returns the opaque working-resource reference.
    #[must_use]
    pub const fn working_resource(&self) -> &WorkingResourceRef {
        &self.working_resource
    }

    /// Records one simulated provider-side effect.
    pub fn record_provider_side_effect(&self) {
        self.provider_side_effects
            .set(self.provider_side_effects.get() + 1);
    }

    /// Returns the number of simulated provider-side effects.
    #[must_use]
    pub fn provider_side_effect_count(&self) -> usize {
        self.provider_side_effects.get()
    }
}
