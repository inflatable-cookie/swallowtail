use std::num::NonZeroU32;
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessRequirement, AccessStatus, AdapterId, AdapterIdentity,
    AdapterVersion, ConfiguredInstance, ConfiguredInstanceId, DriverDescriptor, EndpointAudience,
    EndpointAuthorization, EntitlementState, ExecutionHostId, ExtensionNamespace,
    HarnessConfigurationPosture, HarnessRpcPolicy, HarnessSchedulingBounds, HostServiceKind,
    InstancePolicyId, InstanceRevision, InstanceTargetRef, IntegrationFamilyId, ModelId,
    ModelRoute, ModelRouteId, ModelRouteRevision, OperationRequirements, PreflightContext,
    PreflightFailure, PreflightPlan, ProtocolFacadeId, RuntimeReadiness,
    SessionProviderStatePolicy, SupportAuthority, TransportFamilyId, preflight,
};

use crate::{SyntheticProfile, profile_shape::ProfileShape};

mod capabilities;
mod interface_version;

pub(crate) struct ProfilePreflightFixture {
    driver: DriverDescriptor,
    instance: ConfiguredInstance,
    route: ModelRoute,
    access_profile: AccessProfile,
    access_status: AccessStatus,
    requirements: OperationRequirements,
    available_services: Vec<HostServiceKind>,
}

impl ProfilePreflightFixture {
    pub(crate) fn new(profile: SyntheticProfile) -> Self {
        Self::for_host(profile, valid(ExecutionHostId::new, "fixture.host.profile"))
    }

    pub(crate) fn for_host(profile: SyntheticProfile, host_id: ExecutionHostId) -> Self {
        let shape = ProfileShape::for_profile(profile);
        let support_authority = if profile == SyntheticProfile::RemoteAcpHarness {
            SupportAuthority::ExperimentalObserved
        } else {
            SupportAuthority::ProviderSupported
        };
        let adapter_id = valid(AdapterId::new, shape.adapter_id);
        let access_profile_id = valid(AccessProfileId::new, shape.access_profile_id);
        let capabilities = capabilities::profile(profile);
        let driver = DriverDescriptor::new(
            AdapterIdentity::new(
                adapter_id.clone(),
                valid(AdapterVersion::new, "fixture-version-1"),
            ),
            valid(IntegrationFamilyId::new, shape.integration_family),
            valid(TransportFamilyId::new, shape.transport_family),
        )
        .with_roles([shape.role])
        .with_execution_layers([shape.layer])
        .with_operation_shapes([shape.operation_shape])
        .with_required_host_services(shape.role, shape.required_services.iter().copied())
        .with_extension_namespaces([extension_namespace()]);
        let instance_id = valid(ConfiguredInstanceId::new, shape.instance_id);
        let instance = swallowtail_core::ConfiguredInstanceBuilder {
            id: instance_id.clone(),
            revision: valid(InstanceRevision::new, "fixture-revision-1"),
            driver_id: adapter_id,
            execution_host_id: host_id.clone(),
            target_reference: valid(InstanceTargetRef::new, "fixture-profile-target"),
            ownership: shape.ownership,
            access_profile_id: access_profile_id.clone(),
            support_authority,
            protocol_facade_id: valid(ProtocolFacadeId::new, shape.transport_family),
            policy_id: valid(InstancePolicyId::new, "fixture-profile-policy"),
            capabilities: capabilities.clone(),
        }
        .build();
        let route = ModelRoute::new(
            valid(ModelRouteId::new, shape.route_id),
            valid(ModelRouteRevision::new, "fixture-route-revision-1"),
            instance_id,
            valid(ModelId::new, shape.model_id),
            capabilities,
        );
        let access_profile = AccessProfile::new(
            access_profile_id.clone(),
            shape.credential,
            shape.metering,
            valid(EndpointAudience::new, shape.audience),
            support_authority,
        );
        let access_status = AccessStatus::new(
            access_profile_id.clone(),
            shape.credential_state,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            support_authority,
        );
        let access_requirement = AccessRequirement::new(access_profile_id)
            .with_credential_states([shape.credential_state])
            .with_entitlement_states([EntitlementState::Available])
            .with_endpoint_authorizations([EndpointAuthorization::Allowed])
            .with_runtime_readiness([RuntimeReadiness::Ready])
            .with_support_authorities([support_authority]);
        let mut requirements = OperationRequirements::new(
            shape.layer,
            shape.operation_shape,
            shape.role,
            host_id,
            access_requirement,
        )
        .with_ownership_modes([shape.ownership])
        .with_host_services(shape.required_services.iter().copied())
        .with_capabilities(capabilities::requirements(profile))
        .with_extension_namespaces([extension_namespace()])
        .require_model_route();
        if shape.operation_shape == swallowtail_core::OperationShape::InteractiveSession {
            requirements = requirements
                .with_session_access_policy(crate::profile_session_access::policy(profile))
                .with_session_provider_state_policy(SessionProviderStatePolicy::Prohibited);
        }
        if profile == SyntheticProfile::RemoteAcpHarness {
            requirements = requirements.with_remote_acp(crate::remote_acp_requirements(
                swallowtail_core::RemoteAcpTransport::StreamableHttpSse,
            ));
        }

        Self {
            driver,
            instance,
            route,
            access_profile,
            access_status,
            requirements,
            available_services: shape.required_services,
        }
    }

    pub(crate) fn for_remote_acp(
        transport: swallowtail_core::RemoteAcpTransport,
        host_id: ExecutionHostId,
    ) -> Self {
        let mut fixture = Self::for_host(SyntheticProfile::RemoteAcpHarness, host_id);
        fixture.requirements = fixture
            .requirements
            .clone()
            .with_remote_acp(crate::remote_acp_requirements(transport));
        fixture
    }

    pub(crate) fn require_harness_rpc_policy(&mut self, policy: HarnessRpcPolicy) {
        self.requirements = self.requirements.clone().with_harness_rpc_policy(policy);
    }

    pub(crate) fn bind_harness_configuration(&mut self, posture: HarnessConfigurationPosture) {
        self.instance = self
            .instance
            .clone()
            .with_harness_configuration_posture(posture);
        self.requirements = self
            .requirements
            .clone()
            .with_harness_configuration_posture(posture);
    }

    pub(crate) fn preflight(&self) -> Result<PreflightPlan, PreflightFailure> {
        preflight(&self.context(), &self.requirements)
    }

    pub(crate) fn context(&self) -> PreflightContext<'_> {
        PreflightContext::new(
            &self.driver,
            &self.instance,
            &self.access_profile,
            &self.access_status,
            self.available_services.iter().copied(),
        )
        .with_model_route(&self.route)
    }

    pub(crate) const fn driver(&self) -> &DriverDescriptor {
        &self.driver
    }

    pub(crate) const fn instance(&self) -> &ConfiguredInstance {
        &self.instance
    }
}

pub(crate) fn restrictive_rpc_policy() -> HarnessRpcPolicy {
    HarnessRpcPolicy::restrictive(HarnessSchedulingBounds::new(
        NonZeroU32::new(1).unwrap(),
        NonZeroU32::new(2).unwrap(),
        NonZeroU32::new(1).unwrap(),
        NonZeroU32::new(1).unwrap(),
    ))
}

fn extension_namespace() -> ExtensionNamespace {
    valid(ExtensionNamespace::new, "fixture.profile/v1")
}

fn valid<T, E>(constructor: impl FnOnce(String) -> Result<T, E>, value: &str) -> T
where
    E: std::fmt::Debug,
{
    constructor(value.to_owned()).expect("static profile fixture text must be valid")
}
