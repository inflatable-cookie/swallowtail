use swallowtail_core::{
    CredentialMechanism, CredentialState, DriverRole, EntitlementMetering, ExecutionLayer,
    HostServiceKind, InstanceOwnership, OperationShape,
};

use crate::SyntheticProfile;

pub(crate) struct ProfileShape {
    pub(crate) adapter_id: &'static str,
    pub(crate) integration_family: &'static str,
    pub(crate) transport_family: &'static str,
    pub(crate) instance_id: &'static str,
    pub(crate) route_id: &'static str,
    pub(crate) model_id: &'static str,
    pub(crate) access_profile_id: &'static str,
    pub(crate) audience: &'static str,
    pub(crate) role: DriverRole,
    pub(crate) layer: ExecutionLayer,
    pub(crate) operation_shape: OperationShape,
    pub(crate) ownership: InstanceOwnership,
    pub(crate) credential: CredentialMechanism,
    pub(crate) credential_state: CredentialState,
    pub(crate) metering: EntitlementMetering,
    pub(crate) required_services: Vec<HostServiceKind>,
}

impl ProfileShape {
    pub(crate) fn for_profile(profile: SyntheticProfile) -> Self {
        match profile {
            SyntheticProfile::OneShotStructuredCli => Self::one_shot(),
            SyntheticProfile::LongLivedRpcHarness => Self::rpc(),
            SyntheticProfile::LongLivedAcpHarness => Self::acp(),
            SyntheticProfile::PersistentAcpHarness => crate::profile_persistent_acp_shape::shape(),
            SyntheticProfile::RemoteAcpHarness => Self::remote_acp(),
            SyntheticProfile::AttachedNetworkHarness => Self::network_harness(),
            SyntheticProfile::HostedDirectApi => Self::hosted(),
        }
    }

    fn one_shot() -> Self {
        Self {
            adapter_id: "fixture.driver.one-shot",
            integration_family: "fixture-harness",
            transport_family: "structured-cli",
            instance_id: "fixture.instance.one-shot",
            route_id: "fixture.route.one-shot",
            model_id: "fixture-model-cli",
            access_profile_id: "fixture.access.one-shot",
            audience: "fixture-cli",
            role: DriverRole::StructuredRun,
            layer: ExecutionLayer::HarnessInteraction,
            operation_shape: OperationShape::StructuredRun,
            ownership: InstanceOwnership::ExternalAttached,
            credential: CredentialMechanism::LocalUnauthenticated,
            credential_state: CredentialState::NotRequired,
            metering: EntitlementMetering::SubscriptionAllowance,
            required_services: vec![
                HostServiceKind::Task,
                HostServiceKind::Time,
                HostServiceKind::Process,
            ],
        }
    }

    fn rpc() -> Self {
        Self {
            adapter_id: "fixture.driver.rpc",
            integration_family: "fixture-harness",
            transport_family: "rpc",
            instance_id: "fixture.instance.rpc",
            route_id: "fixture.route.rpc",
            model_id: "fixture-model-rpc",
            access_profile_id: "fixture.access.rpc",
            audience: "fixture-rpc",
            role: DriverRole::InteractiveSession,
            layer: ExecutionLayer::HarnessInteraction,
            operation_shape: OperationShape::InteractiveSession,
            ownership: InstanceOwnership::ExternalAttached,
            credential: CredentialMechanism::LocalUnauthenticated,
            credential_state: CredentialState::NotRequired,
            metering: EntitlementMetering::SubscriptionAllowance,
            required_services: vec![
                HostServiceKind::Task,
                HostServiceKind::Time,
                HostServiceKind::Process,
            ],
        }
    }

    fn acp() -> Self {
        Self {
            adapter_id: "fixture.driver.acp",
            integration_family: "fixture-acp-agent",
            transport_family: "acp-v1-stdio",
            instance_id: "fixture.instance.acp",
            route_id: "fixture.route.acp",
            model_id: "fixture-model-acp",
            access_profile_id: "fixture.access.acp-api-key",
            audience: "fixture-acp-provider-api",
            role: DriverRole::InteractiveSession,
            layer: ExecutionLayer::HarnessInteraction,
            operation_shape: OperationShape::InteractiveSession,
            ownership: InstanceOwnership::HostOwnedEphemeral,
            credential: CredentialMechanism::ApiKey,
            credential_state: CredentialState::Ready,
            metering: EntitlementMetering::PayAsYouGo,
            required_services: vec![
                HostServiceKind::Task,
                HostServiceKind::Process,
                HostServiceKind::WorkingResource,
                HostServiceKind::WorkingResourceIo,
            ],
        }
    }

    fn hosted() -> Self {
        Self {
            adapter_id: "fixture.driver.hosted-api",
            integration_family: "fixture-provider",
            transport_family: "http-api",
            instance_id: "fixture.instance.hosted-api",
            route_id: "fixture.route.hosted-api",
            model_id: "fixture-model-hosted",
            access_profile_id: "fixture.access.hosted-api",
            audience: "fixture-public-api",
            role: DriverRole::StructuredRun,
            layer: ExecutionLayer::DirectModelInference,
            operation_shape: OperationShape::StructuredRun,
            ownership: InstanceOwnership::ExternalAttached,
            credential: CredentialMechanism::ApiKey,
            credential_state: CredentialState::Ready,
            metering: EntitlementMetering::PayAsYouGo,
            required_services: vec![
                HostServiceKind::Task,
                HostServiceKind::Time,
                HostServiceKind::Network,
                HostServiceKind::Credential,
            ],
        }
    }

    fn remote_acp() -> Self {
        Self {
            adapter_id: "fixture.driver.remote-acp",
            integration_family: "fixture-remote-acp-agent",
            transport_family: "acp-v1-remote",
            instance_id: "fixture.instance.remote-acp",
            route_id: "fixture.route.remote-acp",
            model_id: "fixture-model-remote-acp",
            access_profile_id: "fixture.access.remote-acp",
            audience: "fixture-remote-acp-endpoint",
            role: DriverRole::InteractiveSession,
            layer: ExecutionLayer::HarnessInteraction,
            operation_shape: OperationShape::InteractiveSession,
            ownership: InstanceOwnership::ExternalAttached,
            credential: CredentialMechanism::Unauthenticated,
            credential_state: CredentialState::NotRequired,
            metering: EntitlementMetering::Unknown,
            required_services: vec![
                HostServiceKind::Task,
                HostServiceKind::BlockingWork,
                HostServiceKind::Time,
                HostServiceKind::Network,
            ],
        }
    }

    fn network_harness() -> Self {
        Self {
            adapter_id: "fixture.driver.network-harness",
            integration_family: "fixture-harness",
            transport_family: "http-sse",
            instance_id: "fixture.instance.network-harness",
            route_id: "fixture.route.network-harness",
            model_id: "fixture-model-network-harness",
            access_profile_id: "fixture.access.network-harness",
            audience: "fixture-harness-server",
            role: DriverRole::InteractiveSession,
            layer: ExecutionLayer::HarnessInteraction,
            operation_shape: OperationShape::InteractiveSession,
            ownership: InstanceOwnership::ExternalAttached,
            credential: CredentialMechanism::GatewayHelper,
            credential_state: CredentialState::Ready,
            metering: EntitlementMetering::Unknown,
            required_services: vec![
                HostServiceKind::Task,
                HostServiceKind::BlockingWork,
                HostServiceKind::Time,
                HostServiceKind::Network,
                HostServiceKind::Credential,
                HostServiceKind::WorkingResource,
            ],
        }
    }
}
