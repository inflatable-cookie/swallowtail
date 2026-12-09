use super::super::{LoadSessionRequest, OpenSessionRequest, ResumeSessionRequest};
use crate::{BoxFuture, HostServices, InteractiveSessionHandle, LoadedSession, RuntimeFailure};
use swallowtail_core::PreflightPlan;

/// Opens, resumes, loads, or recovers reusable provider sessions.
pub trait InteractiveSessionDriver: Send + Sync {
    /// Opens a fresh interactive provider session.
    fn open_session(
        &self,
        plan: PreflightPlan,
        request: OpenSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>>;

    /// Resumes an admitted provider session.
    fn resume_session(
        &self,
        plan: PreflightPlan,
        request: ResumeSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>>;

    /// Loads a provider session transcript when the route supports it.
    fn load_session(
        &self,
        _plan: PreflightPlan,
        _request: LoadSessionRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<LoadedSession, RuntimeFailure>> {
        Box::pin(async {
            Err(RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
                "swallowtail.session_load_unsupported",
                "Driver does not support provider session load",
            )))
        })
    }
}
