// The consolidated suites keep per-suite instances of shared helper files,
// exactly as the former one-binary-per-suite layout did, so the same source
// file is still loaded as more than one module.
#![allow(clippy::duplicate_mod)]

#[path = "../http_support/mod.rs"]
mod http_support;

#[path = "../opencode_http_v2_selected_path.rs"]
mod opencode_http_v2_selected_path;

#[path = "../acp_suite.rs"]
mod acp_suite;

#[path = "../acp_prepared_facade.rs"]
mod acp_prepared_facade;

#[path = "../opencode_acp_1_19_5_delta_ledger.rs"]
mod opencode_acp_1_19_5_delta_ledger;
