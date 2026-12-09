use crate::{
    BoxFuture, HostServices, ProviderSessionReconciliationOutcome,
    ProviderSessionReconciliationPlan, ProviderSessionReconciliationRequest, RuntimeFailure,
};

/// Read-only observation of provider work left attached to a durable session.
///
/// This role grants no cancellation, callback, continuation, or session-import
/// authority.
pub trait ProviderSessionReconciliationDriver: Send + Sync {
    /// Observes an interrupted turn on one admitted provider session.
    fn reconcile_provider_session(
        &self,
        plan: ProviderSessionReconciliationPlan,
        request: ProviderSessionReconciliationRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionReconciliationOutcome, RuntimeFailure>>;
}
