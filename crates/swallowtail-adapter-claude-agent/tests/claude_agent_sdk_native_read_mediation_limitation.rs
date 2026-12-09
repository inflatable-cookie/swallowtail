//! Provider-free binding of Desktop g02.049's native-read mediation limit.
//!
//! Research 303 scores the merged successor capsule: native `Read` completed
//! under SDK `default` with zero recorded `canUseTool` callbacks or decisions
//! and an unchanged fixture. This file never contacts a provider.
//!
//! The capsules ran on the frozen live tuple, so the fixture binds to the
//! live-qualified point, not to the route's moving wrapper/native axes.

use serde_json::Value;
use swallowtail_adapter_claude_agent::sdk::registered_tool::{
    CLAUDE_AGENT_SDK_LIVE_QUALIFIED_NATIVE_VERSION, CLAUDE_AGENT_SDK_LIVE_QUALIFIED_SDK_VERSION,
};
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG, CLAUDE_AGENT_SDK_WIRE,
};

const EVIDENCE: &str =
    include_str!("fixtures/claude-agent-sdk-0.3.259/native-read-mediation-limitation.json");

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("frozen evidence is valid JSON")
}

#[test]
fn the_limitation_does_not_flip_emitted_callback_or_registered_tool_truths() {
    let evidence = json(EVIDENCE);
    let tuple = &evidence["tuple"];
    assert_eq!(tuple["sdk"], CLAUDE_AGENT_SDK_LIVE_QUALIFIED_SDK_VERSION);
    assert_eq!(
        tuple["native"],
        CLAUDE_AGENT_SDK_LIVE_QUALIFIED_NATIVE_VERSION
    );
    assert_eq!(tuple["node"], "22.23.2");
    // The sidecar source tag moves with every coordinated release. The
    // capsules ran the exact source build frozen in this fixture, so the
    // tuple binds to that source's coordinated version and is never
    // silently rebased onto a newer tag; the live source tag shares only
    // the asset lineage prefix.
    let frozen_source_tag = evidence["source"]["tag"]
        .as_str()
        .expect("frozen source tag");
    let frozen_version = frozen_source_tag
        .strip_prefix('v')
        .expect("versioned frozen source tag");
    assert_eq!(
        tuple["sidecar_source_tag"],
        format!("swallowtail-claude-agent-sdk-sidecar@{frozen_version}")
    );
    assert!(
        CLAUDE_AGENT_SDK_SIDECAR_SOURCE_TAG.starts_with("swallowtail-claude-agent-sdk-sidecar@")
    );
    assert_eq!(tuple["sidecar_wire"], CLAUDE_AGENT_SDK_WIRE);
    assert_eq!(tuple["permission_mode"], "default");
    assert_eq!(tuple["model"], "claude-sonnet-5");
    assert_eq!(tuple["allowed_tools"], "omitted");

    let retained = &evidence["retained"];
    assert_eq!(retained["permission_exchange"], "Yes");
    assert_eq!(
        retained["permission_exchange_scope"],
        "SDK-emitted canUseTool callbacks only"
    );
    assert_eq!(retained["registered_tools"], "Yes");
    assert_eq!(retained["bounded_workspace_text_write"], "No");
    assert_eq!(
        evidence["limitation"],
        "universal native-tool canUseTool mediation is unavailable on the qualified tuple"
    );
    let non_claims = evidence["non_claims"].as_array().expect("non-claims");
    assert!(
        non_claims
            .iter()
            .any(|claim| claim == "universal native-tool canUseTool mediation")
    );
}
