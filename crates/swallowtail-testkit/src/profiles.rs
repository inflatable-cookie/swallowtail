use std::collections::BTreeSet;

/// Synthetic provider topology exercised by one common conformance profile.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SyntheticProfile {
    /// One bounded CLI invocation per operation.
    OneShotStructuredCli,
    /// Reusable request/response harness process.
    LongLivedRpcHarness,
    /// Reusable local ACP harness process.
    LongLivedAcpHarness,
    /// ACP harness with durable provider session state.
    PersistentAcpHarness,
    /// ACP harness reached through a remote network transport.
    RemoteAcpHarness,
    /// Externally owned harness reached through an attached network endpoint.
    AttachedNetworkHarness,
    /// Direct hosted model API without a harness process.
    HostedDirectApi,
}

/// Portable invariant proven by a synthetic conformance profile.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ConformanceAssertion {
    /// Preflight finishes before provider-side effects begin.
    PreflightBeforeSideEffects,
    /// Execution uses the exact prepared route and instance selection.
    BoundSelection,
    /// Stale preflight evidence is rejected.
    StalePlanRejected,
    /// Observable events retain their required ordering.
    OrderedEvents,
    /// An operation produces exactly one terminal outcome.
    SingleTerminalOutcome,
    /// Semantic event-buffer overflow fails instead of discarding evidence.
    SemanticOverflowFails,
    /// Cancellation and deadline expiry remain distinguishable.
    CancellationAndTimeoutDistinct,
    /// Cleanup failure or incompleteness remains observable.
    CleanupRemainsVisible,
    /// Swallowtail does not claim ownership of externally owned resources.
    ExternalOwnershipPreserved,
    /// Sensitive fixture values remain redacted from safe output.
    Redaction,
    /// Inputs remain bound to the admitted operation scope.
    ScopedInputs,
    /// Structured-output schemas travel through the host schema service only.
    SchemaTransportOnly,
    /// Provider extensions require an explicit policy.
    ExtensionPolicyExplicit,
    /// Unsupported selection does not silently fall back.
    NoImplicitFallback,
    /// Child-process start, stop, wait, and cleanup are observable.
    ProcessLifecycle,
    /// Interactive session open, turn, and close ordering is preserved.
    SessionLifecycle,
    /// Provider callbacks can be answered through the portable exchange.
    CallbackExchange,
    /// Working-resource callback authority remains explicit.
    WorkingResourceCallback,
    /// Durable provider session creation and resumption are explicit.
    PersistentSessionLifecycle,
    /// Loaded historical transcript is distinct from live events.
    ReplayPhase,
    /// Bounded working-resource writes use the callback exchange.
    WorkingResourceWriteCallback,
    /// Ambient harness policy is represented rather than inferred.
    AmbientHarnessAuthority,
    /// Provider retention is selected explicitly.
    DurableRetentionExplicit,
    /// Native harness budget remains distinct from host interruption.
    NativeBudgetIndependent,
    /// Delegated authentication remains distinct from secret credentials.
    DelegatedAuthentication,
    /// Configured and observed host topology remains exact.
    HostTopologyPreserved,
    /// Attached network harnesses are never treated as host-owned processes.
    AttachedNetworkHarnessLifecycle,
    /// Hosted APIs do not require process services.
    HostedApiNeedsNoProcess,
    /// Hosted endpoints and credentials remain audience-bound.
    HostedEndpointCredentialBinding,
    /// Direct structured runs may operate without a working resource.
    DirectRunNoResource,
    /// Direct run output remains bounded.
    DirectRunOutputBound,
    /// Direct interactive sessions may operate without a working resource.
    DirectSessionNoResource,
    /// External interface versions are qualified before use.
    InterfaceVersionQualified,
    /// Harness policy matches the prepared selection exactly.
    HarnessPolicyExact,
    /// Harness scheduling uses host-scoped work.
    HarnessScheduling,
    /// Commands expose explicit acknowledgement state.
    CommandAcknowledgement,
    /// Harness UI requests can be relayed to a consumer.
    HarnessUiRelay,
    /// Request-scoped leases end with their owning request.
    RequestScopedLeaseLifecycle,
    /// Versions outside a closed compatibility window are rejected.
    ClosedCompatibilityWindow,
    /// Harness configuration matches the prepared evidence exactly.
    HarnessConfigurationExact,
    /// Remote ACP connection open, use, and close are observable.
    RemoteAcpConnectionLifecycle,
    /// Remote ACP connection affinity remains operation-scoped.
    RemoteAcpAffinityScoped,
    /// Remote ACP transport does not imply provider session recovery.
    RemoteAcpNoRecovery,
    /// ACP wire, RFD, transport SDK, and core SDK versions stay distinct.
    RemoteAcpVersionAxesSeparate,
}

