#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#![allow(missing_docs, reason = "integration-test crate, not documented API")]
#[path = "../connection_lifecycle_admission.rs"]
mod connection_lifecycle_admission;
#[path = "../connection_lifecycle_refresh.rs"]
mod connection_lifecycle_refresh;
#[path = "../connection_lifecycle_store.rs"]
mod connection_lifecycle_store;
#[cfg(unix)]
#[path = "../durable_store.rs"]
mod durable_store;
#[path = "../hosted_services.rs"]
mod hosted_services;
#[path = "../local_composition.rs"]
mod local_composition;
#[path = "../local_services.rs"]
mod local_services;
#[path = "../reserved_tasks.rs"]
mod reserved_tasks;
#[path = "../sign_in_ports.rs"]
mod sign_in_ports;
#[path = "../watcher_bridge.rs"]
mod watcher_bridge;
#[path = "../working_resource_io.rs"]
mod working_resource_io;

#[cfg(feature = "mediated-stdio-proxy")]
#[path = "../registered_tool_proxy.rs"]
mod registered_tool_proxy;
