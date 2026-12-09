#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#![allow(missing_docs, reason = "integration-test crate, not documented API")]
#[path = "../support/mod.rs"]
mod support;

#[path = "../pi_sdk_sidecar_artifact_identity.rs"]
mod pi_sdk_sidecar_artifact_identity;
#[path = "../pi_sdk_sidecar_identity.rs"]
mod pi_sdk_sidecar_identity;
#[path = "../sidecar_addable.rs"]
mod sidecar_addable;

#[path = "../sidecar_projection.rs"]
mod sidecar_projection;
