use super::{
    CodexPreparedSession, CodexPreparedSignedInTrustedProjectSession,
    CodexPreparedTrustedProjectSession, lifecycle_management_instance,
};
use crate::prepared_profile::CodexPreparedSessionKind;
use crate::prepared_profile::activity_profile::app_server_activity_profile;
use crate::prepared_profile::input::{CodexSessionProfileInput, CodexSessionProfileParts};
use crate::prepared_profile::plan::{
    CodexPreparedEvidence, build_plan, descriptor, failure, instance_with_capabilities,
    model_route, require_driver, requirements,
};
use crate::prepared_profile::session_capabilities::{
    session_capabilities, supports_harness_mode, supports_strict_turn_observation,
    supports_workspace_roots,
};
use crate::registered_tools::CodexRegisteredToolBinding;
use crate::{CodexPreparedDriver, CodexPreparedIntegration, codex_bounded_workspace_capability};
use swallowtail_core::Diagnostic;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityProfile, CapabilityRequirement, DriverRole,
    HarnessConfigurationPosture, HostServiceKind, OperationShape, ProviderApprovalPolicy,
    ResourceAccess, ResourceRepresentation, SessionProviderStatePolicy,
};
use swallowtail_runtime::{
    OpenSessionRequest, PreparationFailure, PreparationStage, ResolvedSkillBundle, RuntimeFailure,
};

/// Reports one adapter qualification failure as a preparation failure.
fn adapter_failure(error: &RuntimeFailure) -> PreparationFailure {
    PreparationFailure::new(
        PreparationStage::Preflight,
        Diagnostic::new(error.diagnostic().clone()),
    )
}

struct SessionPreparation {
    strict_turn_observation: bool,
    registered: Option<CodexRegisteredToolBinding>,
    selected_skill: Option<ResolvedSkillBundle>,
    evidence: CodexPreparedEvidence,
    request: OpenSessionRequest,
}

enum SessionPosture {
    Standard(CodexPreparedSessionKind),
    Native(ProviderApprovalPolicy),
    NativeSignedIn(ResourceAccess, ProviderApprovalPolicy),
}

pub(super) fn prepare_standard_session(
    prepared: &CodexPreparedIntegration,
    kind: CodexPreparedSessionKind,
    input: CodexSessionProfileInput,
) -> Result<CodexPreparedSession, PreparationFailure> {
    let session = prepare_session(prepared, SessionPosture::Standard(kind), input)?;
    Ok(CodexPreparedSession {
        kind,
        strict_turn_observation: session.strict_turn_observation,
        registered: session.registered,
        selected_skill: session.selected_skill,
        evidence: session.evidence,
        request: session.request,
        management_instance: lifecycle_management_instance(prepared),
    })
}

pub(super) fn prepare_native_session(
    prepared: &CodexPreparedIntegration,
    input: CodexSessionProfileInput,
    approval: ProviderApprovalPolicy,
) -> Result<CodexPreparedTrustedProjectSession, PreparationFailure> {
    let session = prepare_session(prepared, SessionPosture::Native(approval), input)?;
    Ok(CodexPreparedTrustedProjectSession {
        evidence: session.evidence,
        request: session.request,
    })
}

