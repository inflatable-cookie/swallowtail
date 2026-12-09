use swallowtail_adapter_codex::{
    CODEX_LATEST_QUALIFIED_VERSION, codex_app_server_descriptor,
    codex_bounded_workspace_access_policy, codex_bounded_workspace_capability, codex_cli_binding,
};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessRequirement, AccessStatus, Capability, CapabilityProfile,
    CapabilityRequirement, ConfiguredInstance, ConfiguredInstanceId, CredentialMechanism,
    CredentialState, DriverRole, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, ExecutionLayer, HarnessConfigurationPosture,
    HostServiceKind, InstanceOwnership, InstancePolicyId, InstanceRevision, InstanceTargetRef,
    ModelId, ModelRoute, ModelRouteId, ModelRouteRevision, OperationRequirements, OperationShape,
    PreflightContext, PreflightPlan, ProtocolFacadeId, RuntimeReadiness, SessionAccessPolicy,
    SessionProviderStatePolicy, SupportAuthority, preflight,
};

#[path = "preflight/exec.rs"]
mod exec;
#[path = "preflight/unqualified.rs"]
mod unqualified;

pub(super) const CODEX_APP_SERVER_TEST_QUALIFIED_VERSION: &str = "0.161.0";

pub(crate) use exec::{
    bind_current_exec_policy, current_exec_policy, exec_policy_for_version, plan, plan_with,
    plan_with_version, unqualified_exec_plan,
};
pub(crate) use unqualified::unqualified_app_server_plan;

pub(crate) fn app_server_plan(role: DriverRole) -> PreflightPlan {
    app_server_plan_with(role, [], [])
}

pub(crate) fn app_server_plan_with(
    role: DriverRole,
    optional_capabilities: impl IntoIterator<Item = CapabilityRequirement>,
    optional_host_services: impl IntoIterator<Item = HostServiceKind>,
) -> PreflightPlan {
    app_server_plan_for_version(
        role,
        ExecutionHostId::new("host.local").expect("host id is valid"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id is valid"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target is valid"),
        CODEX_APP_SERVER_TEST_QUALIFIED_VERSION,
        optional_capabilities,
        optional_host_services,
    )
}

pub(crate) fn app_server_plan_for(
    role: DriverRole,
    host_id: ExecutionHostId,
    instance_id: ConfiguredInstanceId,
    target: InstanceTargetRef,
    optional_capabilities: impl IntoIterator<Item = CapabilityRequirement>,
    optional_host_services: impl IntoIterator<Item = HostServiceKind>,
) -> PreflightPlan {
    app_server_plan_for_version(
        role,
        host_id,
        instance_id,
        target,
        CODEX_APP_SERVER_TEST_QUALIFIED_VERSION,
        optional_capabilities,
        optional_host_services,
    )
}

pub(crate) fn app_server_plan_for_version(
    role: DriverRole,
    host_id: ExecutionHostId,
    instance_id: ConfiguredInstanceId,
    target: InstanceTargetRef,
    version: &str,
    optional_capabilities: impl IntoIterator<Item = CapabilityRequirement>,
    optional_host_services: impl IntoIterator<Item = HostServiceKind>,
) -> PreflightPlan {
    app_server_plan_for_policy(
        role,
        host_id,
        instance_id,
        target,
        Some(version),
        Some(version),
        optional_capabilities,
        optional_host_services,
        SessionAccessPolicy::read_only(),
        [],
        true,
    )
}

