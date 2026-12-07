use crate::{AcpHarness, failure::RouteFailure};
use serde_json::{Value, json};
use std::fmt;
use swallowtail_acp_client::{AcpRemoteMcpPlacement, redacted_mcp_servers_debug};
use swallowtail_runtime::RuntimeFailure;

pub(crate) const HTTP_MCP_PLACEMENT: &str = "consumer-supplied-http";

/// A frozen provider gate between ACP declaration and MCP use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AcpMcpGate {
    /// Frozen evidence does not establish an HTTP advertisement.
    InitializeAdvertisementUnproven,
    /// Provider governance can disable the session-injected servers.
    GovernanceDisabled,
    /// Session-injected entries can override agent configuration.
    AgentConfigurationOverride,
}

/// A consumer MCP declaration. Debug redacts URL and header values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcpMcpPlacement {
    inner: AcpRemoteMcpPlacement,
    sse: bool,
}

impl AcpMcpPlacement {
    /// Declares a streamable-HTTP server. The harness validates the reserved name before use.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        url: impl Into<String>,
        headers: impl Into<Vec<(String, String)>>,
    ) -> Self {
        Self {
            inner: AcpRemoteMcpPlacement::new(name, url, headers),
            sse: false,
        }
    }

    /// Models a legacy SSE entry so the adapter can explicitly reject it.
    #[must_use]
    pub fn sse(
        name: impl Into<String>,
        url: impl Into<String>,
        headers: impl Into<Vec<(String, String)>>,
    ) -> Self {
        Self {
            sse: true,
            ..Self::new(name, url, headers)
        }
    }

    pub(crate) const fn is_http(&self) -> bool {
        !self.sse
    }
}

/// Evidence that one HTTP declaration can be serialized for `session/new`.
///
/// The encoded URL and header values are redacted in Debug. Provider
/// advertisement and honouring require separate observations.
pub struct AcpMcpEmission {
    value: Value,
    gates: &'static [AcpMcpGate],
}

impl AcpMcpEmission {
    /// Returns the descriptor's frozen provider gates.
    #[must_use]
    pub const fn gates(&self) -> &'static [AcpMcpGate] {
        self.gates
    }

    /// Reports whether this evidence proves provider honouring.
    #[must_use]
    pub const fn is_honoured(&self) -> bool {
        false
    }
}

impl fmt::Debug for AcpMcpEmission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AcpMcpEmission")
            .field("entries", &redacted_mcp_servers_debug(&self.value))
            .field("gates", &self.gates)
            .field("honoured", &self.is_honoured())
            .finish()
    }
}

impl AcpHarness {
    /// Returns the route-owned name for an optional HTTP entry, if supported.
    #[must_use]
    pub fn http_mcp_server_name(&self) -> Option<&'static str> {
        self.http_mcp
            .as_ref()
            .map(|mcp| mcp.diagnostics.reserved_name)
    }

    /// Validates and serializes one HTTP declaration against this descriptor.
    pub fn encode_http_mcp(
        &self,
        placement: &AcpMcpPlacement,
    ) -> Result<AcpMcpEmission, RuntimeFailure> {
        let mcp = self.http_mcp.as_ref().ok_or_else(|| {
            self.failure(
                RouteFailure::McpPlacementUnsupported,
                format!("{} ACP does not offer consumer MCP placement", self.label),
            )
        })?;
        if !placement.is_http() {
            return Err(self.failure(
                RouteFailure::McpSseUnsupported,
                format!(
                    "{} ACP does not offer sse MCP entries; the provider rejects SSE",
                    self.label
                ),
            ));
        }
        Ok(AcpMcpEmission {
            value: json!([placement.inner.to_acp_http_value(&mcp.diagnostics)?]),
            gates: mcp.gates,
        })
    }

    pub(crate) fn production_mcp_servers(
        &self,
        placement: Option<&AcpMcpPlacement>,
    ) -> Result<Value, RuntimeFailure> {
        match placement {
            None => Ok(json!([])),
            Some(placement) => self
                .encode_http_mcp(placement)
                .map(|emission| emission.value),
        }
    }
}
