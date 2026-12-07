use crate::{AcpDriver, failure::RouteFailure};
use swallowtail_core::DiscoveryOutcome;
use swallowtail_runtime::{
    BoxFuture, DiscoveryDriver, DiscoveryRequest, HostServices,
    InstalledExecutableDiscoveryRequest, RuntimeFailure, probe_installed_executable_version,
};

impl DiscoveryDriver for AcpDriver {
    fn discover(
        &self,
        _request: DiscoveryRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<DiscoveryOutcome>, RuntimeFailure>> {
        Box::pin(async {
            Err(self.harness.failure(
                RouteFailure::DiscoveryTargetRequired,
                format!(
                    "{} ACP discovery requires one explicit host-approved executable target",
                    self.harness.label
                ),
            ))
        })
    }

    fn discover_installed_executable(
        &self,
        request: InstalledExecutableDiscoveryRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<DiscoveryOutcome, RuntimeFailure>> {
        let harness = self.harness;
        Box::pin(probe_installed_executable_version(
            request,
            services,
            harness.compatibility_claim(),
            move |output| harness.version.parse_stdout(output),
            harness.probe_codes,
            harness.label,
        ))
    }
}
