use super::preparation_failure;
use swallowtail_core::{
    ActivityDisclosure, ActivityInterfaceBasis, ActivityKindClass, ActivityKindProfile,
    ActivityLifecycleFidelity, ActivityUnknownEventPosture, DriverDescriptor,
    InterfaceVersionBinding, ObservableActivityProfile,
};
use swallowtail_runtime::{PreparationFailure, PreparationStage};

/// Describes the existing projection of ordinary turns over the prepared SDK
/// JSONL driver. Bound extensions change the basis, including partial text,
/// which changes OutputDelta timing without adding an activity content stream.
pub(super) fn profile(
    descriptor: &DriverDescriptor,
    versions: &[InterfaceVersionBinding],
    has_registered_selection: bool,
) -> Result<ObservableActivityProfile, PreparationFailure> {
    let basis = versions
        .iter()
        .map(|binding| {
            let qualified = descriptor
                .classify_interface_version(binding)
                .ok_or_else(|| {
                    preparation_failure(
                        PreparationStage::Preflight,
                        "swallowtail.claude-agent.sdk.preparation.activity_version_unqualified",
                        "Claude Agent SDK activity requires qualified interface behavior",
                    )
                })?;
            Ok(ActivityInterfaceBasis::new(
                binding.axis().clone(),
                qualified.behavior_revision().clone(),
            ))
        })
        .collect::<Result<Vec<_>, PreparationFailure>>()?;
    let mut kinds = vec![
        kind(
            ActivityKindClass::AssistantMessage,
            ActivityDisclosure::IdentityAndLifecycleOnly,
        )?,
        kind(
            ActivityKindClass::ProviderOwnedTool,
            ActivityDisclosure::ProviderDisplayContent,
        )?,
    ];
    // The route's qualified registered binding already restricts the carrier
    // to mediated stdio over private loopback HTTP.
    if has_registered_selection {
        kinds.push(kind(
            ActivityKindClass::ConsumerOwnedTool,
            ActivityDisclosure::ProviderDisplayContent,
        )?);
    }
    ObservableActivityProfile::available(basis, kinds, ActivityUnknownEventPosture::FailClosed)
        .map_err(|_| invalid_profile())
}

fn kind(
    class: ActivityKindClass,
    disclosure: ActivityDisclosure,
) -> Result<ActivityKindProfile, PreparationFailure> {
    ActivityKindProfile::new(
        class,
        ActivityLifecycleFidelity::CompleteLifecycle,
        [],
        disclosure,
        [],
    )
    .map_err(|_| invalid_profile())
}

fn invalid_profile() -> PreparationFailure {
    preparation_failure(
        PreparationStage::Preflight,
        "swallowtail.claude-agent.sdk.preparation.activity_profile_invalid",
        "Claude Agent SDK activity profile could not be derived",
    )
}
