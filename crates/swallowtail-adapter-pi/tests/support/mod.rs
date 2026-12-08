// Every integration binary compiles this module tree but uses only a subset;
// unused-fixture lints fire per binary, not per module.
#[allow(dead_code)]
mod selection;
#[allow(dead_code)]
mod sidecar_host;
#[allow(dead_code)]
mod sidecar_selection;

#[allow(unused_imports)]
pub use selection::turn_request;
#[allow(unused_imports)]
pub use sidecar_host::{FIXTURE_SESSION_REF, SidecarFixtureHost, SidecarScenario};
#[allow(unused_imports)]
pub use sidecar_selection::{
    SidecarFixtureSelection, reasoning_options, sidecar_catalogue_selection, sidecar_open_request,
    sidecar_reasoning_selection, sidecar_selection, sidecar_selection_for_wire,
    sidecar_selection_with_attachments, sidecar_selection_with_instance_versions, sidecar_versions,
    sidecar_versions_for_sdk,
};

#[allow(dead_code)]
pub struct PendingProcessStart;

impl swallowtail_runtime::ProcessService for PendingProcessStart {
    fn start(
        &self,
        _scope: swallowtail_runtime::ScopeId,
        _request: swallowtail_runtime::ProcessRequest,
    ) -> swallowtail_runtime::BoxFuture<
        'static,
        Result<Box<dyn swallowtail_runtime::ProcessHandle>, swallowtail_runtime::RuntimeFailure>,
    > {
        Box::pin(std::future::pending())
    }
}

#[allow(dead_code)]
pub fn close_session(
    session: Box<dyn swallowtail_runtime::InteractiveSessionHandle>,
    services: swallowtail_runtime::HostServices,
) -> swallowtail_runtime::BoxFuture<'static, swallowtail_runtime::CleanupOutcome> {
    session.close(
        swallowtail_runtime::SessionCleanupRequest::new(swallowtail_runtime::Deadline::at(
            swallowtail_runtime::MonotonicInstant::from_ticks(100_000),
        )),
        services,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CleanupEvent {
    ProcessWait,
    ResourceRelease,
    CredentialRelease,
    AttachmentRelease,
}
