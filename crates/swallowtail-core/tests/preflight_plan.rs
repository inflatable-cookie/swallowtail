//! Public-entry-point behavior of `preflight` and stale-plan revalidation.

#![allow(
    clippy::expect_used,
    reason = "tests assert on fixed fixture construction"
)]

use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessRequirement, AccessStatus, AdapterId, AdapterIdentity,
    AdapterVersion, CapabilityProfile, ConfiguredInstance, ConfiguredInstanceBuilder,
    ConfiguredInstanceId, CredentialMechanism, CredentialState, DriverDescriptor, DriverRole,
    EndpointAudience, EndpointAuthorization, EntitlementMetering, EntitlementState,
    ExecutionHostId, ExecutionLayer, InstanceOwnership, InstancePolicyId, InstanceRevision,
    InstanceTargetRef, IntegrationFamilyId, InterfaceBehaviorRevision, InterfaceCompatibilityClaim,
    InterfaceCompatibilityClaimId, InterfaceNewerVersionPosture, InterfaceSupportStatus,
    InterfaceVersion, InterfaceVersionAxis, InterfaceVersionBinding, InterfaceVersionScheme,
    InterfaceVersionSegment, OperationRequirements, OperationShape, PreflightContext,
    PreflightDimension, ProtocolFacadeId, RuntimeReadiness, SupportAuthority, TransportFamilyId,
    preflight,
};

fn binding(version: &str) -> InterfaceVersionBinding {
    InterfaceVersionBinding::new(
        InterfaceVersionAxis::new("fixture.axis").expect("axis"),
        InterfaceVersion::new(version).expect("version"),
    )
}

struct Fixture {
    driver: DriverDescriptor,
    instance: ConfiguredInstance,
    access: AccessProfile,
    status: AccessStatus,
}

impl Fixture {
    fn new() -> Self {
        let claim = InterfaceCompatibilityClaim::new(
            InterfaceCompatibilityClaimId::new("fixture.claim").expect("claim id"),
            InterfaceVersionAxis::new("fixture.axis").expect("axis"),
            InterfaceVersionScheme::Semantic,
            InterfaceNewerVersionPosture::QualifiedOnly,
            [InterfaceVersionSegment::new(
                InterfaceVersion::new("1.0.0").expect("version"),
                InterfaceVersion::new("2.0.0").expect("version"),
                InterfaceBehaviorRevision::new("fixture.behavior").expect("revision"),
                InterfaceSupportStatus::Maintained,
            )],
            [],
        )
        .expect("claim");
        let driver = DriverDescriptor::new(
            AdapterIdentity::new(
                AdapterId::new("fixture.adapter").expect("adapter id"),
                AdapterVersion::new("0.0.0").expect("adapter version"),
            ),
            IntegrationFamilyId::new("fixture").expect("family"),
            TransportFamilyId::new("fixture").expect("transport"),
        )
        .with_roles([DriverRole::StructuredRun])
        .with_execution_layers([ExecutionLayer::DirectModelInference])
        .with_operation_shapes([OperationShape::StructuredRun])
        .with_interface_compatibility(claim);
        let instance = ConfiguredInstanceBuilder {
            id: ConfiguredInstanceId::new("fixture.instance").expect("instance id"),
            revision: InstanceRevision::new("1").expect("revision"),
            driver_id: AdapterId::new("fixture.adapter").expect("adapter id"),
            execution_host_id: ExecutionHostId::new("fixture.host").expect("host id"),
            target_reference: InstanceTargetRef::new("fixture.target").expect("target"),
            ownership: InstanceOwnership::ExternalAttached,
            access_profile_id: AccessProfileId::new("fixture.access").expect("access id"),
            support_authority: SupportAuthority::ProviderSupported,
            protocol_facade_id: ProtocolFacadeId::new("fixture.facade").expect("facade"),
            policy_id: InstancePolicyId::new("fixture.policy").expect("policy"),
            capabilities: CapabilityProfile::new([]),
        }
        .build()
        .with_interface_versions([binding("1.0.0")]);
        let access = AccessProfile::new(
            AccessProfileId::new("fixture.access").expect("access id"),
            CredentialMechanism::Unauthenticated,
            EntitlementMetering::LocalCompute,
            EndpointAudience::new("fixture.audience").expect("audience"),
            SupportAuthority::ProviderSupported,
        );
        let status = AccessStatus::new(
            AccessProfileId::new("fixture.access").expect("access id"),
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            SupportAuthority::ProviderSupported,
        );
        Self {
            driver,
            instance,
            access,
            status,
        }
    }

    fn requirements(&self) -> OperationRequirements {
        OperationRequirements::new(
            ExecutionLayer::DirectModelInference,
            OperationShape::StructuredRun,
            DriverRole::StructuredRun,
            self.instance.execution_host_id().clone(),
            AccessRequirement::new(self.access.id().clone())
                .with_credential_states([CredentialState::Ready])
                .with_entitlement_states([EntitlementState::Available])
                .with_endpoint_authorizations([EndpointAuthorization::Allowed])
                .with_runtime_readiness([RuntimeReadiness::Ready])
                .with_support_authorities([SupportAuthority::ProviderSupported]),
        )
        .with_ownership_modes([InstanceOwnership::ExternalAttached])
    }

    fn context(&self) -> PreflightContext<'_> {
        PreflightContext::new(&self.driver, &self.instance, &self.access, &self.status, [])
    }
}

#[test]
fn an_instance_with_two_versions_on_one_axis_is_rejected() {
    let mut fixture = Fixture::new();
    fixture.instance = fixture
        .instance
        .clone()
        .with_interface_versions([binding("1.0.0"), binding("2.0.0")]);

    let failure = preflight(
        &fixture.context(),
        &fixture
            .requirements()
            .with_interface_versions([binding("1.0.0")]),
    )
    .expect_err("conflicting observations name no exact point");

    assert_eq!(failure.dimension(), PreflightDimension::InterfaceVersion);
}

#[test]
fn requirements_with_two_versions_on_one_axis_are_rejected() {
    let fixture = Fixture::new();

    let failure = preflight(
        &fixture.context(),
        &fixture
            .requirements()
            .with_interface_versions([binding("1.0.0"), binding("2.0.0")]),
    )
    .expect_err("one operation needs one exact point per axis");

    assert_eq!(failure.dimension(), PreflightDimension::InterfaceVersion);
}

#[test]
fn a_stale_plan_names_the_dimension_that_failed_preflight() {
    let mut fixture = Fixture::new();
    let plan = preflight(&fixture.context(), &fixture.requirements()).expect("plan");
    fixture.status = AccessStatus::new(
        AccessProfileId::new("fixture.access").expect("access id"),
        CredentialState::Expired,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::ProviderSupported,
    );

    let stale = plan
        .validate_current(&fixture.context())
        .expect_err("expired credential");

    assert_eq!(stale.dimension(), PreflightDimension::Access);
}

#[test]
fn a_stale_plan_names_the_record_that_changed_while_preflight_still_passes() {
    let mut fixture = Fixture::new();
    let plan = preflight(&fixture.context(), &fixture.requirements()).expect("plan");
    plan.validate_current(&fixture.context())
        .expect("unchanged evidence stays current");
    fixture.instance = fixture
        .instance
        .clone()
        .with_interface_versions([binding("1.5.0")]);

    let stale = plan
        .validate_current(&fixture.context())
        .expect_err("instance observation changed");

    assert_eq!(stale.dimension(), PreflightDimension::Instance);
}
