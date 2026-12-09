use crate::{
    BoxFuture, HostServices, ProviderSessionImportOutcome, ProviderSessionImportPlan,
    ProviderSessionImportRequest, ProviderSessionOperationFailure,
};

/// Read-only revalidation and binding issue for one explicitly selected session.
pub trait ProviderSessionImportDriver: Send + Sync {
    /// Revalidates and imports one explicitly selected provider session.
    fn import_provider_session(
        &self,
        plan: ProviderSessionImportPlan,
        request: ProviderSessionImportRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionImportOutcome, ProviderSessionOperationFailure>>;
}
