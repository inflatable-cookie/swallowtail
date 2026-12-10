#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#![allow(missing_docs, reason = "integration-test crate, not documented API")]
#[path = "../conformance_suite.rs"]
mod conformance_suite;
#[path = "../durable_store.rs"]
mod durable_store;
#[path = "../scripted_process_latch.rs"]
mod scripted_process_latch;
#[path = "../threaded_task_join.rs"]
mod threaded_task_join;
#[path = "../working_resource_io.rs"]
mod working_resource_io;
