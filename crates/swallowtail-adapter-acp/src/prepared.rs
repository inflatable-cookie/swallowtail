//! Prepared constructor for one exact ACP harness and executable.

#[path = "prepared/activity.rs"]
mod activity;
#[path = "prepared/session.rs"]
mod session;

pub use session::{AcpPreparedSession, AcpSessionProfileInput};

use crate::{AcpDriver, AcpHarness, failure::RouteFailure};
use std::collections::BTreeSet;
use swallowtail_core::{
    AccessProfile, ConfiguredInstance, ConfiguredInstanceId, DiscoveryOutcome, DiscoveryStatus,
    ExecutionHostId, HarnessConfigurationPosture, HostServiceKind, InstalledExecutableObservation,
    InstanceOwnership, InstancePolicyId, InstanceRevision, InstanceTargetRef, ProtocolFacadeId,
};
use swallowtail_runtime::{
    Deadline, DiscoveryCancellation, DiscoveryDriver, EnvironmentRef, HostServices,
    InstalledExecutableDiscoveryRequest, InstalledExecutableTarget, PreparationFailure,
    PreparationStage, PreparedAccessEvidence, RequestId, ScopeId,
};

const PROTOCOL_FACADE_ID: &str = "acp-v1";

#[derive(Clone, Debug, Eq, PartialEq)]
/// Host, target, environment, and access inputs for ACP preparation.
pub struct AcpPreparationInput {
    instance_id: ConfiguredInstanceId,
    instance_revision: InstanceRevision,
    execution_host_id: ExecutionHostId,
    target: InstalledExecutableTarget,
    environment: EnvironmentRef,
    access_profile: AccessProfile,
    access_evidence: PreparedAccessEvidence,
}

impl AcpPreparationInput {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    /// Creates explicit preparation input for one exact harness release.
    pub const fn new(
        instance_id: ConfiguredInstanceId,
        instance_revision: InstanceRevision,
        execution_host_id: ExecutionHostId,
        target: InstalledExecutableTarget,
        environment: EnvironmentRef,
        access_profile: AccessProfile,
        access_evidence: PreparedAccessEvidence,
    ) -> Self {
        Self {
            instance_id,
            instance_revision,
            execution_host_id,
            target,
            environment,
            access_profile,
            access_evidence,
        }
    }
}

#[derive(Clone, Debug)]
/// Bounded installed-executable probe used during ACP preparation.
pub struct AcpPreparationProbe {
    request_id: RequestId,
    scope_id: ScopeId,
    deadline: Deadline,
    cancellation: DiscoveryCancellation,
}

