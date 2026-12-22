use super::{CodexPreparedSession, lifecycle_management_instance};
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
    Capability, CapabilityProfile, CapabilityRequirement, DriverRole, HarnessConfigurationPosture,
    HostServiceKind, OperationShape, SessionProviderStatePolicy,
};
use swallowtail_runtime::{
    OpenSessionRequest, PreparationFailure, PreparationStage, RuntimeFailure,
};

/// Reports one adapter qualification failure as a preparation failure.
fn adapter_failure(error: &RuntimeFailure) -> PreparationFailure {
    PreparationFailure::new(
        PreparationStage::Preflight,
        Diagnostic::new(error.diagnostic().clone()),
    )
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(super) fn prepare_session(
    prepared: &CodexPreparedIntegration,
    kind: CodexPreparedSessionKind,
    input: CodexSessionProfileInput,
) -> Result<CodexPreparedSession, PreparationFailure> {
    require_driver(prepared, CodexPreparedDriver::AppServer)?;
    if kind == CodexPreparedSessionKind::BoundedWorkspace && !supports_workspace_roots(prepared) {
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
    let (mut capability_requirements, mut extension_namespaces, access_policy) =
        session_capabilities(kind, &options, user_input_exchange)?;
    let activity_profile = app_server_activity_profile(prepared)?;
    capability_requirements.extend([
        CapabilityRequirement::new(Capability::StreamingEvents, []),
        activity_profile
            .capability_requirement()
            .expect("available Codex activity profile has a capability requirement"),
    ]);
    if kind == CodexPreparedSessionKind::BoundedWorkspace {
        capability_requirements.push(codex_bounded_workspace_capability());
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
    if kind == CodexPreparedSessionKind::BoundedWorkspace {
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
    Ok(CodexPreparedSession {
        kind,
        strict_turn_observation,
        registered,
        selected_skill,
        evidence: CodexPreparedEvidence::from_prepared_with_activity_profile(
            prepared,
            plan,
            activity_profile,
        )?,
        request,
        management_instance: lifecycle_management_instance(prepared),
    })
}
