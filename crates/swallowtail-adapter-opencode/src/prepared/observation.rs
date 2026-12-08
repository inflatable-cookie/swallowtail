use swallowtail_core::{InterfaceCompatibilityAssessment, InterfaceVersionBinding};

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ApprovedEndpoint(String);

impl ApprovedEndpoint {
    pub(crate) const fn new(value: String) -> Self {
        Self(value)
    }

    pub(crate) fn matches(&self, value: &str) -> bool {
        self.0 == value
    }
}

impl std::fmt::Debug for ApprovedEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("<host-approved OpenCode endpoint>")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Exact server-version evidence retained by a prepared integration.
pub struct OpenCodePreparedServerObservation {
    endpoint: ApprovedEndpoint,
    binding: InterfaceVersionBinding,
    compatibility: InterfaceCompatibilityAssessment,
}

impl OpenCodePreparedServerObservation {
    pub(super) const fn new(
        endpoint: ApprovedEndpoint,
        binding: InterfaceVersionBinding,
        compatibility: InterfaceCompatibilityAssessment,
    ) -> Self {
        Self {
            endpoint,
            binding,
            compatibility,
        }
    }

    pub(crate) const fn endpoint(&self) -> &ApprovedEndpoint {
        &self.endpoint
    }

    /// Returns the observed semantic-version binding.
    #[must_use]
    pub const fn binding(&self) -> &InterfaceVersionBinding {
        &self.binding
    }

    /// Returns the compatibility assessment for the observed server.
    #[must_use]
    pub const fn compatibility(&self) -> &InterfaceCompatibilityAssessment {
        &self.compatibility
    }

    /// Reports whether the version has qualified behavior evidence.
    #[must_use]
    pub const fn is_qualified(&self) -> bool {
        matches!(
            self.compatibility,
            InterfaceCompatibilityAssessment::Qualified(_)
        )
    }
}
