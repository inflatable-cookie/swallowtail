// The consolidated suites keep per-suite instances of shared helper files,
// exactly as the former one-binary-per-suite layout did, so the same source
// file is still loaded as more than one module.
#![allow(clippy::duplicate_mod)]

#[path = "../claude_agent_sdk_identity.rs"]
mod claude_agent_sdk_identity;

#[path = "../claude_agent_sdk_mcp_status_rows.rs"]
mod claude_agent_sdk_mcp_status_rows;

#[path = "../claude_agent_sdk_native_read_mediation_limitation.rs"]
mod claude_agent_sdk_native_read_mediation_limitation;

#[path = "../claude_agent_sdk_native_proof_harness.rs"]
mod claude_agent_sdk_native_proof_harness;

#[path = "../claude_agent_sdk_0_3_322_identity.rs"]
mod claude_agent_sdk_0_3_322_identity;

#[path = "../claude_agent_sdk_node_22_23_3_identity.rs"]
mod claude_agent_sdk_node_22_23_3_identity;

#[path = "../sdk_support/mod.rs"]
mod sdk_support;