/// Assertions proven by one completed synthetic profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConformanceReport {
    profile: SyntheticProfile,
    passed: BTreeSet<ConformanceAssertion>,
}

impl ConformanceReport {
    pub(crate) fn new(profile: SyntheticProfile) -> Self {
        Self {
            profile,
            passed: BTreeSet::new(),
        }
    }

    pub(crate) fn record(&mut self, assertion: ConformanceAssertion) {
        self.passed.insert(assertion);
    }

    /// Returns the synthetic topology that produced the report.
    #[must_use]
    pub const fn profile(&self) -> SyntheticProfile {
        self.profile
    }

    /// Returns whether the profile proved one invariant.
    #[must_use]
    pub fn covers(&self, assertion: ConformanceAssertion) -> bool {
        self.passed.contains(&assertion)
    }

    /// Iterates over all invariants proved by the profile.
    pub fn passed(&self) -> impl ExactSizeIterator<Item = ConformanceAssertion> + '_ {
        self.passed.iter().copied()
    }
}

#[must_use]
/// Runs the one-shot structured CLI conformance profile.
pub fn run_one_shot_structured_cli_profile() -> ConformanceReport {
    crate::profile_one_shot::run()
}

#[must_use]
/// Runs assertions specific to native structured harness boundaries.
pub fn run_structured_harness_native_boundary_assertions() -> ConformanceReport {
    crate::profile_harness_native::run()
}

#[must_use]
/// Runs the common single-turn ACP activity projection assertions.
pub fn run_acp_single_turn_projection_assertions() -> ConformanceReport {
    crate::acp_projection_assertions::run()
}

#[must_use]
/// Runs the long-lived RPC harness conformance profile.
pub fn run_long_lived_rpc_profile() -> ConformanceReport {
    crate::profile_rpc::run()
}

#[must_use]
/// Runs portable harness RPC contract assertions.
pub fn run_harness_rpc_contract_assertions() -> ConformanceReport {
    crate::profile_harness_rpc_contract::run()
}

#[must_use]
/// Runs exact harness-configuration boundary profiles.
pub fn run_harness_configuration_boundary_assertions() -> Vec<ConformanceReport> {
    crate::profile_harness_configuration::run()
}

#[must_use]
/// Runs the long-lived local ACP harness profile.
pub fn run_long_lived_acp_profile() -> ConformanceReport {
    crate::profile_acp::run()
}

#[must_use]
/// Runs the durable ACP harness profile.
pub fn run_persistent_acp_profile() -> ConformanceReport {
    crate::profile_persistent_acp::run()
}

#[must_use]
/// Runs the remote ACP harness profile.
pub fn run_remote_acp_harness_profile() -> ConformanceReport {
    crate::profile_remote_acp::run()
}

#[must_use]
/// Runs the hosted direct-API profile.
pub fn run_hosted_direct_api_profile() -> ConformanceReport {
    crate::profile_hosted::run()
}

#[must_use]
/// Runs the attached network harness profile.
pub fn run_attached_network_harness_profile() -> ConformanceReport {
    crate::profile_network_harness::run()
}

#[must_use]
/// Runs every primary synthetic conformance profile.
///
/// Profile-independent shared contract assertions are proved once, while each
/// profile still proves its own `BoundSelection` preflight and profile-specific
/// boundaries.
pub fn run_all_synthetic_profiles() -> Vec<ConformanceReport> {
    let common = crate::CommonContract::prove();
    vec![
        crate::profile_one_shot::run_with_common_contract(&common),
        crate::profile_rpc::run_with_common_contract(&common),
        crate::profile_acp::run_with_common_contract(&common),
        crate::profile_persistent_acp::run_with_common_contract(&common),
        crate::profile_remote_acp::run_with_common_contract(&common),
        crate::profile_network_harness::run_with_common_contract(&common),
        crate::profile_hosted::run_with_common_contract(&common),
    ]
}
