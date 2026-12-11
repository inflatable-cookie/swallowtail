//! Host-approved local execution services for Swallowtail.
//!
//! This crate owns concrete operating-system process, endpoint, credential,
//! materialization, and time behavior. Drivers receive only host-approved
//! values through opaque references and scoped grants.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod attachment;
mod captured_manifest;
mod captured_source;
mod checked_node;
mod child;
mod connection_lifecycle;
mod credential;
mod deadline;
#[cfg(unix)]
mod durable_store;
mod executable_launch;
mod file_lock;
mod guarded_capture;
mod host;
mod hosted;
mod installed_target;
mod limits;
mod materialization;
mod network;
mod operation_bridge;
pub use operation_bridge::OperationBridgeCleanupCause;
mod output;
mod process;
mod process_exit;
mod process_reader;
mod registered_tool;
pub use registered_tool::{RegisteredToolProxyLaunch, wire};
mod schema;
mod services;
mod sign_in;
mod task;
mod trusted_runtime;
mod watcher;
mod watcher_bridge;
mod working_resource;
mod working_resource_io;

pub use captured_source::{
    LocalCapturedGraph, LocalCapturedImport, LocalCapturedLaunchFingerprint,
    LocalCapturedNodeRecipe, LocalCapturedSources, LocalExpectedSource,
};
pub use checked_node::LocalCheckedNodeLaunch;
pub use connection_lifecycle::{JsonFileConnectionLifecycleStore, MemoryConnectionLifecycleStore};
pub use executable_launch::LocalExecutableLaunch;
pub use guarded_capture::capture_frozen_guarded_recipe;
pub use host::{LocalProcessHost, LocalProcessHostBuilder};
pub use limits::{LocalMaterializationLimits, LocalProcessLimits};
pub use services::LocalHostServices;
pub use sign_in::{LocalSignInCall, LocalSignInPorts};
pub use task::LocalScopedTaskService;
pub use trusted_runtime::{LocalRuntimeTrust, LocalTrustedRuntime};
pub use watcher_bridge::WatcherBridgeProofKind;
