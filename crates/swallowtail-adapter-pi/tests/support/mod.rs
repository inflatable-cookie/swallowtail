// Every integration binary compiles this module tree but uses only a subset;
// unused-fixture lints fire per binary, not per module.
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
mod selection;
#[allow(dead_code)]
mod sidecar_host;
#[allow(dead_code)]
mod sidecar_selection;

#[allow(unused_imports)]
pub use host::{CleanupEvent, FixtureHost, Scenario};
#[allow(unused_imports)]
pub use selection::{
    FixtureSelection, open_request, selection, selection_at_version, selection_for_topology,
    turn_request,
};
#[allow(unused_imports)]
pub use selection::{run_request, run_selection_for_topology};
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

#[allow(dead_code)]
pub fn allow_user_input_result(
    request: &swallowtail_runtime::CallbackRequest,
) -> swallowtail_runtime::CallbackResult {
    let swallowtail_runtime::CallbackRequestKind::HarnessUserInput(user_input) = request.kind()
    else {
        panic!("fixture callback is typed user input");
    };
    let question = user_input
        .questions()
        .next()
        .expect("fixture has one question");
    swallowtail_runtime::CallbackResult::UserInput(
        swallowtail_runtime::HarnessUserInputResponse::new(
            [swallowtail_runtime::HarnessUserInputAnswer::selected(
                question.id().clone(),
                [swallowtail_runtime::HarnessQuestionOptionId::new("Allow").unwrap()],
                None,
            )],
            1,
            64,
        )
        .unwrap(),
    )
}
