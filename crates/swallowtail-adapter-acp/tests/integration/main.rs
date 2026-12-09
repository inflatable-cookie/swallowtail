#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#![allow(missing_docs, reason = "integration-test crate, not documented API")]
use swallowtail_adapter_acp::{AcpDriver, AcpHarness};

#[path = "../conformance.rs"]
mod conformance;
#[path = "../goose/mod.rs"]
mod goose;
#[path = "../kiro/mod.rs"]
mod kiro;
#[path = "../qualification.rs"]
mod qualification;
#[path = "../support/mod.rs"]
mod support;
