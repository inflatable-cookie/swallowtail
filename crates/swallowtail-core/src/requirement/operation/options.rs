use super::OperationRequirements;
use crate::{
    HarnessConfigurationPosture, HarnessIsolation, HarnessRpcPolicy, InterfaceVersionBinding,
    RemoteAcpRequirements, SessionAccessPolicy, SessionProviderStatePolicy,
};

impl OperationRequirements {
    #[must_use]
    /// Requires a specific installed-harness isolation posture.
    pub const fn with_harness_isolation(mut self, isolation: HarnessIsolation) -> Self {
        self.harness_isolation = Some(isolation);
        self
    }

    #[must_use]
    /// Adds the session resource, permission, and network access policy.
    pub fn with_session_access_policy(mut self, policy: SessionAccessPolicy) -> Self {
        self.session_access_policy = Some(policy);
        self
    }

    #[must_use]
    /// Adds the allowed provider-state retention policy.
    pub const fn with_session_provider_state_policy(
        mut self,
        policy: SessionProviderStatePolicy,
    ) -> Self {
        self.session_provider_state_policy = Some(policy);
        self
    }

    #[must_use]
    /// Adds exact requirements for a remote ACP connection.
    pub fn with_remote_acp(mut self, requirements: RemoteAcpRequirements) -> Self {
        self.remote_acp = Some(requirements);
        self
    }

    /// Replaces exact interface-version bindings required by the operation.
    ///
    /// Require at most one version per interface axis. Preflight rejects two.
    #[must_use]
    pub fn with_interface_versions(
        mut self,
        versions: impl IntoIterator<Item = InterfaceVersionBinding>,
    ) -> Self {
        self.interface_versions = versions.into_iter().collect();
        self
    }

    #[must_use]
    /// Adds bounded harness-RPC scheduling and message policy.
    pub fn with_harness_rpc_policy(mut self, policy: HarnessRpcPolicy) -> Self {
        self.harness_rpc_policy = Some(policy);
        self
    }

    #[must_use]
    /// Adds the required harness-configuration posture.
    pub const fn with_harness_configuration_posture(
        mut self,
        posture: HarnessConfigurationPosture,
    ) -> Self {
        self.harness_configuration_posture = Some(posture);
        self
    }

    #[must_use]
    /// Returns the required harness-isolation posture, when applicable.
    pub const fn harness_isolation(&self) -> Option<HarnessIsolation> {
        self.harness_isolation
    }

    #[must_use]
    /// Returns the session access policy, when the shape requires one.
    pub const fn session_access_policy(&self) -> Option<&SessionAccessPolicy> {
        self.session_access_policy.as_ref()
    }

    #[must_use]
    /// Returns the session provider-state policy, when applicable.
    pub const fn session_provider_state_policy(&self) -> Option<SessionProviderStatePolicy> {
        self.session_provider_state_policy
    }

    #[must_use]
    /// Returns remote ACP requirements, when applicable.
    pub const fn remote_acp(&self) -> Option<&RemoteAcpRequirements> {
        self.remote_acp.as_ref()
    }

    /// Iterates required interface versions in stable order.
    pub fn interface_versions(&self) -> impl ExactSizeIterator<Item = &InterfaceVersionBinding> {
        self.interface_versions.iter()
    }

    #[must_use]
    /// Returns the harness-RPC policy, when applicable.
    pub const fn harness_rpc_policy(&self) -> Option<&HarnessRpcPolicy> {
        self.harness_rpc_policy.as_ref()
    }

    #[must_use]
    /// Returns the required harness-configuration posture, when applicable.
    pub const fn harness_configuration_posture(&self) -> Option<HarnessConfigurationPosture> {
        self.harness_configuration_posture
    }
}
