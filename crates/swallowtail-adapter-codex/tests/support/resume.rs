use swallowtail_core::{PreflightPlan, SessionAccessPolicy, SessionRef};
use swallowtail_runtime::{SessionResumeBinding, WorkingResourceRef};

pub(crate) fn session_resume_binding(
    plan: &PreflightPlan,
    provider_ref: &str,
) -> SessionResumeBinding {
    session_resume_binding_for(
        plan,
        provider_ref,
        WorkingResourceRef::new("workspace.main").expect("working resource is valid"),
    )
}

pub(crate) fn session_resume_binding_for(
    plan: &PreflightPlan,
    provider_ref: &str,
    working_resource: WorkingResourceRef,
) -> SessionResumeBinding {
    SessionResumeBinding::new(
        plan,
        SessionRef::new(provider_ref).expect("provider session ref is valid"),
        working_resource,
        SessionAccessPolicy::read_only(),
    )
}