impl AcpPreparationProbe {
    #[must_use]
    /// Creates a cancellable, deadline-bound discovery probe.
    pub const fn new(
        request_id: RequestId,
        scope_id: ScopeId,
        deadline: Deadline,
        cancellation: DiscoveryCancellation,
    ) -> Self {
        Self {
            request_id,
            scope_id,
            deadline,
            cancellation,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Qualified ACP integration ready to prepare one bounded session.
pub struct AcpPreparedIntegration {
    harness: &'static AcpHarness,
    environment: EnvironmentRef,
    target: InstalledExecutableTarget,
    observation: InstalledExecutableObservation,
    access_profile: AccessProfile,
    access_evidence: PreparedAccessEvidence,
    instance: ConfiguredInstance,
    available_host_services: BTreeSet<HostServiceKind>,
}

impl AcpPreparedIntegration {
    /// Returns the selected harness descriptor.
    #[must_use]
    pub const fn harness(&self) -> &'static AcpHarness {
        self.harness
    }

    #[must_use]
    /// Returns the approved execution environment.
    pub const fn environment(&self) -> &EnvironmentRef {
        &self.environment
    }

    #[must_use]
    /// Returns the exact installed target admitted during preparation.
    pub const fn target(&self) -> &InstalledExecutableTarget {
        &self.target
    }

    #[must_use]
    /// Returns the executable observation admitted during preparation.
    pub const fn observation(&self) -> &InstalledExecutableObservation {
        &self.observation
    }

    #[must_use]
    /// Returns the host-owned local-config access profile.
    pub const fn access_profile(&self) -> &AccessProfile {
        &self.access_profile
    }

    #[must_use]
    /// Returns immutable access evidence admitted during preparation.
    pub const fn access_evidence(&self) -> &PreparedAccessEvidence {
        &self.access_evidence
    }

    #[must_use]
    /// Returns the exact configured provider instance.
    pub const fn instance(&self) -> &ConfiguredInstance {
        &self.instance
    }

    /// Iterates over host services present when preparation succeeded.
    pub fn available_host_services(&self) -> impl ExactSizeIterator<Item = HostServiceKind> + '_ {
        self.available_host_services.iter().copied()
    }

    #[must_use]
    /// Creates the low-level ACP driver as an explicit escape hatch.
    pub fn low_level_driver(&self) -> AcpDriver {
        AcpDriver::new(self.harness, self.environment.clone())
            .with_optional_credential_reference(self.access_profile.credential_reference().cloned())
    }

    /// Rejects host or executable drift from the prepared target.
    pub fn validate_execution_binding(
        &self,
        execution_host_id: &ExecutionHostId,
        target: &InstalledExecutableTarget,
    ) -> Result<(), PreparationFailure> {
        if execution_host_id != self.observation.execution_host_id() || target != &self.target {
            return Err(failure(
                self.harness,
                PreparationStage::TargetSelection,
                RouteFailure::PreparationTargetDrift,
                format!(
                    "Prepared {} host or executable target no longer matches",
                    self.harness.label
                ),
            ));
        }
        Ok(())
    }
}

/// Discovers and prepares exactly one qualified ACP release.
pub async fn prepare_acp(
    harness: &'static AcpHarness,
    input: AcpPreparationInput,
    probe: AcpPreparationProbe,
    services: HostServices,
) -> Result<AcpPreparedIntegration, PreparationFailure> {
    validate_input(harness, &input)?;
    if harness.compatibility_claim().is_none() {
        return Err(failure(
            harness,
            PreparationStage::CompatibilityClassification,
            RouteFailure::VersionIncompatible,
            format!("{} has no qualified ACP release", harness.label),
        ));
    }
    let available_host_services = services.available_kinds();
    let request = InstalledExecutableDiscoveryRequest::new(
        probe.request_id,
        probe.scope_id,
        input.execution_host_id.clone(),
        input.target.clone(),
        probe.deadline,
        probe.cancellation,
    );
    let driver = AcpDriver::new(harness, input.environment.clone());
    let outcome = driver
        .discover_installed_executable(request, services)
        .await
        .map_err(discovery_runtime_failure)?;
    promote(harness, input, outcome, available_host_services)
}

fn validate_input(
    harness: &AcpHarness,
    input: &AcpPreparationInput,
) -> Result<(), PreparationFailure> {
    if input.target.version_axis().as_str() != harness.release_axis() {
        return Err(failure(
            harness,
            PreparationStage::TargetSelection,
            RouteFailure::PreparationTargetAxisMismatch,
            format!(
                "{} ACP preparation target uses a different release axis",
                harness.label
            ),
        ));
    }
    if !harness.access.admits_profile(&input.access_profile) {
        return Err(failure(
            harness,
            PreparationStage::AccessEvidence,
            RouteFailure::PreparationAccessProfileRejected,
            format!(
                "{} ACP requires its configured {} profile",
                harness.label, harness.access.profile_label
            ),
        ));
    }
    if input.access_evidence.status().profile_id() != input.access_profile.id()
        || input.access_evidence.status().support_authority()
            != input.access_profile.support_authority()
    {
        return Err(failure(
            harness,
            PreparationStage::AccessEvidence,
            RouteFailure::PreparationAccessEvidenceMismatch,
            format!(
                "{} ACP access evidence does not match the selected profile",
                harness.label
            ),
        ));
    }
    Ok(())
}

fn promote(
    harness: &'static AcpHarness,
    input: AcpPreparationInput,
    outcome: DiscoveryOutcome,
    available_host_services: BTreeSet<HostServiceKind>,
) -> Result<AcpPreparedIntegration, PreparationFailure> {
    let observation = outcome
        .installed_executable_observation()
        .filter(|observation| observation.is_permitted())
        .cloned()
        .ok_or_else(|| discovery_outcome_failure(harness, &outcome))?;
    if observation.execution_host_id() != &input.execution_host_id
        || observation.version().axis() != input.target.version_axis()
        || !observation.is_qualified()
    {
        return Err(failure(
            harness,
            PreparationStage::CompatibilityClassification,
            RouteFailure::PreparationObservationMismatch,
            format!(
                "{} discovery observation does not match the prepared host or qualified ACP behavior",
                harness.label
            ),
        ));
    }
    let instance = configured_instance(harness, &input, &observation)?;
    Ok(AcpPreparedIntegration {
        harness,
        environment: input.environment,
        target: input.target,
        observation,
        access_profile: input.access_profile,
        access_evidence: input.access_evidence,
        instance,
        available_host_services,
    })
}

fn configured_instance(
    harness: &AcpHarness,
    input: &AcpPreparationInput,
    observation: &InstalledExecutableObservation,
) -> Result<ConfiguredInstance, PreparationFailure> {
    let target =
        InstanceTargetRef::new(input.target.executable().as_host_value()).map_err(|_| {
            failure(
                harness,
                PreparationStage::TargetSelection,
                RouteFailure::PreparationTargetInvalid,
                format!(
                    "{} ACP target could not be bound to the configured instance",
                    harness.label
                ),
            )
        })?;
    Ok(ConfiguredInstance::new(
        input.instance_id.clone(),
        input.instance_revision.clone(),
        harness.driver_descriptor().identity().id().clone(),
        input.execution_host_id.clone(),
        target,
        InstanceOwnership::HostOwnedEphemeral,
        input.access_profile.id().clone(),
        input.access_profile.support_authority(),
        ProtocolFacadeId::new(PROTOCOL_FACADE_ID).expect("static ACP facade is valid"),
        InstancePolicyId::new(harness.access.policy_id).expect("static ACP policy is valid"),
        session::advertised_capabilities(None),
    )
    .with_interface_versions([observation.version().clone()])
    .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient))
}

