use serde_json::Value;
use swallowtail_adapter_acp::KIRO;
use swallowtail_core::InterfaceVersion;
use swallowtail_testkit::{ConformanceAssertion, run_acp_single_turn_projection_assertions};

const IDENTITY: &str = include_str!("fixtures/kiro-acp-2.18.1/identity.json");
const PROTOCOL: &str = include_str!("fixtures/kiro-acp-2.18.1/protocol.json");

#[test]
fn frozen_identity_keeps_acp_separate_from_headless_cloud_and_content_field() {
    let identity: Value = serde_json::from_str(IDENTITY).expect("identity fixture");
    assert_eq!(identity["axis"], "kiro-cli.release");
    assert_eq!(identity["route"], "kiro.acp");
    // The frozen 2.18.1 corpus stays as historical baseline identity; the
    // qualified claim is now exact 2.21.4 (see fixtures/kiro-acp-2.21.4).
    assert_eq!(identity["official"]["version"], "2.18.1");
    assert_eq!(
        KIRO.latest_qualified_release().expect("kiro qualified"),
        "2.21.4"
    );
    assert_eq!(
        identity["identity_decision"]["flatten_onto_kiro_headless"],
        false
    );
    assert_eq!(identity["identity_decision"]["flatten_onto_cloud"], false);
    assert_eq!(identity["identity_decision"]["pass_agent_flag"], false);
    assert_eq!(identity["identity_decision"]["run_kiro_login"], false);
    assert_eq!(
        identity["identity_decision"]["bind_kiro_api_key_lease"],
        false
    );
    assert_eq!(identity["identity_decision"]["map_session_load"], false);
    assert_eq!(
        identity["identity_decision"]["send_prompt_field_content"],
        false
    );
    assert_eq!(
        identity["identity_decision"]["entrypoint"],
        serde_json::json!(["kiro-cli", "acp"])
    );

    let protocol: Value = serde_json::from_str(PROTOCOL).expect("protocol fixture");
    assert_eq!(
        protocol["selected_command"],
        serde_json::json!(["kiro-cli", "acp"])
    );
    assert_eq!(protocol["prompt"]["field"], "prompt");
    assert_eq!(
        protocol["prompt"]["docs_example_field_content_rejected"],
        true
    );
    assert_eq!(protocol["authority"]["swallowtail_passes_cloud"], false);
    assert_eq!(
        protocol["authority"]["swallowtail_passes_agent_flag"],
        false
    );
    assert_eq!(protocol["permission"]["allow_always_unselected"], true);

    let claim = KIRO.compatibility_claim().expect("kiro claim");
    let version = InterfaceVersion::new(KIRO.latest_qualified_release().expect("kiro qualified"))
        .expect("qualified version");
    assert!(claim.assess(&version).is_permitted());
    assert!(
        KIRO.release_binding(KIRO.latest_qualified_release().expect("kiro qualified"))
            .is_some()
    );
}

#[test]
fn provider_neutral_acp_projection_assertions_cover_kiro_run_invariants() {
    let report = run_acp_single_turn_projection_assertions();
    for assertion in [
        ConformanceAssertion::PreflightBeforeSideEffects,
        ConformanceAssertion::OrderedEvents,
        ConformanceAssertion::SingleTerminalOutcome,
        ConformanceAssertion::CancellationAndTimeoutDistinct,
        ConformanceAssertion::CleanupRemainsVisible,
        ConformanceAssertion::DurableRetentionExplicit,
    ] {
        assert!(
            report.covers(assertion),
            "{assertion:?} must remain a provider-neutral ACP assertion"
        );
    }
}
