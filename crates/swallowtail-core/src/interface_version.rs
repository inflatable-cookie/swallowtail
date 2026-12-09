#![deny(missing_docs)]

use crate::text_identity::text_identity;

mod assessment;
mod claim;
mod error;
mod ordering;

pub use assessment::{
    InterfaceCompatibilityAssessment, InterfaceCompatibilityMatch, InterfaceUnverifiedNewer,
};
pub use claim::{InterfaceCompatibilityClaim, InterfaceVersionSegment};
pub use error::InvalidInterfaceCompatibilityClaim;

text_identity!(InterfaceVersionAxis, "interface version axis");
text_identity!(InterfaceVersion, "interface version");
text_identity!(InterfaceBehaviorRevision, "interface behavior revision");
text_identity!(
    InterfaceCompatibilityClaimId,
    "interface compatibility claim id"
);

/// Accepted semantic version forms for an observed interface version.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SemanticVersionPolicy {
    /// Accept any valid semantic version.
    Any,
    /// Reject prereleases while retaining build metadata.
    Stable,
    /// Reject both prereleases and build metadata.
    StableWithoutBuildMetadata,
}

impl InterfaceVersion {
    /// Parses semantic version text and applies the requested release policy.
    ///
    /// # Errors
    ///
    /// Returns an error when the text is invalid or does not meet the policy.
    pub fn parse_semantic(
        value: &str,
        policy: SemanticVersionPolicy,
    ) -> Result<Self, InvalidInterfaceCompatibilityClaim> {
        let parsed = ordering::parse_semantic_version(value)?;
        let allowed = match policy {
            SemanticVersionPolicy::Any => true,
            SemanticVersionPolicy::Stable => parsed.pre.is_empty(),
            SemanticVersionPolicy::StableWithoutBuildMetadata => {
                parsed.pre.is_empty() && parsed.build.is_empty()
            }
        };
        if !allowed {
            return Err(InvalidInterfaceCompatibilityClaim::new(
                "Semantic version does not match the release policy",
            ));
        }
        Ok(Self(value.to_owned()))
    }
}

/// One exact, safe version point observed or selected for an interface axis.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct InterfaceVersionBinding {
    axis: InterfaceVersionAxis,
    version: InterfaceVersion,
}

impl InterfaceVersionBinding {
    /// Binds one version value to its exact interface axis.
    #[must_use]
    pub const fn new(axis: InterfaceVersionAxis, version: InterfaceVersion) -> Self {
        Self { axis, version }
    }

    /// Returns the interface axis.
    #[must_use]
    pub const fn axis(&self) -> &InterfaceVersionAxis {
        &self.axis
    }

    /// Returns the observed or selected version.
    #[must_use]
    pub const fn version(&self) -> &InterfaceVersion {
        &self.version
    }
}

/// Ordering scheme used to compare versions on one interface axis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InterfaceVersionScheme {
    /// Semantic version ordering.
    Semantic,
    /// Monotonically increasing integer ordering.
    Integer,
    /// Calendar-date ordering.
    CalendarDate,
    /// Exact equality only; no ordering is inferred.
    Opaque,
}

/// Maintainer support status for one qualified interface segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InterfaceSupportStatus {
    /// The claim's newest-revision segment: targeted for new integrations.
    Maintained,
    /// Retained for existing installed harnesses, not targeted for new
    /// integrations. Every segment whose behavior revision is not the
    /// claim's newest revision is deprecated by definition; removal is a
    /// called-out compatibility-window change, not an immediate schedule.
    Deprecated,
}

/// Policy for stable versions newer than the latest qualified segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InterfaceNewerVersionPosture {
    /// Reject every version outside qualified segments.
    QualifiedOnly,
    /// Admit stable newer versions with explicit unverified evidence.
    AllowUnverified,
}

#[cfg(test)]
#[path = "interface_version/tests.rs"]
mod tests;
