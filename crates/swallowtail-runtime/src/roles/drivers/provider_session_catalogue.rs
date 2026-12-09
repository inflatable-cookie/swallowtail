use crate::{
    BoxFuture, HostServices, ProviderSessionCatalogueOutcome, ProviderSessionCataloguePlan,
    ProviderSessionCatalogueRequest, ProviderSessionOperationFailure,
};

/// Read-only discovery of provider-owned sessions within one prepared scope.
pub trait ProviderSessionCatalogueDriver: Send + Sync {
    /// Lists provider-owned sessions without importing or mutating them.
    fn list_provider_sessions(
        &self,
        plan: ProviderSessionCataloguePlan,
        request: ProviderSessionCatalogueRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionCatalogueOutcome, ProviderSessionOperationFailure>>;
}
