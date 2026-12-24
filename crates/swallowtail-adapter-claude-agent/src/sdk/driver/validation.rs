use super::SDK_DRIVER_ID;
use crate::sdk::failure::{failure, unsupported};
use swallowtail_core::{
    CancellationScope, Capability, CapabilityConstraint, CredentialMechanism, DriverRole,
    HarnessBackgroundAction, HarnessConfigurationPosture, HarnessConfigurationSource,
    HarnessIsolation, HostServiceKind, InstanceOwnership, PreflightPlan, ResourceRepresentation,
    SessionAccessPolicy, SessionProviderStatePolicy,
};
use swallowtail_runtime::{
    HostServices, OpenSessionRequest, ResumeSessionRequest, RuntimeFailure, TurnRequest,
    validate_session_plan_agreement,
};

pub(crate) const ACCESS_NAMESPACE: &str = "claude/delegated-subscription-auth";
pub(crate) const ENDPOINT_AUDIENCE: &str = "claude-agent-sdk";

pub(super) fn validate_session_profile_shape(
    profile: crate::sdk::profile::ClaudeAgentSdkSessionProfile,
    registered: Option<&crate::sdk::registered_tool::ClaudeAgentSdkRegisteredToolBinding>,
    mcp_servers: &[crate::sdk::mcp::ClaudeAgentSdkMcpServer],
) -> Result<(), RuntimeFailure> {
    if let Some((code, message)) = crate::sdk::profile::registered_only_shape_error(
        &profile,
        registered.is_some(),
        !mcp_servers.is_empty(),
    ) {
        return Err(failure(code, message));
    }
    Ok(())
}

pub(super) fn validate_open(
    plan: &PreflightPlan,
    request: &OpenSessionRequest,
    services: &HostServices,
    credential: &swallowtail_core::CredentialRef,
    profile: crate::sdk::profile::ClaudeAgentSdkSessionProfile,
) -> Result<(), RuntimeFailure> {
    // A platform that cannot prove descendant-tree ownership is unsupported
    // for this route, not best-effort.
    if !crate::sdk::claude_agent_sdk_platform_supported() {
        return Err(unsupported("this execution host platform"));
    }
    if plan.driver_identity().id().as_str() != SDK_DRIVER_ID {
        return Err(plan_mismatch("driver"));
    }
    crate::sdk::selection::validate_claude_agent_sdk_plan_versions(
        plan,
        profile.incremental_text,
        profile.trusted_project,
    )?;
    services.require_execution_host(plan.execution_host_id())?;
    for (service, present) in [
        (HostServiceKind::Task, services.task().is_some()),
        (HostServiceKind::Process, services.process().is_some()),
        (HostServiceKind::Credential, services.credential().is_some()),
        (
            HostServiceKind::WorkingResource,
            services.working_resource().is_some(),
        ),
        (HostServiceKind::Time, services.time().is_some()),
    ] {
        if !plan
            .requirements()
            .host_services()
            .any(|required| required == service)
            || !present
        {
            return Err(plan_mismatch("host service"));
        }
    }
    if plan.ownership() != InstanceOwnership::HostOwnedEphemeral {
        return Err(plan_mismatch("instance ownership"));
    }
    match plan.credential_mechanism() {
        CredentialMechanism::ProviderSpecific(namespace)
            if namespace.as_str() == ACCESS_NAMESPACE => {}
        _ => return Err(plan_mismatch("delegated subscription access")),
    }
    if plan.credential_reference() != Some(credential)
        || plan.endpoint_audience().as_str() != ENDPOINT_AUDIENCE
    {
        return Err(plan_mismatch("access profile"));
    }
    validate_configuration_posture(plan, profile.trusted_project)?;
    if plan.requirements().driver_role() != DriverRole::InteractiveSession {
        return Err(plan_mismatch("driver role"));
    }
    if plan.model_route_id().is_none() || plan.model_id().is_none() {
        return Err(plan_mismatch("model route"));
    }
    validate_session_plan_agreement(plan, request.plan_agreement())?;
    // The driver's admitted tool set, or the registered-only explicit lease,
    // and the plan's resource access are one decision. A write profile
    // opened against a read-only plan is refused here, before a credential,
    // a lease, a process, or the sidecar exists.
    let resource_access = profile.resource_access();
    if request.access_policy() != &SessionAccessPolicy::ambient_harness(resource_access)
        || plan.requirements().harness_isolation() != Some(HarnessIsolation::AmbientHost)
    {
        return Err(plan_mismatch("ambient resource access"));
    }
    let expected_provider_state_policy = if profile.persist_session() {
        SessionProviderStatePolicy::DurableProviderSessionPreserved
    } else {
        SessionProviderStatePolicy::Prohibited
    };
    if request.provider_state_policy() != Some(expected_provider_state_policy) {
        return Err(plan_mismatch("provider-state policy"));
    }
    if request.working_resource().is_none() {
        return Err(unsupported("resource-free session"));
    }
    // Open, startup, and every provider await are raced against this bound.
    if request.deadline().is_none() {
        return Err(unsupported("session open without a host deadline"));
    }
    if has_unsupported_options(request.options()) {
        return Err(unsupported("session options"));
    }
    validate_reasoning_plan(plan, request.options())?;
    let _ = resolve_effective_profile(profile, request.options())?;
    require_capability(plan, Capability::InteractiveSession)?;
    require_capability(plan, Capability::StreamingEvents)?;
    require_capability(plan, Capability::UsageReporting)?;
    require_capability(plan, Capability::ToolCalls)?;
    require_constraint(
        plan,
        Capability::Interruption,
        CapabilityConstraint::CancellationScope(CancellationScope::ActiveTurn),
    )?;
    require_constraint(
        plan,
        Capability::WorkingResource,
        CapabilityConstraint::ResourceAccess(resource_access),
    )?;
    require_constraint(
        plan,
        Capability::WorkingResource,
        CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
    )?;
    if profile.persist_session() {
        require_capability(plan, Capability::Resume)?;
        require_capability(plan, Capability::ProviderDurableRetention)?;
    }
    Ok(())
}

