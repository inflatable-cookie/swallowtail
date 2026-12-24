//! Builds the validated preflight plan and bound open request for one fresh
//! Claude Agent SDK sidecar session.

use super::super::driver::{ACCESS_NAMESPACE, ENDPOINT_AUDIENCE};
use super::super::selection::{
    claude_agent_sdk_native_binding, claude_agent_sdk_node_binding,
    claude_agent_sdk_package_binding, claude_agent_sdk_sidecar_binding,
    claude_agent_sdk_wire_binding, incremental_text_binding, incremental_text_claim,
    incremental_text_pair, preparation_pair_is_qualified, trusted_project_binding,
    trusted_project_claim, trusted_project_pair,
};
use super::super::{
    CLAUDE_AGENT_SDK_NODE_RUNTIME, CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG, CLAUDE_AGENT_SDK_WIRE,
};
use super::{ClaudeAgentSdkPreparedSession, ClaudeAgentSdkSessionPreparation, preparation_failure};
use std::num::NonZeroU32;
use swallowtail_core::{
    AccessProfile, AccessRequirement, AccessStatus, CancellationScope, Capability,
    CapabilityConstraint, CapabilityProfile, CapabilityRequirement, ConfiguredInstanceBuilder,
    CredentialMechanism, CredentialState, DriverRole, EndpointAudience, EndpointAuthorization,
    EntitlementMetering, EntitlementState, ExecutionLayer, ExtensionNamespace,
    HarnessConfigurationPosture, HarnessConfigurationSource, HarnessIsolation, HarnessRpcPolicy,
    HarnessSchedulingBounds, HostServiceKind, InstanceOwnership, InstancePolicyId,
    OperationRequirements, OperationShape, ProtocolFacadeId, ResourceAccess,
    ResourceRepresentation, RuntimeReadiness, SessionAccessPolicy, SessionProviderStatePolicy,
    SupportAuthority,
};
use swallowtail_runtime::{OpenSessionRequest, PreparationFailure, SessionOptions};

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub(super) fn prepare(
    mut input: ClaudeAgentSdkSessionPreparation,
    options: SessionOptions,
) -> Result<ClaudeAgentSdkPreparedSession, PreparationFailure> {
    if options.harness_mode().is_some()
        || options.developer_instructions().is_some()
        || options.idioms().is_some()
        || options.tools().len() != 0
    {
        return Err(preparation_failure(
            swallowtail_runtime::PreparationStage::Preflight,
            "swallowtail.claude-agent.sdk.preparation.unsupported_options",
            "Claude Agent SDK preparation admits only portable reasoning mode in session options",
        ));
    }
    if let Some(mode) = options.reasoning_mode() {
        let parsed = crate::sdk::profile::ClaudeAgentSdkEffort::parse(mode.as_str())?;
        if let Some(existing) = input.profile.effort()
            && existing != parsed
        {
            return Err(preparation_failure(
                swallowtail_runtime::PreparationStage::Preflight,
                "swallowtail.claude-agent.sdk.preparation.effort_conflict",
                "Claude Agent SDK session reasoning mode conflicts with the profile effort",
            ));
        }
        input.profile = input.profile.with_effort(parsed);
    }
    input.profile.trusted_project = input.trusted_project;
    if let Some((code, message)) = crate::sdk::profile::registered_only_shape_error(
        &input.profile,
        input.registered_tools.is_some(),
        !input.mcp_servers.is_empty(),
    ) {
        return Err(preparation_failure(
            swallowtail_runtime::PreparationStage::Preflight,
            code,
            message,
        ));
    }
    let package_native_pair = input.package_native_pair;
    if !preparation_pair_is_qualified(package_native_pair) {
        return Err(preparation_failure(
            swallowtail_runtime::PreparationStage::Preflight,
            "swallowtail.claude-agent.sdk.preparation.package_native_pair_unqualified",
            "Claude Agent SDK preparation requires one exact maintained package/native pair",
        ));
    }
    if input.incremental_text
        && !incremental_text_pair(
            package_native_pair.package_version(),
            package_native_pair.native_version(),
        )
    {
        return Err(preparation_failure(
            swallowtail_runtime::PreparationStage::Preflight,
            "swallowtail.claude-agent.sdk.preparation.incremental_text_unsupported",
            "Claude Agent SDK incremental text requires SDK 0.3.337 with native 2.1.337",
        ));
    }
    if input.trusted_project
        && !trusted_project_pair(
            package_native_pair.package_version(),
            package_native_pair.native_version(),
        )
    {
        return Err(preparation_failure(
            swallowtail_runtime::PreparationStage::Preflight,
            "swallowtail.claude-agent.sdk.preparation.trusted_project_unsupported",
            "Claude Agent SDK trusted-project selection requires SDK 0.3.337 with native 2.1.337",
        ));
    }
    input.profile.incremental_text = input.incremental_text;
    // The admitted tool set, or the registered-only explicit lease, decides
    // the access this plan asks for. A write lease without a matching host
    // grant fails at open, so no write reaches a read-only working resource.
    let resource_access = input.profile.resource_access();
    let mut capability_requirements = vec![
        CapabilityRequirement::new(Capability::InteractiveSession, []),
        CapabilityRequirement::new(Capability::StreamingEvents, []),
        CapabilityRequirement::new(Capability::UsageReporting, []),
        CapabilityRequirement::new(Capability::ToolCalls, []),
        CapabilityRequirement::new(
            Capability::Interruption,
            [CapabilityConstraint::CancellationScope(
                CancellationScope::ActiveTurn,
            )],
        ),
        CapabilityRequirement::new(
            Capability::WorkingResource,
            [
                CapabilityConstraint::ResourceAccess(resource_access),
                CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
            ],
        ),
    ];
    if input.profile.persist_session() {
        capability_requirements.push(CapabilityRequirement::new(Capability::Resume, []));
        capability_requirements.push(CapabilityRequirement::new(
            Capability::ProviderDurableRetention,
            [],
        ));
    }
    if let Some(mode) = options.reasoning_mode() {
        capability_requirements.push(CapabilityRequirement::new(
            Capability::ReasoningSelection,
            [CapabilityConstraint::ReasoningMode(mode.clone())],
        ));
    }
    let capabilities = CapabilityProfile::new(capability_requirements.clone());
    let versions = [
        claude_agent_sdk_package_binding(package_native_pair.package_version()),
        claude_agent_sdk_native_binding(package_native_pair.native_version()),
        claude_agent_sdk_node_binding(CLAUDE_AGENT_SDK_NODE_RUNTIME),
        claude_agent_sdk_wire_binding(CLAUDE_AGENT_SDK_WIRE),
        claude_agent_sdk_sidecar_binding(CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG),
    ];
    let mut versions = versions
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .expect("static SDK sidecar version bindings are valid");
    let one = NonZeroU32::new(1).expect("one is non-zero");
    let configuration_posture = if input.profile.trusted_project {
        HarnessConfigurationPosture::Ambient
    } else {
        HarnessConfigurationPosture::ProviderSuppressed
    };
    let rpc_policy = if input.profile.trusted_project {
        HarnessRpcPolicy::restrictive(HarnessSchedulingBounds::new(one, one, one, one))
            .with_configuration_sources([
                HarnessConfigurationSource::Skills,
                HarnessConfigurationSource::ContextFiles,
            ])
    } else {
        HarnessRpcPolicy::restrictive(HarnessSchedulingBounds::new(one, one, one, one))
    };
    let mut descriptor = super::super::claude_agent_sdk_descriptor();
    if input.profile.incremental_text {
        versions.push(incremental_text_binding());
        descriptor = descriptor.with_interface_compatibility(incremental_text_claim());
    }
    if input.profile.trusted_project {
        versions.push(trusted_project_binding());
        descriptor = descriptor.with_interface_compatibility(trusted_project_claim());
    }
    let instance = ConfiguredInstanceBuilder {
        id: input.instance_id.clone(),
        revision: input.instance_revision,
        driver_id: descriptor.identity().id().clone(),
        execution_host_id: input.execution_host_id.clone(),
        target_reference: input.target,
        ownership: InstanceOwnership::HostOwnedEphemeral,
        access_profile_id: input.access_profile_id.clone(),
        support_authority: SupportAuthority::IntegrationMaintainerSupported,
        protocol_facade_id: ProtocolFacadeId::new("claude-agent-sdk-jsonl-v1")
            .expect("static facade is valid"),
        policy_id: InstancePolicyId::new(instance_policy_id(
            resource_access,
            input.profile.trusted_project,
        ))
        .expect("static policy is valid"),
        capabilities: capabilities.clone(),
    }
    .build()
    .with_interface_versions(versions.clone())
    .with_harness_configuration_posture(configuration_posture)
    .with_harness_rpc_policy(rpc_policy.clone());
    let route = swallowtail_core::ModelRoute::new(
        input.route_id,
        input.route_revision,
        input.instance_id,
        input.model,
        capabilities,
    );
    let access = AccessProfile::new(
        input.access_profile_id.clone(),
        CredentialMechanism::ProviderSpecific(
            ExtensionNamespace::new(ACCESS_NAMESPACE).expect("static namespace"),
        ),
        EntitlementMetering::Unknown,
        EndpointAudience::new(ENDPOINT_AUDIENCE).expect("static audience"),
        SupportAuthority::IntegrationMaintainerSupported,
    )
    .with_credential_reference(input.credential.clone());
    let status = AccessStatus::new(
        input.access_profile_id,
        CredentialState::Ready,
        EntitlementState::Unknown,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::IntegrationMaintainerSupported,
    );
    let services = [
        HostServiceKind::Task,
        HostServiceKind::Process,
        HostServiceKind::Credential,
        HostServiceKind::WorkingResource,
        HostServiceKind::Time,
    ];
    let provider_state_policy = if input.profile.persist_session() {
        SessionProviderStatePolicy::DurableProviderSessionPreserved
    } else {
        SessionProviderStatePolicy::Prohibited
    };
    let requirements = OperationRequirements::new(
        ExecutionLayer::HarnessInteraction,
        OperationShape::InteractiveSession,
        DriverRole::InteractiveSession,
        input.execution_host_id.clone(),
        AccessRequirement::new(access.id().clone())
            .with_credential_states([CredentialState::Ready])
            .with_entitlement_states([EntitlementState::Unknown])
            .with_endpoint_authorizations([EndpointAuthorization::Allowed])
            .with_runtime_readiness([RuntimeReadiness::Ready])
            .with_support_authorities([SupportAuthority::IntegrationMaintainerSupported]),
    )
    .with_ownership_modes([InstanceOwnership::HostOwnedEphemeral])
    .with_host_services(services)
    .with_capabilities(capability_requirements)
    .with_harness_isolation(HarnessIsolation::AmbientHost)
    .with_harness_configuration_posture(configuration_posture)
    .with_interface_versions(versions)
    .with_harness_rpc_policy(rpc_policy)
    .with_session_access_policy(SessionAccessPolicy::ambient_harness(resource_access))
    .with_session_provider_state_policy(provider_state_policy)
    .require_model_route();
    let plan = swallowtail_runtime::build_plan(
        &descriptor,
        &instance,
        Some(&route),
        &requirements,
        &access,
        &status,
        services,
    )?;
    let request = OpenSessionRequest::from_plan(
        &plan,
        input.request_id,
        input.working_resource,
        Some(input.deadline),
    )?
    .with_options(options);
    Ok(super::build_prepared(
        plan,
        request,
        input.environment,
        input.credential,
        input.profile,
        input.mcp_servers,
        input.registered_tools,
        input.selected_skill,
    ))
}

/// The instance policy the admitted tool set and configuration selection imply.
/// A restricted read-only profile keeps the exact `v0.4.0` identifier, so the
/// default plan is unchanged.
const fn instance_policy_id(
    resource_access: ResourceAccess,
    trusted_project: bool,
) -> &'static str {
    match (resource_access, trusted_project) {
        (ResourceAccess::ReadWrite, true) => "claude-agent-sdk-trusted-project-read-write",
        (_, true) => "claude-agent-sdk-trusted-project-read",
        (ResourceAccess::ReadWrite, false) => "claude-agent-sdk-ambient-read-write",
        (_, false) => "claude-agent-sdk-ambient-read",
    }
}
