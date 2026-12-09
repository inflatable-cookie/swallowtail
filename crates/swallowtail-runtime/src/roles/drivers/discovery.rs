use super::super::DiscoveryRequest;
use crate::{BoxFuture, HostServices, InstalledExecutableDiscoveryRequest, RuntimeFailure};
use swallowtail_core::DiscoveryOutcome;

/// Discovers provider instances without starting an inference operation.
pub trait DiscoveryDriver: Send + Sync {
    /// Discovers all provider instances visible within the prepared scope.
    fn discover(
        &self,
        request: DiscoveryRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<DiscoveryOutcome>, RuntimeFailure>>;

    /// Observes one exact installed executable target when supported.
    fn discover_installed_executable(
        &self,
        _request: InstalledExecutableDiscoveryRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<DiscoveryOutcome, RuntimeFailure>> {
        Box::pin(async {
            Err(RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
                "swallowtail.installed_executable.discovery_unsupported",
                "Driver does not support installed executable discovery",
            )))
        })
    }
}
