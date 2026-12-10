//! A resume binding exports only under a plan matching the one which issued or
//! accepted it (Contract 017).

#![allow(
    clippy::expect_used,
    reason = "tests assert on fixed fixture construction"
)]

use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessRequirement, AccessStatus, AdapterId, AdapterIdentity,
    AdapterVersion, CapabilityProfile, ConfiguredInstanceBuilder, ConfiguredInstanceId,
    CredentialMechanism, CredentialState, DriverDescriptor, DriverRole, EndpointAudience,
    EndpointAuthorization, EntitlementMetering, EntitlementState, ExecutionHostId, ExecutionLayer,
    InstanceOwnership, InstancePolicyId, InstanceRevision, InstanceTargetRef, IntegrationFamilyId,
    ModelId, ModelRoute, ModelRouteId, ModelRouteRevision, OperationRequirements, OperationShape,
    PreflightContext, PreflightPlan, ProtocolFacadeId, ProviderSessionBindingOrigin,
    ResourceAccess, RuntimeReadiness, SessionAccessPolicy, SessionProviderStatePolicy, SessionRef,
    SupportAuthority, TransportFamilyId, preflight,
};
use swallowtail_runtime::{
    SessionResumeBinding, SessionResumeBindingPersistenceFailureKind, WorkingResourceRef,
};

fn plan(revision: &str) -> PreflightPlan {
    let driver = DriverDescriptor::new(
        AdapterIdentity::new(
            AdapterId::new("fixture.adapter").expect("adapter id"),
            AdapterVersion::new("0.0.0").expect("adapter version"),
        ),
        IntegrationFamilyId::new("fixture").expect("family"),
        TransportFamilyId::new("fixture").expect("transport"),
    )
    .with_roles([DriverRole::InteractiveSession])
    .with_execution_layers([ExecutionLayer::HarnessInteraction])
    .with_operation_shapes([OperationShape::InteractiveSession]);
    let instance = ConfiguredInstanceBuilder {
        id: ConfiguredInstanceId::new("fixture.instance").expect("instance id"),
        revision: InstanceRevision::new(revision).expect("revision"),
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
    .build();
    let route = ModelRoute::new(
        ModelRouteId::new("fixture.route").expect("route id"),
        ModelRouteRevision::new("1").expect("route revision"),
        instance.id().clone(),
        ModelId::new("fixture-model").expect("model id"),
        CapabilityProfile::new([]),
    );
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
    let requirements = OperationRequirements::new(
        ExecutionLayer::HarnessInteraction,
        OperationShape::InteractiveSession,
        DriverRole::InteractiveSession,
        instance.execution_host_id().clone(),
        AccessRequirement::new(access.id().clone())
            .with_credential_states([CredentialState::Ready])
            .with_entitlement_states([EntitlementState::Available])
            .with_endpoint_authorizations([EndpointAuthorization::Allowed])
            .with_runtime_readiness([RuntimeReadiness::Ready])
            .with_support_authorities([SupportAuthority::ProviderSupported]),
    )
    .with_ownership_modes([InstanceOwnership::ExternalAttached])
    .with_session_access_policy(policy())
    .with_session_provider_state_policy(SessionProviderStatePolicy::Prohibited)
    .require_model_route();
    preflight(
        &PreflightContext::new(&driver, &instance, &access, &status, []).with_model_route(&route),
        &requirements,
    )
    .expect("fixture preflight passes")
}

fn policy() -> SessionAccessPolicy {
    SessionAccessPolicy::ambient_harness(ResourceAccess::Read)
}

fn provider_ref() -> SessionRef {
    SessionRef::new("provider/private/thread").expect("provider ref")
}

fn resource() -> WorkingResourceRef {
    WorkingResourceRef::new("fixture.resource").expect("resource")
}

#[test]
fn export_refuses_a_plan_for_another_instance_revision() {
    let issuing = plan("1");
    let newer = plan("2");
    for binding in [
        SessionResumeBinding::new(&issuing, provider_ref(), resource(), policy()),
        SessionResumeBinding::resource_free(&issuing, provider_ref(), policy()),
    ] {
        let failure = binding
            .export_persisted(&newer)
            .expect_err("a plan which never issued the binding cannot export it");
        assert_eq!(
            failure.kind(),
            SessionResumeBindingPersistenceFailureKind::AttachmentMismatch
        );
        binding
            .export_persisted(&issuing)
            .expect("the issuing plan exports");
    }
}

#[test]
fn a_restored_binding_exports_the_same_record() {
    let issuing = plan("1");
    let record = SessionResumeBinding::new(&issuing, provider_ref(), resource(), policy())
        .export_persisted(&issuing)
        .expect("export");

    let restored =
        SessionResumeBinding::restore_persisted(&record, &issuing, &resource(), &policy())
            .expect("restore");

    assert_eq!(
        restored
            .export_persisted(&issuing)
            .expect("re-export")
            .as_bytes(),
        record.as_bytes()
    );
    restored
        .export_persisted(&plan("2"))
        .expect_err("a restored binding stays bound to its record's plan");
}

#[test]
fn acceptance_moves_the_binding_to_the_accepting_plan_and_keeps_its_origin() {
    let issuing = plan("1");
    let accepting = plan("2");
    let binding = SessionResumeBinding::new(&issuing, provider_ref(), resource(), policy());

    let accepted = binding
        .accepted_by(&accepting)
        .expect("same instance, host and model");

    assert_eq!(accepted.origin(), ProviderSessionBindingOrigin::Created);
    accepted
        .export_persisted(&accepting)
        .expect("the accepting plan exports");
    accepted
        .export_persisted(&issuing)
        .expect_err("the earlier plan no longer matches");
}

#[test]
fn debug_output_keeps_the_provider_reference_redacted() {
    let binding = SessionResumeBinding::new(&plan("1"), provider_ref(), resource(), policy());

    assert!(!format!("{binding:?}").contains("provider/private/thread"));
    assert_eq!(binding.origin(), ProviderSessionBindingOrigin::Created);
}
