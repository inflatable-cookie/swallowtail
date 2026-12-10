use super::CodexPreparationInput;
use super::failure::{CompatibilityBehavior, preparation_failure};
use crate::selection::CODEX_EXEC_BEHAVIOR;
use crate::selection::supports_thread_catalogue_version;
use crate::{CodexPreparedDriver, codex_app_server_descriptor, codex_exec_descriptor};
use swallowtail_core::{
    Capability, CapabilityProfile, CapabilityRequirement, ConfiguredInstance,
    HarnessConfigurationPosture, InstalledExecutableObservation, InstanceOwnership,
    InstancePolicyId, InstanceTargetRef, ProtocolFacadeId,
};
use swallowtail_runtime::{ExecutableRef, PreparationFailure, PreparationStage};

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub(super) fn configured_instance(
    input: &CodexPreparationInput,
    observation: &InstalledExecutableObservation,
    executable: &ExecutableRef,
) -> Result<ConfiguredInstance, PreparationFailure> {
    let target = InstanceTargetRef::new(executable.as_host_value()).map_err(|_| {
        preparation_failure(
            PreparationStage::TargetSelection,
            "swallowtail.codex.preparation.target_invalid",
            "Codex approved target could not be bound to the configured instance",
        )
    })?;
    let (descriptor, ownership, facade, policy, capabilities, posture) = match input.driver {
        CodexPreparedDriver::StructuredExec => {
            let behavior = observation
                .compatibility()
                .behavior_revision()
                .map(|revision| revision.as_str());
            let posture = if behavior == Some(CODEX_EXEC_BEHAVIOR) {
                HarnessConfigurationPosture::ProviderSuppressed
            } else {
                HarnessConfigurationPosture::Ambient
            };
            (
                codex_exec_descriptor(),
                InstanceOwnership::HostOwnedEphemeral,
                "codex-exec-jsonl",
                "codex-exec-prepared",
                CapabilityProfile::new([CapabilityRequirement::new(Capability::StructuredRun, [])]),
                posture,
            )
        }
        CodexPreparedDriver::AppServer => (
            codex_app_server_descriptor(),
            InstanceOwnership::HostOwnedPersistent,
            "codex-app-server-v2",
            "codex-app-server-prepared",
            app_server_capabilities(observation),
            HarnessConfigurationPosture::Ambient,
        ),
    };
    Ok(swallowtail_core::ConfiguredInstanceBuilder {
        id: input.instance_id.clone(),
        revision: input.instance_revision.clone(),
        driver_id: descriptor.identity().id().clone(),
        execution_host_id: input.execution_host_id.clone(),
        target_reference: target,
        ownership,
        access_profile_id: input.access_profile.id().clone(),
        support_authority: input.access_profile.support_authority(),
        protocol_facade_id: ProtocolFacadeId::new(facade).expect("static Codex facade is valid"),
        policy_id: InstancePolicyId::new(policy).expect("static Codex policy is valid"),
        capabilities,
    }
    .build()
    .with_interface_versions([observation.version().clone()])
    .with_harness_configuration_posture(posture))
}

fn app_server_capabilities(observation: &InstalledExecutableObservation) -> CapabilityProfile {
    let mut capabilities = vec![
        CapabilityRequirement::new(Capability::ModelCatalog, []),
        CapabilityRequirement::new(Capability::InteractiveSession, []),
    ];
    if supports_thread_catalogue_version(observation.version().version()) {
        capabilities.extend([
            CapabilityRequirement::new(Capability::ProviderSessionCatalogue, []),
            CapabilityRequirement::new(Capability::ProviderSessionImport, []),
            CapabilityRequirement::new(Capability::ProviderSessionReconciliation, []),
            CapabilityRequirement::new(Capability::ProviderSessionHistory, []),
        ]);
    }
    CapabilityProfile::new(capabilities)
}
