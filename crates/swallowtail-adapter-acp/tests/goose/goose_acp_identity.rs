use serde_json::Value;
use swallowtail_adapter_acp::GOOSE;
use swallowtail_core::InterfaceVersion;
use swallowtail_testkit::{ConformanceAssertion, run_acp_single_turn_projection_assertions};

const IDENTITY: &str = include_str!("fixtures/goose-acp-1.46.0/identity.json");
const PROTOCOL: &str = include_str!("fixtures/goose-acp-1.46.0/protocol.json");

#[test]
fn frozen_identity_keeps_acp_separate_from_serve_and_with_builtin() {
    let identity: Value = serde_json::from_str(IDENTITY).expect("identity fixture");
    assert_eq!(identity["axis"], "goose.release");
    assert_eq!(identity["route"], "goose.acp");
    assert_eq!(identity["official"]["version"], "1.46.0");
    assert_eq!(
        identity["identity_decision"]["flatten_onto_goose_serve"],
        false
    );
    assert_eq!(identity["identity_decision"]["pass_with_builtin"], false);
    assert_eq!(identity["identity_decision"]["run_goose_configure"], false);
    assert_eq!(identity["identity_decision"]["map_session_load"], false);
    assert_eq!(
        identity["identity_decision"]["entrypoint"],
        serde_json::json!(["goose", "acp"])
    );

    let protocol: Value = serde_json::from_str(PROTOCOL).expect("protocol fixture");
    assert_eq!(
        protocol["selected_command"],
        serde_json::json!(["goose", "acp"])
    );
    assert_eq!(
        protocol["authority"]["swallowtail_passes_with_builtin"],
        false
    );
    assert_eq!(protocol["allow_always_unselected"], true);
    assert_eq!(protocol["auto_mode_unselected"], true);

    let claim = GOOSE.compatibility_claim().expect("goose claim");
    let version = InterfaceVersion::new(GOOSE.latest_qualified_release().expect("goose qualified"))
        .expect("qualified version");
    assert!(claim.assess(&version).is_permitted());
    assert!(
        GOOSE
            .release_binding(GOOSE.latest_qualified_release().expect("goose qualified"))
            .is_some()
    );
}

#[test]
fn provider_neutral_acp_projection_assertions_cover_goose_run_invariants() {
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
