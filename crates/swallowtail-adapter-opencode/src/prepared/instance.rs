use super::OpenCodePreparationInput;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityProfile, CapabilityRequirement, ConfiguredInstance,
    HarnessConfigurationPosture, InstanceOwnership, InstancePolicyId, InterfaceVersionBinding,
    ProtocolFacadeId, ResourceAccess, ResourceRepresentation,
};

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub(super) fn configured_instance(
    input: &OpenCodePreparationInput,
    version: &InterfaceVersionBinding,
) -> ConfiguredInstance {
    swallowtail_core::ConfiguredInstanceBuilder {
        id: input.instance_id.clone(),
        revision: input.instance_revision.clone(),
        driver_id: crate::opencode_http_descriptor().identity().id().clone(),
        execution_host_id: input.execution_host_id.clone(),
        target_reference: input.endpoint_target.clone(),
        ownership: InstanceOwnership::ExternalAttached,
        access_profile_id: input.access_profile.id().clone(),
        support_authority: input.access_profile.support_authority(),
        protocol_facade_id: ProtocolFacadeId::new(crate::selection::HTTP_FACADE_ID)
            .expect("static OpenCode facade is valid"),
        policy_id: InstancePolicyId::new("read-only-deny-first")
            .expect("static OpenCode policy is valid"),
        capabilities: all_capabilities(),
    }
    .build()
    .with_interface_versions([version.clone()])
    .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient)
}

pub(crate) fn all_capabilities() -> CapabilityProfile {
    CapabilityProfile::new([
        CapabilityRequirement::new(Capability::ModelCatalog, []),
        CapabilityRequirement::new(Capability::InteractiveSession, []),
        CapabilityRequirement::new(
            Capability::LoadSession,
            [
                CapabilityConstraint::ReplayMaximumItems(
                    u32::try_from(crate::driver::CONTINUITY_MAXIMUM_ITEMS).unwrap_or(u32::MAX),
                ),
                CapabilityConstraint::ReplayMaximumBytes(
                    crate::driver::CONTINUITY_MAXIMUM_BYTES as u64,
                ),
            ],
        ),
        CapabilityRequirement::new(Capability::Resume, []),
        CapabilityRequirement::new(Capability::StreamingEvents, []),
        CapabilityRequirement::new(Capability::UsageReporting, []),
        CapabilityRequirement::new(
            Capability::ActiveOperationDetachment,
            [CapabilityConstraint::OperationDetachmentScope(
                swallowtail_core::OperationDetachmentScope::ActiveTurn,
            )],
        ),
        CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
        CapabilityRequirement::new(Capability::ProviderSessionDelete, []),
        image_attachment_capability(),
        CapabilityRequirement::new(
            Capability::Interruption,
            [CapabilityConstraint::CancellationScope(
                swallowtail_core::CancellationScope::ActiveTurn,
            )],
        ),
        CapabilityRequirement::new(
            Capability::WorkingResource,
            [
                CapabilityConstraint::ResourceAccess(ResourceAccess::Read),
                CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
            ],
        ),
    ])
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub(crate) fn image_attachment_capability() -> CapabilityRequirement {
    CapabilityRequirement::new(
        Capability::Attachments,
        [
            CapabilityConstraint::attachment_media_type("image/png")
                .expect("static media type is valid"),
            CapabilityConstraint::AttachmentMaximumBytes(1024 * 1024),
            CapabilityConstraint::AttachmentMaximumCount(1),
        ],
    )
}

pub(crate) fn working_resource_capability(access: ResourceAccess) -> CapabilityRequirement {
    CapabilityRequirement::new(
        Capability::WorkingResource,
        [
            CapabilityConstraint::ResourceAccess(access),
            CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
        ],
    )
}
