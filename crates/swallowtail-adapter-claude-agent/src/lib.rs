//! Claude Agent SDK sidecar integration for Swallowtail.
//!
//! `claude-agent.sdk` is the specialised Tier-1 Claude route.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Claude Agent SDK sidecar route: asset, identity, private wire, and driver.
pub mod sdk;

// Share the owned sidecar fixtures with the integration targets. The
// experimental preparation switch is only accessible inside this crate.
#[cfg(test)]
extern crate self as swallowtail_adapter_claude_agent;

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "owned test fixtures"
)]
#[path = "../tests/sdk_support/mod.rs"]
mod sdk_support;

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "owned test fixtures"
)]
#[path = "../tests/sidecar_asset_support/mod.rs"]
#[allow(
    dead_code,
    reason = "the unit target uses only the prepared-driver fixture"
)]
mod sidecar_asset_support;
