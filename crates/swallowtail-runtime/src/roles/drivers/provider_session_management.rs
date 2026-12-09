use crate::{
    ArchiveProviderSessionRequest, BoxFuture, DeleteProviderSessionRequest, HostServices,
    ProviderSessionManagementOutcome, ProviderSessionManagementPlan, RestoreProviderSessionRequest,
    RuntimeFailure,
};

/// Low-level role for one explicitly bound inactive provider session.
///
/// Implementations must finish all scoped work and preserve uncertain
/// after-dispatch truth before resolving the returned future.
pub trait ProviderSessionManagementDriver: Send + Sync {
    /// Archives the exact inactive provider session admitted by the plan.
    fn archive_session(
        &self,
        plan: ProviderSessionManagementPlan,
        request: ArchiveProviderSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionManagementOutcome, RuntimeFailure>>;

    /// Restores the exact archived provider session admitted by the plan.
    fn restore_session(
        &self,
        plan: ProviderSessionManagementPlan,
        request: RestoreProviderSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionManagementOutcome, RuntimeFailure>>;

    /// Deletes provider-session data at the strength admitted by the plan.
    fn delete_session(
        &self,
        plan: ProviderSessionManagementPlan,
        request: DeleteProviderSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionManagementOutcome, RuntimeFailure>>;
}
