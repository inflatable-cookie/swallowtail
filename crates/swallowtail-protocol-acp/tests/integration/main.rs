#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#![allow(missing_docs, reason = "integration-test crate, not documented API")]
#[path = "../protocol_suite.rs"]
mod protocol_suite;

#[path = "../transport_suite.rs"]
mod transport_suite;

#[path = "../claude_agent_support/mod.rs"]
mod claude_agent_support;
#[path = "../support/mod.rs"]
mod support;