/// Builds an interactive-session plan whose preflight binds no model route.
pub(crate) fn app_server_session_plan_without_model_route(
    optional_capabilities: impl IntoIterator<Item = CapabilityRequirement>,
) -> PreflightPlan {
    app_server_plan_for_policy(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id is valid"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id is valid"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target is valid"),
        Some(CODEX_APP_SERVER_TEST_QUALIFIED_VERSION),
        Some(CODEX_APP_SERVER_TEST_QUALIFIED_VERSION),
        optional_capabilities,
        [],
        SessionAccessPolicy::read_only(),
        [],
        false,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "test fixture entry point; the arguments are independent probe knobs"
)]
pub(super) fn app_server_plan_for_policy(
    role: DriverRole,
    host_id: ExecutionHostId,
    instance_id: ConfiguredInstanceId,
    target: InstanceTargetRef,
    instance_version: Option<&str>,
    required_version: Option<&str>,
    optional_capabilities: impl IntoIterator<Item = CapabilityRequirement>,
    optional_host_services: impl IntoIterator<Item = HostServiceKind>,
    access_policy: SessionAccessPolicy,
    extensions: impl IntoIterator<Item = swallowtail_core::ExtensionNamespace>,
    model_routed: bool,
) -> PreflightPlan {
    let descriptor = codex_app_server_descriptor();
    let access_id = AccessProfileId::new("access.codex").expect("access id is valid");
    let capability = if role == DriverRole::ModelCatalog {
        Capability::ModelCatalog
    } else {
        Capability::InteractiveSession
    };
    let mut capability_requirements = vec![CapabilityRequirement::new(capability, [])];
    if role == DriverRole::InteractiveSession {
        capability_requirements.extend([
            CapabilityRequirement::new(
                Capability::LoadSession,
                [
                    swallowtail_core::CapabilityConstraint::ReplayMaximumItems(16_384),
                    swallowtail_core::CapabilityConstraint::ReplayMaximumBytes(4 * 1024 * 1024),
                ],
            ),
            CapabilityRequirement::new(Capability::Resume, []),
        ]);
    }
    capability_requirements.extend(optional_capabilities);
    let mut host_services = vec![HostServiceKind::Task, HostServiceKind::Process];
    host_services.extend(optional_host_services);
    let capabilities = CapabilityProfile::new(capability_requirements.clone());
    let instance = bind_instance_version(
        swallowtail_core::ConfiguredInstanceBuilder {
            id: instance_id,
            revision: InstanceRevision::new("1").expect("revision is valid"),
            driver_id: descriptor.identity().id().clone(),
            execution_host_id: host_id.clone(),
            target_reference: target,
            ownership: InstanceOwnership::HostOwnedPersistent,
            access_profile_id: access_id.clone(),
            support_authority: SupportAuthority::ProviderSupported,
            protocol_facade_id: ProtocolFacadeId::new("codex-app-server-v2")
                .expect("facade is valid"),
            policy_id: InstancePolicyId::new("read-only-no-approval").expect("policy is valid"),
            capabilities: capabilities.clone(),
        }
        .build()
        .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient),
        instance_version,
    );
    let route = model_route("codex-app-server-model-route", &instance, capabilities);
    let (access, status) = access_state(access_id.clone());
    let requirements = bind_required_version(
        OperationRequirements::new(
            ExecutionLayer::HarnessInteraction,
            OperationShape::InteractiveSession,
            role,
            host_id,
            access_requirement(access_id),
        )
        .with_ownership_modes([InstanceOwnership::HostOwnedPersistent])
        .with_host_services(host_services.clone())
        .with_capabilities(capability_requirements)
        .with_extension_namespaces(extensions)
        .with_session_access_policy(access_policy)
        .with_session_provider_state_policy(SessionProviderStatePolicy::Prohibited)
        .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient),
        required_version,
    );
    let context = PreflightContext::new(&descriptor, &instance, &access, &status, host_services);
    if role == DriverRole::ModelCatalog || !model_routed {
        preflight(&context, &requirements).expect("app-server catalog preflight succeeds")
    } else {
        preflight(
            &context.with_model_route(&route),
            &requirements.require_model_route(),
        )
        .expect("app-server session preflight succeeds")
    }
}

pub(crate) fn bounded_workspace_plan() -> PreflightPlan {
    bounded_workspace_plan_for(
        ExecutionHostId::new("host.local").expect("host id is valid"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id is valid"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target is valid"),
    )
}

pub(crate) fn bounded_workspace_plan_for(
    host_id: ExecutionHostId,
    instance_id: ConfiguredInstanceId,
    target: InstanceTargetRef,
) -> PreflightPlan {
    bounded_workspace_plan_for_version(
        host_id,
        instance_id,
        target,
        CODEX_APP_SERVER_TEST_QUALIFIED_VERSION,
    )
}

pub(crate) fn bounded_workspace_plan_for_version(
    host_id: ExecutionHostId,
    instance_id: ConfiguredInstanceId,
    target: InstanceTargetRef,
    version: &str,
) -> PreflightPlan {
    let policy = codex_bounded_workspace_access_policy();
    let extensions = policy
        .provider_requests()
        .observed_extensions()
        .cloned()
        .collect::<Vec<_>>();
    app_server_plan_for_policy(
        DriverRole::InteractiveSession,
        host_id,
        instance_id,
        target,
        Some(version),
        Some(version),
        [codex_bounded_workspace_capability()],
        [HostServiceKind::WorkingResource],
        policy,
        extensions,
        true,
    )
}

fn bind_instance_version(
    instance: ConfiguredInstance,
    version: Option<&str>,
) -> ConfiguredInstance {
    version.map_or(instance.clone(), |version| {
        instance.with_interface_versions([
            codex_cli_binding(version).expect("fixture Codex version is valid")
        ])
    })
}

fn bind_required_version(
    requirements: OperationRequirements,
    version: Option<&str>,
) -> OperationRequirements {
    version.map_or(requirements.clone(), |version| {
        requirements.with_interface_versions([
            codex_cli_binding(version).expect("fixture Codex version is valid")
        ])
    })
}

fn model_route(
    id: &str,
    instance: &ConfiguredInstance,
    capabilities: CapabilityProfile,
) -> ModelRoute {
    ModelRoute::new(
        ModelRouteId::new(id).expect("route id is valid"),
        ModelRouteRevision::new("1").expect("route revision is valid"),
        instance.id().clone(),
        ModelId::new("gpt-5.4-mini").expect("model id is valid"),
        capabilities,
    )
}

fn access_state(access_id: AccessProfileId) -> (AccessProfile, AccessStatus) {
    let access = AccessProfile::new(
        access_id.clone(),
        CredentialMechanism::InteractiveOauth,
        EntitlementMetering::SubscriptionAllowance,
        EndpointAudience::new("codex").expect("audience is valid"),
        SupportAuthority::ProviderSupported,
    );
    let status = AccessStatus::new(
        access_id,
        CredentialState::Ready,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::ProviderSupported,
    );
    (access, status)
}

fn access_requirement(access_id: AccessProfileId) -> AccessRequirement {
    AccessRequirement::new(access_id)
        .with_credential_states([CredentialState::Ready])
        .with_entitlement_states([EntitlementState::Available])
        .with_endpoint_authorizations([EndpointAuthorization::Allowed])
        .with_runtime_readiness([RuntimeReadiness::Ready])
        .with_support_authorities([SupportAuthority::ProviderSupported])
}
