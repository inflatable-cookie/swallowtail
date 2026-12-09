use super::super::StructuredRunRequest;
use crate::{BoxFuture, HostServices, RunHandle, RuntimeFailure};
use swallowtail_core::PreflightPlan;

/// Starts one bounded provider run from an admitted preflight plan.
pub trait StructuredRunDriver: Send + Sync {
    /// Starts one structured run and returns its operation handle.
    fn start_run(
        &self,
        plan: PreflightPlan,
        request: StructuredRunRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn RunHandle>, RuntimeFailure>>;
}
