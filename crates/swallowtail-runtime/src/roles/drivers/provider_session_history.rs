use crate::{
    BoxFuture, HostServices, ProviderSessionHistoryPage, ProviderSessionHistoryPlan,
    ProviderSessionHistoryRequest, RuntimeFailure,
};

/// Read-only newest-first pages of provider-owned session history.
///
/// This role grants no turn start, resume, load, import, archive, delete, or
/// callback authority, and returns no live session handle.
pub trait ProviderSessionHistoryDriver: Send + Sync {
    /// Reads one newest-first page of provider-owned session history.
    ///
    /// Default implementations fail closed as unsupported. Routes that
    /// advertise `DriverRole::ProviderSessionHistory` must override this
    /// method. The role returns no live session handle.
    fn page_provider_session_history(
        &self,
        _plan: ProviderSessionHistoryPlan,
        _request: ProviderSessionHistoryRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionHistoryPage, RuntimeFailure>> {
        Box::pin(async {
            Err(RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
                "swallowtail.provider_session_history.unsupported",
                "Driver does not support provider-session history pages",
            )))
        })
    }
}
