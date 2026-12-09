use crate::access::AccessPolicy;
use crate::failure::RouteFailure;
use crate::mcp::AcpMcpGate;
use crate::selection::VersionProbe;
use std::fmt;
use swallowtail_acp_client::{
    AcpDiagnostics, AcpMcpDiagnostics, AcpSessionConfig, ActiveTurnConfig, StopReasonPolicy,
};
use swallowtail_core::{
    AdapterId, AdapterIdentity, AdapterVersion, DiscoveryAction, DriverDescriptor, DriverRole,
    ExecutionLayer, HostServiceKind, InstallGuidance, IntegrationFamilyId, OperationShape,
    SafeDiagnostic, TransportFamilyId,
};
use swallowtail_runtime::{InstalledProbeCodes, RuntimeFailure};

/// Validation of the ACP initialize response against the installed identity.
#[derive(Clone, Copy)]
pub(crate) enum AgentInfo {
    Required { name: &'static str },
    MatchWhenPresent { name: &'static str },
    MatchNameWhenPresent { name: &'static str },
    MatchVersionWhenPresent,
    MetaAgentVersion,
}

/// Optional post-initialize ACP `authenticate` handshake.
#[derive(Clone, Copy)]
pub(crate) struct PostInitializeAuth {
    pub method_id: &'static str,
    pub headless_meta: bool,
}

pub(crate) struct HttpMcp {
    pub diagnostics: AcpMcpDiagnostics,
    pub gates: &'static [AcpMcpGate],
}

/// The evidence and launch configuration for one supported ACP harness.
pub struct AcpHarness {
    pub(crate) route: &'static str,
    pub(crate) driver_id: &'static str,
    pub(crate) family: &'static str,
    pub(crate) label: &'static str,
    pub(crate) scope_prefix: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) agent_info: AgentInfo,
    pub(crate) post_initialize_auth: Option<PostInitializeAuth>,
    pub(crate) install_guidance: Option<InstallGuidance>,
    pub(crate) required_auth_method: Option<&'static str>,
    pub(crate) supports_plan_mode: bool,
    pub(crate) access: AccessPolicy,
    pub(crate) version: VersionProbe,
    pub(crate) probe_codes: InstalledProbeCodes,
    pub(crate) http_mcp: Option<HttpMcp>,
    pub(crate) diagnostics: AcpDiagnostics,
    pub(crate) stop_reason_policy: StopReasonPolicy,
    pub(crate) auth_required_stop: Option<fn() -> SafeDiagnostic>,
    pub(crate) code: fn(RouteFailure) -> &'static str,
    pub(crate) content_unsupported: fn() -> RuntimeFailure,
}

impl AcpHarness {
    /// Returns the stable consumer route id.
    #[must_use]
    pub const fn route_id(&self) -> &'static str {
        self.route
    }

    /// Returns the executable name a host can use to select an approved target.
    #[must_use]
    pub const fn executable_name(&self) -> &'static str {
        self.version.executable
    }

    /// Returns the release version axis observed by installed discovery.
    #[must_use]
    pub const fn release_axis(&self) -> &'static str {
        self.version.axis
    }

    /// Returns frozen install guidance when this descriptor carries one.
    #[must_use]
    pub const fn install_guidance(&self) -> Option<InstallGuidance> {
        self.install_guidance
    }

    /// Describes this harness's exact discovery and interactive session roles.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    pub fn driver_descriptor(&self) -> DriverDescriptor {
        let mut session_services = vec![
            HostServiceKind::Task,
            HostServiceKind::Process,
            HostServiceKind::WorkingResource,
        ];
        if self.access.requires_credential_reference {
            session_services.push(HostServiceKind::Credential);
        }
        let descriptor = DriverDescriptor::new(
            AdapterIdentity::new(
                AdapterId::new(self.driver_id).expect("static adapter id is valid"),
                AdapterVersion::new(env!("CARGO_PKG_VERSION"))
                    .expect("package version is a valid adapter version"),
            ),
            IntegrationFamilyId::new(self.family).expect("static family id is valid"),
            TransportFamilyId::new("acp-v1-stdio").expect("static transport id is valid"),
        )
        .with_roles([DriverRole::Discovery, DriverRole::InteractiveSession])
        .with_execution_layers([ExecutionLayer::HarnessInteraction])
        .with_operation_shapes([OperationShape::InteractiveSession])
        .with_required_host_services(DriverRole::InteractiveSession, session_services)
        .with_required_host_services(
            DriverRole::Discovery,
            [
                HostServiceKind::Task,
                HostServiceKind::Time,
                HostServiceKind::Process,
            ],
        )
        .with_discovery_actions([DiscoveryAction::Probe]);
        if let Some(claim) = self.compatibility_claim() {
            descriptor.with_interface_compatibility(claim)
        } else {
            descriptor
        }
    }

    pub(crate) fn diagnostic(
        &self,
        failure: RouteFailure,
        message: impl Into<String>,
    ) -> SafeDiagnostic {
        SafeDiagnostic::new((self.code)(failure), message)
    }

    pub(crate) fn failure(
        &self,
        failure: RouteFailure,
        message: impl Into<String>,
    ) -> RuntimeFailure {
        RuntimeFailure::new(self.diagnostic(failure, message))
    }

    pub(crate) fn malformed(&self) -> RuntimeFailure {
        (self.diagnostics.malformed)()
    }

    pub(crate) fn unsupported(&self, feature: &'static str) -> RuntimeFailure {
        (self.diagnostics.unsupported)(feature)
    }

    pub(crate) fn session_config(&self) -> AcpSessionConfig {
        let mut turn = ActiveTurnConfig::new(self.diagnostics)
            .with_content_unsupported(self.content_unsupported)
            .with_stop_reason_policy(self.stop_reason_policy);
        if let Some(auth_required_stop) = self.auth_required_stop {
            turn = turn.with_auth_required_stop(auth_required_stop);
        }
        AcpSessionConfig::new(self.scope_prefix, self.diagnostics).with_turn_config(turn)
    }
}

impl fmt::Debug for AcpHarness {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("AcpHarness")
            .field(&self.route)
            .finish()
    }
}

impl PartialEq for AcpHarness {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for AcpHarness {}