pub(super) fn validate_resume(
    plan: &PreflightPlan,
    request: &ResumeSessionRequest,
    services: &HostServices,
    credential: &swallowtail_core::CredentialRef,
    profile: crate::sdk::profile::ClaudeAgentSdkSessionProfile,
    resume_session_at: Option<&str>,
) -> Result<(), RuntimeFailure> {
    if !profile.persist_session() {
        return Err(failure(
            "swallowtail.claude-agent.sdk.resume_persistence_disabled",
            "Claude Agent SDK session persistence is disabled for this profile",
        ));
    }
    let open = OpenSessionRequest::from_plan(
        plan,
        request.request_id().clone(),
        request.working_resource().clone(),
        request.deadline(),
    )
    .map(|open| open.with_options(request.options().clone()))
    .map_err(|_| plan_mismatch("resume request"))?;
    validate_open(plan, &open, services, credential, profile)?;
    if !request.resume_binding().matches_attachment(
        plan,
        request.working_resource(),
        request.access_policy(),
    ) {
        return Err(failure(
            "swallowtail.claude-agent.sdk.resume_binding_mismatch",
            "Claude Agent SDK resume binding does not match the prepared route, host, resource, or access policy",
        ));
    }
    if let Some(boundary) = resume_session_at
        && (boundary.is_empty() || boundary.len() > 256 || boundary.chars().any(char::is_control))
    {
        return Err(failure(
            "swallowtail.claude-agent.sdk.resume_boundary_invalid",
            "Claude Agent SDK resume message boundary is empty or outside its bound",
        ));
    }
    Ok(())
}

pub(super) fn validate_turn(request: &TurnRequest) -> Result<(), RuntimeFailure> {
    if request.deadline().is_none() {
        return Err(unsupported("turn without a host deadline"));
    }
    if request.attachments().len() != 0 || request.structured_output().is_some() {
        return Err(unsupported("turn attachments or structured output"));
    }
    Ok(())
}