fn discovery_runtime_failure(error: swallowtail_runtime::RuntimeFailure) -> PreparationFailure {
    PreparationFailure::new(
        PreparationStage::ProcessSpawn,
        swallowtail_core::Diagnostic::new(error.diagnostic().clone()),
    )
}

fn discovery_outcome_failure(
    harness: &AcpHarness,
    outcome: &DiscoveryOutcome,
) -> PreparationFailure {
    let stage = match outcome.status() {
        DiscoveryStatus::Malformed => PreparationStage::VersionParse,
        DiscoveryStatus::Incompatible => PreparationStage::CompatibilityClassification,
        DiscoveryStatus::CleanupFailed => PreparationStage::Cleanup,
        DiscoveryStatus::TimedOut | DiscoveryStatus::Cancelled => PreparationStage::BoundedOutput,
        _ => PreparationStage::ProcessSpawn,
    };
    let diagnostic = outcome.diagnostic().cloned().unwrap_or_else(|| {
        harness.diagnostic(
            RouteFailure::PreparationDiscoveryRejected,
            format!("{} executable discovery was not promotable", harness.label),
        )
    });
    PreparationFailure::new(stage, swallowtail_core::Diagnostic::new(diagnostic))
}

fn failure(
    harness: &AcpHarness,
    stage: PreparationStage,
    code: RouteFailure,
    message: impl Into<String>,
) -> PreparationFailure {
    PreparationFailure::new(
        stage,
        swallowtail_core::Diagnostic::new(harness.diagnostic(code, message)),
    )
}
