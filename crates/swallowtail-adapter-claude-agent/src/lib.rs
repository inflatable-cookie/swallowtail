//! Claude Agent SDK sidecar integration for Swallowtail.
//!
//! `claude-agent.sdk` is the specialised Tier-1 route in this crate. The
//! generic ACP descriptor for `claude-agent.acp` lives in
//! `swallowtail-adapter-acp`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Claude Agent SDK sidecar route: asset, identity, private wire, and driver.
pub mod sdk;
