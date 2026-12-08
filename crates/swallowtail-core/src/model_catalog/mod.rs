#![deny(missing_docs)]

use crate::diagnostic::{ValueRequired, required_text};
use crate::runtime_identity::IntegrationFamilyId;

/// Mutable observations from one exact catalogue source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelCatalogObservations {
    source: IntegrationFamilyId,
    provider_display_name: Option<String>,
    tool_calling_supported: Option<bool>,
}

impl ModelCatalogObservations {
    /// Starts an observation set tied to one exact integration source.
    #[must_use]
    pub fn new(source: IntegrationFamilyId) -> Self {
        Self {
            source,
            provider_display_name: None,
            tool_calling_supported: None,
        }
    }

    /// Adds the provider's validated display name for the model.
    pub fn with_provider_display_name(
        mut self,
        provider_display_name: impl Into<String>,
    ) -> Result<Self, ValueRequired> {
        self.provider_display_name = Some(required_text(
            "provider display name",
            provider_display_name,
        )?);
        Ok(self)
    }

    #[must_use]
    /// Records whether the catalogue explicitly advertises tool calling.
    pub const fn with_tool_calling_supported(mut self, supported: bool) -> Self {
        self.tool_calling_supported = Some(supported);
        self
    }

    #[must_use]
    /// Returns the integration family that supplied these observations.
    pub const fn source(&self) -> &IntegrationFamilyId {
        &self.source
    }

    #[must_use]
    /// Returns the provider's model display name, when observed.
    pub fn provider_display_name(&self) -> Option<&str> {
        self.provider_display_name.as_deref()
    }

    #[must_use]
    /// Returns explicit tool-calling support evidence, when supplied.
    pub const fn tool_calling_supported(&self) -> Option<bool> {
        self.tool_calling_supported
    }
}
