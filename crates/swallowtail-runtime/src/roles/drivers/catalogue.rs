use super::super::ModelCatalogRequest;
use crate::{BoxFuture, HostServices, RuntimeFailure};
use swallowtail_core::{ModelCatalogEntry, PreflightPlan};

/// Lists models available through one prepared provider instance.
pub trait ModelCatalogDriver: Send + Sync {
    /// Lists the models admitted by the supplied preflight plan.
    fn list_models(
        &self,
        plan: PreflightPlan,
        request: ModelCatalogRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<ModelCatalogEntry>, RuntimeFailure>>;
}
