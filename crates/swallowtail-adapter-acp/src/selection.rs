use crate::{AcpHarness, failure::RouteFailure};
use swallowtail_core::{InterfaceCompatibilityClaim, InterfaceVersionBinding, PreflightPlan};
use swallowtail_runtime::RuntimeFailure;

/// Installed release identity supplied by a descriptor.
pub(crate) struct VersionProbe {
    pub executable: &'static str,
    pub probe_args: &'static [&'static str],
    pub axis: &'static str,
    pub latest_qualified: Option<&'static str>,
    pub claim: Option<fn() -> InterfaceCompatibilityClaim>,
    pub bind: fn(&str) -> Option<InterfaceVersionBinding>,
    pub parse_stdout: fn(&[u8]) -> Option<InterfaceVersionBinding>,
}

impl AcpHarness {
    /// Binds exact harness version text to the descriptor's release axis.
    ///
    /// The compatibility claim classifies the binding independently.
    #[must_use]
    pub fn release_binding(&self, value: &str) -> Option<InterfaceVersionBinding> {
        (self.version.bind)(value)
    }

    /// Returns the latest release in this descriptor's qualified evidence, if any.
    #[must_use]
    pub fn latest_qualified_release(&self) -> Option<&'static str> {
        self.version.latest_qualified
    }

    /// Returns the exact release claim from the descriptor's retained evidence, if any.
    #[must_use]
    pub fn compatibility_claim(&self) -> Option<InterfaceCompatibilityClaim> {
        self.version.claim.map(|claim| claim())
    }

    pub(crate) fn select_plan(
        &self,
        plan: &PreflightPlan,
    ) -> Result<InterfaceVersionBinding, RuntimeFailure> {
        let Some(claim) = self.compatibility_claim() else {
            return Err(self.failure(
                RouteFailure::VersionIncompatible,
                format!("{} has no qualified ACP release", self.label),
            ));
        };
        let mut bindings = plan
            .interface_versions()
            .filter(|binding| binding.axis() == claim.axis());
        let binding = bindings.next().ok_or_else(|| {
            self.failure(
                RouteFailure::VersionMissing,
                format!(
                    "{} ACP plan is missing its exact release version",
                    self.label
                ),
            )
        })?;
        if bindings.next().is_some() {
            return Err(self.failure(
                RouteFailure::VersionAmbiguous,
                format!(
                    "{} ACP plan contains more than one release version",
                    self.label
                ),
            ));
        }
        let assessment = claim.assess(binding.version());
        if assessment != plan.assess_interface_version(binding) || !assessment.is_permitted() {
            return Err(self.failure(
                RouteFailure::VersionIncompatible,
                format!(
                    "{} release version is incompatible with the ACP driver",
                    self.label
                ),
            ));
        }
        Ok(binding.clone())
    }
}
