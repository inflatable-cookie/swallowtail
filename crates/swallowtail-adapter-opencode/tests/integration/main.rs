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

#[path = "../http_support/mod.rs"]
mod http_support;

#[path = "../opencode_http_v2_selected_path.rs"]
mod opencode_http_v2_selected_path;
