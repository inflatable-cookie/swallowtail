use crate::{AcpDriver, failure::RouteFailure};
use swallowtail_core::DiscoveryOutcome;
use swallowtail_runtime::{
    BoxFuture, DiscoveryDriver, DiscoveryRequest, HostServices,
    InstalledExecutableDiscoveryRequest, RuntimeFailure,
    probe_installed_executable_version_with_arguments,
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
        let Some(claim) = harness.compatibility_claim() else {
            return Box::pin(async move {
                Err(harness.failure(
                    RouteFailure::VersionIncompatible,
                    format!("{} has no qualified ACP release", harness.label),
                ))
            });
        };
        Box::pin(async move {
            let outcome = probe_installed_executable_version_with_arguments(
                request,
                services,
                claim,
                harness.version.probe_args,
                harness.version.parse_stdout,
                harness.probe_codes,
                harness.label,
            )
            .await?;
            Ok(match harness.install_guidance {
                Some(guidance) => outcome.with_install_guidance(guidance),
                None => outcome,
            })
        })
    }
}
