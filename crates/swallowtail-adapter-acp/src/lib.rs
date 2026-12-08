//! Descriptor-driven ACP v1 stdio adapter for host-approved harnesses.
//!
//! Select a descriptor explicitly. Each descriptor carries its own launch,
//! access, and exact-artifact evidence, while this crate owns the ACP lifecycle.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod access;
mod consumer_route_projection;
mod descriptor;
mod discovery;
mod driver;
#[macro_use]
mod failure;
mod harnesses;
mod mcp;
mod prepared;
mod selection;

pub use descriptor::AcpHarness;
pub use driver::AcpDriver;
pub use harnesses::{
    CLAUDE_AGENT, CLINE, COPILOT_CLI, CURSOR, DEEPAGENTS, GEMINI_CLI, GOOSE, GROK, KIMI, KIRO,
    OH_MY_PI, OPENCODE,
};
pub use mcp::{AcpMcpEmission, AcpMcpGate, AcpMcpPlacement};
pub use prepared::{
    AcpPreparationInput, AcpPreparationProbe, AcpPreparedIntegration, AcpPreparedSession,
    AcpSessionProfileInput, prepare_acp,
};
pub use swallowtail_acp_client::AcpHttpAdvertisement;