pub(super) fn prepare_native_signed_in_session(
    prepared: &CodexPreparedIntegration,
    input: CodexSessionProfileInput,
    resource_access: ResourceAccess,
    approval: ProviderApprovalPolicy,
) -> Result<CodexPreparedSignedInTrustedProjectSession, PreparationFailure> {
    let session = prepare_session(
        prepared,
        SessionPosture::NativeSignedIn(resource_access, approval),
        input,
    )?;
    Ok(CodexPreparedSignedInTrustedProjectSession {
        evidence: session.evidence,
        request: session.request,
    })
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn prepare_session(
    prepared: &CodexPreparedIntegration,
    posture: SessionPosture,
    input: CodexSessionProfileInput,
) -> Result<SessionPreparation, PreparationFailure> {
    require_driver(prepared, CodexPreparedDriver::AppServer)?;
    if matches!(
        posture,
        SessionPosture::Standard(CodexPreparedSessionKind::BoundedWorkspace)
    ) && !supports_workspace_roots(prepared)
    {
        return Err(failure(
            "swallowtail.codex.preparation.workspace_version_unsupported",
            "Prepared Codex version does not support bounded workspace roots",
        ));
    }
    let parts = input.into_parts();
    let CodexSessionProfileParts {
        request_id,
        model,
        working_resource,
        deadline,
        mut options,
        user_input_exchange,
        strict_turn_observation,
        registered_tools,
        selected_skill,
    } = parts;
    let native = matches!(
        posture,
        SessionPosture::Native(_) | SessionPosture::NativeSignedIn(..)
    );
    if matches!(posture, SessionPosture::Native(_))
        && prepared.access_profile().credential_mechanism()
            != &swallowtail_core::CredentialMechanism::LocalUnauthenticated
    {
        return Err(failure(
            "swallowtail.codex.preparation.trusted_project_account_unverified",
            "Native trusted project preparation requires local unauthenticated access; MP-06 remains open",
        ));
    }
    if matches!(posture, SessionPosture::NativeSignedIn(..))
        && !crate::native_sign_in::is_ordinary_signed_in_profile(prepared.access_profile())
    {
        return Err(failure(
            "swallowtail.codex.preparation.signed_in_trusted_project_profile_unsupported",
            "Ordinary signed-in native trusted project preparation requires an explicit ChatGPT subscription access profile",
        ));
    }
    let strict_turn_observation = strict_turn_observation || native;
    if native
        && (options.tools().len() != 0
            || options.idioms().is_some()
            || registered_tools.is_some()
            || selected_skill.is_some()
            || user_input_exchange)
    {
        return Err(failure(
            "swallowtail.codex.preparation.trusted_project_options_unsupported",
            "Native Codex trusted project preparation requires native tools and skills",
        ));
    }
    if strict_turn_observation && !supports_strict_turn_observation(prepared) {
        return Err(failure(
            "swallowtail.codex.preparation.turn_observation_version_unsupported",
            "Codex strict turn observation requires exact qualified app-server version 0.179.0",
        ));
    }
    // Registered declarations replace the session's tool set outright, so one
    // dynamic tool name can never mean two different things on the wire.
    let registered = match registered_tools {
        Some(preparation) => {
            if options.tools().len() != 0 {
                return Err(failure(
                    "swallowtail.codex.preparation.registered_tools_conflict",
                    "Codex registered sessions cannot also declare unregistered tools",
                ));
            }
            let binding = CodexRegisteredToolBinding::qualify(preparation)
                .map_err(|error| adapter_failure(&error))?;
            options = options.with_tools(binding.declarations().to_vec());
            Some(binding)
        }
        None => None,
    };
    if deadline.is_some() {
        return Err(failure(
            "swallowtail.codex.preparation.session_deadline_unsupported",
            "Codex app-server sessions do not support an operation deadline",
        ));
    }
    if options.harness_mode().is_some() && !supports_harness_mode(prepared) {
        return Err(failure(
            "swallowtail.codex.preparation.harness_mode_unsupported",
            "Prepared Codex version does not support harness mode selection",
        ));
    }
    let (mut capability_requirements, mut extension_namespaces, access_policy) = match posture {
        SessionPosture::Standard(kind) => {
            session_capabilities(kind, &options, user_input_exchange)?
        }
        SessionPosture::Native(approval)
        | SessionPosture::NativeSignedIn(ResourceAccess::ReadWrite, approval) => (
            super::super::session_capabilities::common_session_capabilities(&options)?,
            std::collections::BTreeSet::new(),
            crate::session_access::trusted_project_policy(approval),
        ),
        SessionPosture::NativeSignedIn(ResourceAccess::Read, _) => (
            super::super::session_capabilities::common_session_capabilities(&options)?,
            std::collections::BTreeSet::new(),
            crate::session_access::read_only_trusted_project_policy(),
        ),
    };
    let writable_resource = access_policy.resource_access() == Some(ResourceAccess::ReadWrite);
    let activity_profile = app_server_activity_profile(prepared)?;
    capability_requirements.extend([
        CapabilityRequirement::new(Capability::StreamingEvents, []),
        activity_profile
            .capability_requirement()
            .expect("available Codex activity profile has a capability requirement"),
    ]);
    if writable_resource {
        capability_requirements.push(codex_bounded_workspace_capability());
    } else if native {
        capability_requirements.push(CapabilityRequirement::new(
            Capability::WorkingResource,
            [
                CapabilityConstraint::ResourceAccess(ResourceAccess::Read),
                CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
            ],
        ));
    }
    extension_namespaces.extend(
        access_policy
            .provider_requests()
            .observed_extensions()
            .chain(access_policy.provider_requests().exchanged_extensions())
            .cloned(),
    );
    let capabilities = CapabilityProfile::new(capability_requirements.clone());
    let instance = instance_with_capabilities(prepared, capabilities.clone());
    let route = model_route(
        prepared,
        model.route_id().clone(),
        model.route_revision().clone(),
        model.model_id().clone(),
        capabilities,
    );
    let mut host_services = vec![
        HostServiceKind::Task,
        HostServiceKind::Time,
        HostServiceKind::Process,
    ];
    if writable_resource || native {
        host_services.push(HostServiceKind::WorkingResource);
    }
    let requirements = requirements(
        prepared,
        OperationShape::InteractiveSession,
        DriverRole::InteractiveSession,
        host_services,
        capability_requirements,
    )
    .with_extension_namespaces(extension_namespaces)
    .with_session_access_policy(access_policy)
    .with_session_provider_state_policy(SessionProviderStatePolicy::Prohibited)
    .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient)
    .require_model_route();
    let descriptor = descriptor(prepared);
    let plan = build_plan(
        prepared,
        &descriptor,
        &instance,
        Some(&route),
        &requirements,
    )?;
    let request = OpenSessionRequest::from_plan(&plan, request_id, working_resource, deadline)?
        .with_options(options);
    Ok(SessionPreparation {
        strict_turn_observation,
        registered,
        selected_skill,
        evidence: CodexPreparedEvidence::from_prepared_with_activity_profile(
            prepared,
            plan,
            activity_profile,
        )?,
        request,
    })
}
