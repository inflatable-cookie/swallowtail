// The consolidated suites keep per-suite instances of shared helper files,
// exactly as the former one-binary-per-suite layout did, so the same source
// file is still loaded as more than one module.
#![allow(clippy::duplicate_mod)]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#![allow(missing_docs, reason = "integration-test crate, not documented API")]

#[path = "../claude_agent_sdk_identity.rs"]
mod claude_agent_sdk_identity;

#[path = "../claude_agent_sdk_native_read_mediation_limitation.rs"]
mod claude_agent_sdk_native_read_mediation_limitation;

#[path = "../claude_agent_sdk_native_proof_harness.rs"]
mod claude_agent_sdk_native_proof_harness;

#[path = "../claude_agent_sdk_0_3_322_identity.rs"]
mod claude_agent_sdk_0_3_322_identity;

#[path = "../claude_agent_sdk_node_22_23_3_identity.rs"]
mod claude_agent_sdk_node_22_23_3_identity;

#[path = "../claude_agent_sdk_subscription_preflight.rs"]
mod claude_agent_sdk_subscription_preflight;

#[path = "../sdk_support/mod.rs"]
mod sdk_support;
