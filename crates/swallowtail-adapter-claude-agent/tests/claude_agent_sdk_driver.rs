//! Provider-free driver proofs for the `claude-agent.sdk` route.
//!
//! Most cases run against a fake sidecar. The local registered-resume, registered-activity
//! and continuing draft cases run the shipped sidecar with an owned fake SDK under Node. No official SDK
//! package, downloaded native provider, login, or provider turn is involved.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]

mod sdk_support;

mod claude_agent_sdk_driver {
    mod activity_profile;
    pub(crate) mod cancellation;
    pub(crate) mod consumer_call_shapes;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mod continuing_draft;
    pub(crate) mod effort;
    pub(crate) mod framing;
    pub(crate) mod guardian;
    pub(crate) mod lifecycle;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mod local_sidecar;
    pub(crate) mod mcp;
    pub(crate) mod model;
    pub(crate) mod open_receipt;
    pub(crate) mod permission;
    pub(crate) mod readiness;
    pub(crate) mod registered_only;
    pub(crate) mod registered_tool;
    pub(crate) mod registered_tool_route;
    pub(crate) mod resume;
    pub(crate) mod selected_skill;
    pub(crate) mod stalls;
    pub(crate) mod usage;
}

use swallowtail_core::ExecutionHostId;

pub(crate) fn host_id(value: &str) -> ExecutionHostId {
    ExecutionHostId::new(value).expect("fixture execution host id is valid")
}
