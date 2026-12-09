use crate::failure::{failure, unsupported};
use crate::http_v2::{Attachment, ReadControl, ReplayRequest, V2SessionConfig};
use crate::selection::{HTTP_DRIVER_ID, classify_plan, opencode_http_claim};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use swallowtail_core::{
    AdapterId, AdapterIdentity, AdapterVersion, Capability, CapabilityConstraint, DriverDescriptor,
    DriverRole, ExecutionLayer, HostServiceKind, IntegrationFamilyId,
    InterfaceCompatibilityAssessment, OperationShape, PreflightPlan, ResourceAccess,
    SessionAccessPolicy, SessionProviderStatePolicy, TransportFamilyId,
};
use swallowtail_runtime::{BoxFuture, Deadline, HostServices, RuntimeFailure, ScopeId};

pub(crate) const CONTINUITY_PAGE_LIMIT: usize = 100;
pub(crate) const CONTINUITY_MAXIMUM_PAGES: usize = 64;
pub(crate) const CONTINUITY_MAXIMUM_ITEMS: usize = 4096;
pub(crate) const CONTINUITY_MAXIMUM_BYTES: usize = 4 * 1024 * 1024;

pub(crate) mod callback;
pub(crate) mod input;

#[derive(Clone, Default)]
/// Low-level driver for one externally managed OpenCode HTTP server.
pub struct OpenCodeHttpDriver {
    approved_endpoint: Option<crate::prepared::ApprovedEndpoint>,
}

impl OpenCodeHttpDriver {
    /// Creates a driver using the adapter's bounded HTTP transport.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn for_prepared(approved_endpoint: crate::prepared::ApprovedEndpoint) -> Self {
        Self {
            approved_endpoint: Some(approved_endpoint),
        }
    }

    fn attach(&self, plan: &PreflightPlan) -> Result<Attachment, RuntimeFailure> {
        Attachment::for_plan(plan.clone(), self.approved_endpoint.clone())
    }
}

/// Describes the attached OpenCode server's separately authorized roles.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn opencode_http_descriptor() -> DriverDescriptor {
    DriverDescriptor::new(
        AdapterIdentity::new(
            AdapterId::new(HTTP_DRIVER_ID).expect("static adapter id is valid"),
            AdapterVersion::new(env!("CARGO_PKG_VERSION"))
                .expect("package version is a valid adapter version"),
        ),
        IntegrationFamilyId::new("opencode").expect("static family id is valid"),
        TransportFamilyId::new("http-sse").expect("static transport id is valid"),
    )
    .with_roles([
        DriverRole::ModelCatalog,
        DriverRole::InteractiveSession,
        DriverRole::ProviderSessionManagement,
        DriverRole::ProviderSessionCatalogue,
        DriverRole::ProviderSessionImport,
        DriverRole::ProviderSessionReconciliation,
        DriverRole::ProviderSessionHistory,
    ])
    .with_interface_compatibility(opencode_http_claim())
    .with_execution_layers([ExecutionLayer::HarnessInteraction])
    .with_operation_shapes([
        OperationShape::InteractiveSession,
        OperationShape::ProviderSessionManagement,
        OperationShape::ProviderSessionCatalogue,
        OperationShape::ProviderSessionImport,
        OperationShape::ProviderSessionReconciliation,
        OperationShape::ProviderSessionHistory,
    ])
    .with_extension_namespaces([
        callback::permission_namespace(),
        callback::question_namespace(),
    ])
    .with_required_host_services(
        DriverRole::ModelCatalog,
        [
            HostServiceKind::BlockingWork,
            HostServiceKind::Time,
            HostServiceKind::Network,
            HostServiceKind::Credential,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionCatalogue,
        [
            HostServiceKind::Task,
            HostServiceKind::BlockingWork,
            HostServiceKind::Time,
            HostServiceKind::Network,
            HostServiceKind::Credential,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionImport,
        [
            HostServiceKind::Task,
            HostServiceKind::BlockingWork,
            HostServiceKind::Time,
            HostServiceKind::Network,
            HostServiceKind::Credential,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionReconciliation,
        [
            HostServiceKind::Task,
            HostServiceKind::BlockingWork,
            HostServiceKind::Time,
            HostServiceKind::Network,
            HostServiceKind::Credential,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionHistory,
        [
            HostServiceKind::Task,
            HostServiceKind::BlockingWork,
            HostServiceKind::Time,
            HostServiceKind::Network,
            HostServiceKind::Credential,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::InteractiveSession,
        [
            HostServiceKind::Task,
            HostServiceKind::BlockingWork,
            HostServiceKind::Time,
            HostServiceKind::Network,
            HostServiceKind::Credential,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionManagement,
        [
            HostServiceKind::Task,
            HostServiceKind::BlockingWork,
            HostServiceKind::Time,
            HostServiceKind::Network,
            HostServiceKind::Credential,
            HostServiceKind::WorkingResource,
        ],
    )
}

include!("driver/roles.rs");
include!("driver/lifecycle.rs");

fn scope(kind: &str, id: &str) -> Result<ScopeId, RuntimeFailure> {
    ScopeId::new(format!("opencode-http:{kind}:{id}")).map_err(|_| {
        failure(
            "swallowtail.opencode.scope_invalid",
            "OpenCode operation scope was invalid",
        )
    })
}

include!("driver/controlled_race.rs");
