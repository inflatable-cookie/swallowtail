use crate::{AcpHarness, failure::RouteFailure};
use swallowtail_core::{
    InterfaceBehaviorRevision, InterfaceCompatibilityClaim, InterfaceCompatibilityClaimId,
    InterfaceNewerVersionPosture, InterfaceSupportStatus, InterfaceVersion, InterfaceVersionAxis,
    InterfaceVersionBinding, InterfaceVersionScheme, InterfaceVersionSegment, PreflightPlan,
};
use swallowtail_runtime::RuntimeFailure;

pub(crate) struct VersionProbe {
    pub executable: &'static str,
    pub axis: &'static str,
    pub claim_id: &'static str,
    pub behavior: &'static str,
    pub qualified: &'static [&'static str],
    pub newer: InterfaceNewerVersionPosture,
}

impl VersionProbe {
    fn claim(&self) -> Option<InterfaceCompatibilityClaim> {
        let axis = InterfaceVersionAxis::new(self.axis).ok()?;
        let id = InterfaceCompatibilityClaimId::new(self.claim_id).ok()?;
        let behavior = InterfaceBehaviorRevision::new(self.behavior).ok()?;
        let segments = self
            .qualified
            .iter()
            .map(|release| {
                InterfaceVersion::new(*release).map(|version| {
                    InterfaceVersionSegment::exact(
                        version,
                        behavior.clone(),
                        InterfaceSupportStatus::Maintained,
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        InterfaceCompatibilityClaim::new(
            id,
            axis,
            InterfaceVersionScheme::Semantic,
            self.newer,
            segments,
            [],
        )
        .ok()
    }

    pub fn parse_stdout(&self, output: &[u8]) -> Option<InterfaceVersionBinding> {
        let output = std::str::from_utf8(output).ok()?;
        let exact = output.strip_suffix('\n').unwrap_or(output);
        let exact = exact
            .strip_prefix(self.executable)
            .and_then(|rest| rest.strip_prefix(' '))
            .unwrap_or(exact);
        self.bind(exact)
    }

    fn bind(&self, value: &str) -> Option<InterfaceVersionBinding> {
        if value.is_empty() || value.len() > 32 || value.trim() != value {
            return None;
        }
        let parsed = semver::Version::parse(value).ok()?;
        if !parsed.pre.is_empty() || !parsed.build.is_empty() {
            return None;
        }
        let admits = match self.newer {
            InterfaceNewerVersionPosture::AllowUnverified => {
                parsed >= semver::Version::parse(self.qualified.first()?).ok()?
            }
            InterfaceNewerVersionPosture::QualifiedOnly => self.qualified.contains(&value),
        };
        let axis = InterfaceVersionAxis::new(self.axis).ok()?;
        let version = InterfaceVersion::new(value).ok()?;
        admits.then_some(InterfaceVersionBinding::new(axis, version))
    }
}

impl AcpHarness {
    /// Binds exact stable version text for the harness's release axis.
    ///
    /// The compatibility claim classifies the binding independently.
    #[must_use]
    pub fn release_binding(&self, value: &str) -> Option<InterfaceVersionBinding> {
        self.version.bind(value)
    }

    /// Returns the latest release in this descriptor's qualified evidence.
    #[must_use]
    pub fn latest_qualified_release(&self) -> &'static str {
        self.version
            .qualified
            .last()
            .expect("a descriptor has qualified evidence")
    }

    /// Returns the exact release claim from the descriptor's retained evidence.
    #[must_use]
    pub fn compatibility_claim(&self) -> InterfaceCompatibilityClaim {
        self.version
            .claim()
            .expect("static descriptor claim is valid")
    }

    pub(crate) fn select_plan(
        &self,
        plan: &PreflightPlan,
    ) -> Result<InterfaceVersion, RuntimeFailure> {
        let claim = self.compatibility_claim();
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
        if assessment != plan.assess_interface_version(binding)
            || !assessment.is_permitted()
            || assessment
                .behavior_revision()
                .is_none_or(|revision| revision.as_str() != self.version.behavior)
        {
            return Err(self.failure(
                RouteFailure::VersionIncompatible,
                format!(
                    "{} release version is incompatible with the ACP driver",
                    self.label
                ),
            ));
        }
        Ok(binding.version().clone())
    }
}