fn validate_configuration_posture(
    plan: &PreflightPlan,
    trusted_project: bool,
) -> Result<(), RuntimeFailure> {
    let expected_posture = if trusted_project {
        HarnessConfigurationPosture::Ambient
    } else {
        HarnessConfigurationPosture::ProviderSuppressed
    };
    if plan.harness_configuration_posture() != Some(expected_posture) {
        return Err(plan_mismatch("harness configuration posture"));
    }
    let policy = plan
        .harness_rpc_policy()
        .ok_or_else(|| plan_mismatch("harness RPC policy"))?;
    let bounds = policy.scheduling();
    if bounds.maximum_active_operations().get() != 1
        || bounds.maximum_pending_steering().get() != 1
        || bounds.maximum_pending_follow_up().get() != 1
    {
        return Err(plan_mismatch("harness scheduling policy"));
    }
    for (source, expected) in [
        (HarnessConfigurationSource::Extensions, false),
        (HarnessConfigurationSource::Skills, trusted_project),
        (HarnessConfigurationSource::PromptTemplates, false),
        (HarnessConfigurationSource::ContextFiles, trusted_project),
    ] {
        if policy.permits_configuration_source(source) != expected {
            return Err(plan_mismatch("configuration source policy"));
        }
    }
    for action in [
        HarnessBackgroundAction::UpdateCheck,
        HarnessBackgroundAction::Telemetry,
        HarnessBackgroundAction::PackageMutation,
        HarnessBackgroundAction::AutomaticRetry,
    ] {
        if policy.permits_background_action(action) {
            return Err(plan_mismatch("disabled background action"));
        }
    }
    Ok(())
}

fn validate_reasoning_plan(
    plan: &PreflightPlan,
    options: &swallowtail_runtime::SessionOptions,
) -> Result<(), RuntimeFailure> {
    let requirements = plan
        .requirements()
        .capabilities()
        .filter(|required| required.capability() == Capability::ReasoningSelection)
        .collect::<Vec<_>>();
    match (requirements.as_slice(), options.reasoning_mode()) {
        ([], None) => Ok(()),
        ([requirement], Some(mode)) => {
            let constraints = requirement.constraints().collect::<Vec<_>>();
            if constraints == [&CapabilityConstraint::ReasoningMode(mode.clone())] {
                Ok(())
            } else {
                Err(plan_mismatch("reasoning selection"))
            }
        }
        _ => Err(plan_mismatch("reasoning selection")),
    }
}

pub(super) fn resolve_effective_profile(
    profile: crate::sdk::profile::ClaudeAgentSdkSessionProfile,
    options: &swallowtail_runtime::SessionOptions,
) -> Result<crate::sdk::profile::ClaudeAgentSdkSessionProfile, RuntimeFailure> {
    let Some(mode) = options.reasoning_mode() else {
        return Ok(profile);
    };
    let parsed = crate::sdk::profile::ClaudeAgentSdkEffort::parse(mode.as_str())
        .map_err(|error| RuntimeFailure::new(error.diagnostic().safe().clone()))?;
    if let Some(existing) = profile.effort()
        && existing != parsed
    {
        return Err(failure(
            "swallowtail.claude-agent.sdk.effort_conflict",
            "Claude Agent SDK session reasoning mode conflicts with the profile effort",
        ));
    }
    Ok(profile.with_effort(parsed))
}

fn has_unsupported_options(options: &swallowtail_runtime::SessionOptions) -> bool {
    options.harness_mode().is_some()
        || options.developer_instructions().is_some()
        || options.idioms().is_some()
        || options.tools().len() != 0
}

fn require_capability(plan: &PreflightPlan, capability: Capability) -> Result<(), RuntimeFailure> {
    if plan
        .requirements()
        .capabilities()
        .any(|required| required.capability() == capability)
    {
        Ok(())
    } else {
        Err(plan_mismatch("capability"))
    }
}

fn require_constraint(
    plan: &PreflightPlan,
    capability: Capability,
    constraint: CapabilityConstraint,
) -> Result<(), RuntimeFailure> {
    if plan.requirements().capabilities().any(|required| {
        required.capability() == capability
            && required
                .constraints()
                .any(|required| required == &constraint)
    }) {
        Ok(())
    } else {
        Err(plan_mismatch("capability constraint"))
    }
}

fn plan_mismatch(dimension: &str) -> RuntimeFailure {
    failure(
        "swallowtail.claude-agent.sdk.request_plan_mismatch",
        format!("Claude Agent SDK sidecar request does not match its preflight-bound {dimension}"),
    )
}
