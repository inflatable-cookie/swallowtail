use std::collections::BTreeSet;

/// Synthetic provider topology exercised by one provider-free runtime profile.
///
/// Synthetic profiles exercise Swallowtail core vocabulary, preflight rules,
/// runtime channels, and recording host services with no adapter attached.
/// Adapter behavior is proved by each adapter crate's own test suite.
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

/// Provider-free runtime or vocabulary contract check exercised by a synthetic profile.
///
/// Each variant names a runtime-channel, preflight, or host-service invariant
/// checked without an adapter attached.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SyntheticContractCheck {
    /// Preflight rejects invalid or stale plans before side effects and binds the selected instance.
    PreflightAndBinding,
    /// Runtime event and terminal channels preserve ordering, single completion, and overflow failure.
    EventAndTerminalChannels,
    /// Cancellation, timeout, cleanup visibility, external ownership, and redaction remain distinct.
    CancellationAndCleanup,
    /// Scoped inputs, schema transport, and extension policies stay explicit across host calls.
    ScopedHostServices,
    /// Synthetic process start, stop, wait, and cleanup calls are observed on the recording host.
    ProcessServiceContract,
    /// Synthetic session lifecycle and callback exchange channels preserve request/response ordering.
    SessionAndCallbackContract,
    /// Synthetic persistent-session, replay-phase, retention, and delegated-auth vocabulary holds.
    PersistentSessionContract,
    /// Synthetic remote ACP, attached network, host topology, and direct-API boundaries hold.
    RemoteAndAttachedTransport,
    /// Synthetic interface-version, harness-policy, configuration, scheduling, and UI-relay rules hold.
    HarnessPolicyAndVersion,
}

/// Provider-free checks recorded by one completed synthetic profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntheticProfileReport {
    profile: SyntheticProfile,
    passed: BTreeSet<SyntheticContractCheck>,
}

impl SyntheticProfileReport {
    pub(crate) fn new(profile: SyntheticProfile) -> Self {
        Self {
            profile,
            passed: BTreeSet::new(),
        }
    }

    pub(crate) fn record(&mut self, check: SyntheticContractCheck) {
        self.passed.insert(check);
    }

    /// Returns the synthetic topology that produced the report.
    #[must_use]
    pub const fn profile(&self) -> SyntheticProfile {
        self.profile
    }

    /// Returns whether the synthetic profile ran one contract check.
    #[must_use]
    pub fn covers(&self, check: SyntheticContractCheck) -> bool {
        self.passed.contains(&check)
    }

    /// Iterates over all checks recorded by the synthetic profile.
    pub fn passed(&self) -> impl ExactSizeIterator<Item = SyntheticContractCheck> + '_ {
        self.passed.iter().copied()
    }
}

#[must_use]
/// Runs the provider-free one-shot structured CLI synthetic profile.
pub fn run_one_shot_structured_cli_profile() -> SyntheticProfileReport {
    crate::profile_one_shot::run()
}

#[must_use]
/// Runs provider-free checks for native structured harness boundaries.
pub fn run_structured_harness_native_boundary_assertions() -> SyntheticProfileReport {
    crate::profile_harness_native::run()
}

#[must_use]
/// Runs provider-free single-turn ACP activity projection checks.
pub fn run_acp_single_turn_projection_assertions() -> SyntheticProfileReport {
    crate::acp_projection_assertions::run()
}

#[must_use]
/// Runs the provider-free long-lived RPC harness synthetic profile.
pub fn run_long_lived_rpc_profile() -> SyntheticProfileReport {
    crate::profile_rpc::run()
}

#[must_use]
/// Runs provider-free harness RPC contract checks.
pub fn run_harness_rpc_contract_assertions() -> SyntheticProfileReport {
    crate::profile_harness_rpc_contract::run()
}

#[must_use]
/// Runs provider-free harness-configuration boundary checks.
pub fn run_harness_configuration_boundary_assertions() -> Vec<SyntheticProfileReport> {
    crate::profile_harness_configuration::run()
}

#[must_use]
/// Runs the provider-free long-lived local ACP synthetic profile.
pub fn run_long_lived_acp_profile() -> SyntheticProfileReport {
    crate::profile_acp::run()
}

#[must_use]
/// Runs the provider-free durable ACP synthetic profile.
pub fn run_persistent_acp_profile() -> SyntheticProfileReport {
    crate::profile_persistent_acp::run()
}

#[must_use]
/// Runs the provider-free remote ACP synthetic profile.
pub fn run_remote_acp_harness_profile() -> SyntheticProfileReport {
    crate::profile_remote_acp::run()
}

#[must_use]
/// Runs the provider-free hosted direct-API synthetic profile.
pub fn run_hosted_direct_api_profile() -> SyntheticProfileReport {
    crate::profile_hosted::run()
}

#[must_use]
/// Runs the provider-free attached network harness synthetic profile.
pub fn run_attached_network_harness_profile() -> SyntheticProfileReport {
    crate::profile_network_harness::run()
}

#[must_use]
/// Runs every primary provider-free synthetic profile.
///
/// Profile-independent shared checks are run once, while each profile still
/// exercises its own preflight fixture and profile-specific boundaries.
pub fn run_all_synthetic_profiles() -> Vec<SyntheticProfileReport> {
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
