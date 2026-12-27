#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
use crate::support;

#[path = "app_server.rs"]
mod app_server;
#[path = "app_server_approvals.rs"]
mod app_server_approvals;
#[path = "app_server_chatgpt_astra_evidence.rs"]
mod app_server_chatgpt_astra_evidence;
#[path = "app_server_chatgpt_preflight.rs"]
mod app_server_chatgpt_preflight;
#[path = "app_server_lifecycle.rs"]
mod app_server_lifecycle;
#[cfg(unix)]
#[path = "app_server_native_command_approval.rs"]
mod app_server_native_command_approval;
#[path = "app_server_topology.rs"]
mod app_server_topology;
#[path = "app_server_turn_observation.rs"]
mod app_server_turn_observation;
#[path = "app_server_workspace.rs"]
mod app_server_workspace;
#[cfg(unix)]
#[path = "app_server_workspace_context.rs"]
mod app_server_workspace_context;
#[path = "legacy_version_dispatch.rs"]
mod legacy_version_dispatch;
