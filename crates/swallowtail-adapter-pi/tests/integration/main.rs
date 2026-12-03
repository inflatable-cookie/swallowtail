#[path = "../support/mod.rs"]
mod support;

#[path = "../compatibility_corpus.rs"]
mod compatibility_corpus;
#[path = "../driver.rs"]
mod driver;
#[path = "../input_callback_corpus.rs"]
mod input_callback_corpus;
#[path = "../pi_acp_identity.rs"]
mod pi_acp_identity;
#[path = "../pi_rpc_0_84_4_identity.rs"]
mod pi_rpc_0_84_4_identity;
#[path = "../pi_rpc_0_85_1_identity.rs"]
mod pi_rpc_0_85_1_identity;
#[path = "../pi_rpc_1_4_0_identity.rs"]
mod pi_rpc_1_4_0_identity;
#[path = "../pi_rpc_1_6_0_identity.rs"]
mod pi_rpc_1_6_0_identity;
#[path = "../pi_rpc_1_8_0_identity.rs"]
mod pi_rpc_1_8_0_identity;
#[path = "../pi_rpc_identity.rs"]
mod pi_rpc_identity;
#[path = "../pi_sdk_sidecar_artifact_identity.rs"]
mod pi_sdk_sidecar_artifact_identity;
#[path = "../pi_sdk_sidecar_identity.rs"]
mod pi_sdk_sidecar_identity;
#[path = "../prepared_facade.rs"]
mod prepared_facade;
#[path = "../sidecar_addable.rs"]
mod sidecar_addable;
#[path = "../structured_run.rs"]
mod structured_run;
#[path = "../usage_corpus.rs"]
mod usage_corpus;

#[cfg(feature = "live-probes")]
#[path = "../live_installed_probe.rs"]
mod live_installed_probe;
