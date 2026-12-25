//! Sidecar-level falsification of the shipped Claude Agent SDK asset.
//!
//! This runs the real `claude-agent-sdk-sidecar.mjs` under Node against a fake
//! SDK module and a fake native child. It is provider-free by construction:
//! nothing is installed, the official package is never present, no credential
//! exists, and no provider session is opened. What it proves is exactly the
//! part a Rust-side fake cannot: how the asset drives the SDK's own option
//! surface and `canUseTool` contract.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]

#[path = "sidecar_asset_support/auth_evidence.rs"]
mod auth_evidence;
#[path = "sidecar_asset_support/incremental_text.rs"]
mod incremental_text;
#[allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
mod sdk_support;
mod sidecar_asset_support;
#[path = "sidecar_asset_support/trusted_project.rs"]
mod trusted_project;
#[path = "sidecar_asset_support/turn_control.rs"]
mod turn_control;

use futures_executor::block_on;
use sdk_support::{SdkFixtureHost, SdkScenario, cleanup_request, preparation};
use serde_json::{Value, json};
use sidecar_asset_support::SidecarProcess;
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_NATIVE_AXIS, CLAUDE_AGENT_SDK_PACKAGE_AXIS, ClaudeAgentSdkPackageNativePair,
    prepare_claude_agent_sdk_session,
};
use swallowtail_runtime::InteractiveSessionHandle;

const EVIDENCE_BOUNDS: &str = include_str!("fixtures/claude-agent-sdk/model-evidence-bounds.json");
const CARD126_SELECTED_SKILL: &str =
    include_str!("fixtures/claude-agent-sdk-v1/selected-skill-bundle-card126.json");

fn for_each_parallel<T: Sync>(items: &[T], work: impl Fn(usize, &T) + Sync) {
    let workers = std::thread::available_parallelism()
        .map_or(4, std::num::NonZeroUsize::get)
        .clamp(1, items.len().max(1))
        .min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(item) = items.get(index) else {
                        break;
                    };
                    work(index, item);
                }
            });
        }
    });
}

#[test]
fn all_maintained_pairs_flow_from_prepared_plan_into_the_shipped_sidecar() {
    assert_eq!(ClaudeAgentSdkPackageNativePair::maintained().len(), 65);
    for_each_parallel(
        &ClaudeAgentSdkPackageNativePair::maintained()[..12],
        |index, &pair| {
            let host_id = swallowtail_core::ExecutionHostId::new(format!(
                "claude-agent-sdk.fixture.pair-{index}"
            ))
            .expect("fixture host id is valid");
            let preparation = preparation(host_id.clone());
            let preparation = if pair == ClaudeAgentSdkPackageNativePair::DEFAULT {
                preparation
            } else {
                preparation.with_package_native_pair(pair)
            };
            let prepared = prepare_claude_agent_sdk_session(
                preparation,
                swallowtail_runtime::SessionOptions::default(),
            )
            .expect("each maintained exact pair prepares");
            let plan_versions: Vec<_> = prepared
                .plan()
                .interface_versions()
                .map(|binding| (binding.axis().as_str(), binding.version().as_str()))
                .collect();
            assert!(
                plan_versions.contains(&(CLAUDE_AGENT_SDK_PACKAGE_AXIS, pair.package_version()))
            );
            assert!(plan_versions.contains(&(CLAUDE_AGENT_SDK_NATIVE_AXIS, pair.native_version())));

            let listing_host = SdkFixtureHost::new(SdkScenario::SessionListing);
            let listing = block_on(prepared.list_sessions(listing_host.services(host_id.clone())))
                .expect("prepared listing carries the selected pair");
            assert_eq!(listing.len(), 1);
            let list = listing_host
                .inputs()
                .into_iter()
                .find(|record| record["command"] == "list_sessions")
                .expect("driver emitted its list launch record");
            assert_eq!(list["params"]["expectedSdkVersion"], pair.package_version());
            assert_eq!(
                list["params"]["expectedNativeVersion"],
                pair.native_version()
            );

            // Open once through the public prepared facade and capture the exact
            // private launch message produced by the real driver.
            let fixture_host = SdkFixtureHost::new(SdkScenario::Complete);
            let services = fixture_host.services(host_id);
            let session = block_on(prepared.open_route_session(services.clone()))
                .expect("prepared facade opens its selected pair");
            let open = fixture_host
                .inputs()
                .into_iter()
                .find(|record| record["command"] == "open")
                .expect("driver emitted its open launch record");
            assert_eq!(open["params"]["expectedSdkVersion"], pair.package_version());
            assert_eq!(
                open["params"]["expectedNativeVersion"],
                pair.native_version()
            );
            let cleanup = block_on(Box::new(session).close(cleanup_request(), services));
            assert!(matches!(
                cleanup,
                swallowtail_runtime::CleanupOutcome::Clean
                    | swallowtail_runtime::CleanupOutcome::Degraded(_)
            ));

            // Feed that same driver-produced launch configuration to the actual
            // shipped sidecar, with matching deterministic package and manifest
            // fixtures. This exercises the baseline and every interior pair.
            let mut sidecar = SidecarProcess::start_package_native_pair(
                pair.package_version(),
                pair.native_version(),
            );
            let sidecar_open = sidecar.command("open-1", "open", open["params"].clone());
            assert_eq!(
                sidecar_open["success"],
                true,
                "the shipped sidecar opens {} / {}: {sidecar_open}",
                pair.package_version(),
                pair.native_version()
            );
            assert_eq!(sidecar_open["data"]["sdkVersion"], pair.package_version());
            assert_eq!(sidecar_open["data"]["nativeVersion"], pair.native_version());
            assert!(sidecar.sdk_was_constructed());
            let listing = sidecar.command(
                "list-sessions-1",
                "list_sessions",
                json!({
                    "cwd": sidecar.cwd(),
                    "limit": 1000,
                    "offset": 0,
                    "expectedSdkVersion": pair.package_version(),
                    "expectedNativeVersion": pair.native_version(),
                }),
            );
            assert_eq!(
                listing["success"], true,
                "list preserves selected pair: {listing}"
            );
            assert_eq!(
                sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}))["success"],
                true
            );
        },
    );
}

#[test]
fn retained_v1_pairs_bind_through_the_prepared_facade_and_sidecar() {
    assert_pair_bindings("0.3.296", "0.3.318");
}

#[test]
fn retained_v2_pairs_bind_through_the_prepared_facade_and_sidecar() {
    assert_pair_bindings("0.3.319", "0.3.322");
}

#[test]
fn new_qualified_pairs_bind_through_the_prepared_facade_and_sidecar() {
    assert_pair_bindings("0.3.323", "0.3.337");
    assert_pair_bindings("0.3.339", "0.3.356");
}

fn assert_pair_bindings(first: &str, last: &str) {
    let pairs = ClaudeAgentSdkPackageNativePair::maintained();
    let first = ClaudeAgentSdkPackageNativePair::from_package_version(first)
        .expect("first retained pair is maintained");
    let last = ClaudeAgentSdkPackageNativePair::from_package_version(last)
        .expect("last retained pair is maintained");
    let selected: Vec<_> = pairs
        .iter()
        .copied()
        .filter(|pair| (first..=last).contains(pair))
        .collect();
    for_each_parallel(&selected, |_, &pair| {
        let host_id = swallowtail_core::ExecutionHostId::new(format!(
            "claude-agent-sdk.fixture.new-pair-{}",
            pair.package_version()
        ))
        .expect("fixture host id is valid");
        let prepared = prepare_claude_agent_sdk_session(
            preparation(host_id.clone()).with_package_native_pair(pair),
            swallowtail_runtime::SessionOptions::default(),
        )
        .expect("new exact pair prepares");
        let versions: Vec<_> = prepared
            .plan()
            .interface_versions()
            .map(|binding| (binding.axis().as_str(), binding.version().as_str()))
            .collect();
        assert!(versions.contains(&(CLAUDE_AGENT_SDK_PACKAGE_AXIS, pair.package_version())));
        assert!(versions.contains(&(CLAUDE_AGENT_SDK_NATIVE_AXIS, pair.native_version())));

        let listing_host = SdkFixtureHost::new(SdkScenario::SessionListing);
        let listing = block_on(prepared.list_sessions(listing_host.services(host_id.clone())))
            .expect("new pair reaches the prepared listing facade");
        assert_eq!(listing.len(), 1);
        let list = listing_host
            .inputs()
            .into_iter()
            .find(|record| record["command"] == "list_sessions")
            .expect("driver emitted its listing launch record");
        assert_eq!(list["params"]["expectedSdkVersion"], pair.package_version());
        assert_eq!(
            list["params"]["expectedNativeVersion"],
            pair.native_version()
        );

        let fixture_host = SdkFixtureHost::new(SdkScenario::Complete);
        let services = fixture_host.services(host_id);
        let session = block_on(prepared.open_route_session(services.clone()))
            .expect("prepared facade opens new exact pair");
        let open = fixture_host
            .inputs()
            .into_iter()
            .find(|record| record["command"] == "open")
            .expect("driver emitted its open launch record");
        assert_eq!(open["params"]["expectedSdkVersion"], pair.package_version());
        assert_eq!(
            open["params"]["expectedNativeVersion"],
            pair.native_version()
        );
        let cleanup = block_on(Box::new(session).close(cleanup_request(), services));
        assert!(matches!(
            cleanup,
            swallowtail_runtime::CleanupOutcome::Clean
                | swallowtail_runtime::CleanupOutcome::Degraded(_)
        ));

        let mut sidecar = SidecarProcess::start_package_native_pair(
            pair.package_version(),
            pair.native_version(),
        );
        let opened = sidecar.command("open-1", "open", open["params"].clone());
        assert_eq!(opened["success"], true, "new pair opens: {opened}");
        assert_eq!(opened["data"]["sdkVersion"], pair.package_version());
        assert_eq!(opened["data"]["nativeVersion"], pair.native_version());
        assert!(sidecar.sdk_was_constructed());
        let listed = sidecar.command(
            "list-sessions-1",
            "list_sessions",
            json!({
                "cwd": sidecar.cwd(),
                "limit": 1000,
                "offset": 0,
                "expectedSdkVersion": pair.package_version(),
                "expectedNativeVersion": pair.native_version(),
            }),
        );
        assert_eq!(
            listed["success"], true,
            "new pair listing succeeds: {listed}"
        );
        assert_eq!(
            sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}))["success"],
            true
        );
    });
}

#[test]
fn wrong_unsupported_and_unreadable_package_native_identities_fail_before_sdk_construction() {
    let cases = [
        (
            "0.3.284",
            "2.1.285",
            "0.3.284",
            "2.1.284",
            "sdk_version_mismatch",
        ),
        (
            "0.3.293",
            "2.1.293",
            "0.3.294",
            "2.1.294",
            "native_version_mismatch",
        ),
        (
            "0.3.338",
            "2.1.338",
            "0.3.338",
            "2.1.338",
            "sdk_version_mismatch",
        ),
        (
            "0.3.297",
            "2.1.297",
            "0.3.297",
            "2.1.297",
            "sdk_version_mismatch",
        ),
        (
            "0.3.313",
            "2.1.313",
            "0.3.313",
            "2.1.313",
            "sdk_version_mismatch",
        ),
        (
            "0.3.294",
            "2.1.294",
            "0.3.295",
            "2.1.294",
            "sdk_version_mismatch",
        ),
        (
            "0.3.295",
            "2.1.295",
            "0.3.295",
            "2.1.294",
            "native_version_mismatch",
        ),
        (
            "0.3.284",
            "2.1.284",
            "0.3.285",
            "2.1.284",
            "sdk_version_mismatch",
        ),
        (
            "0.3.284",
            "2.1.284",
            "0.3.284",
            "2.1.285",
            "native_version_mismatch",
        ),
    ];
    for (expected_sdk, expected_native, actual_sdk, actual_native, failure) in cases {
        let mut sidecar = SidecarProcess::start_package_native_pair(actual_sdk, actual_native);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({
                "cwd": sidecar.cwd(),
                "model": "m-1",
                "expectedSdkVersion": expected_sdk,
                "expectedNativeVersion": expected_native,
            }),
        );
        assert_eq!(open["success"], false, "invalid pair must fail: {open}");
        assert_eq!(open["failure"]["code"], failure, "pair failure: {open}");
        assert!(!sidecar.sdk_was_constructed());
    }

    for mode in ["missing", "malformed", "unreadable"] {
        let mut sidecar = SidecarProcess::start_native_manifest_case(mode);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], false, "{mode} manifest must fail: {open}");
        assert_eq!(open["failure"]["code"], "native_manifest_unavailable");
        assert!(!sidecar.sdk_was_constructed());
    }

    for (sdk_version, native_version) in [(None, Some("2.1.284")), (Some("0.3.284"), None)] {
        let mut missing_expected_pair = SidecarProcess::start();
        let mut params = json!({
            "cwd": missing_expected_pair.cwd(),
            "model": "m-1",
        });
        if let Some(sdk_version) = sdk_version {
            params["expectedSdkVersion"] = json!(sdk_version);
        } else {
            params["expectedSdkVersion"] = Value::Null;
        }
        if let Some(native_version) = native_version {
            params["expectedNativeVersion"] = json!(native_version);
        } else {
            params["expectedNativeVersion"] = Value::Null;
        }
        let open = missing_expected_pair.command("open-1", "open", params);
        assert_eq!(
            open["success"], false,
            "missing selected identity fails: {open}"
        );
        assert_eq!(open["failure"]["code"], "invalid_command");
        assert!(!missing_expected_pair.sdk_was_constructed());
    }
}

#[test]
fn matching_sdk_package_identity_and_executing_node_identity_are_reported_at_open() {
    let mut sidecar = SidecarProcess::start_scenario("sdk-identity-match");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "matching identity opens: {open}");
    assert_eq!(open["data"]["sdkPackage"], "@anthropic-ai/claude-agent-sdk");
    assert_eq!(open["data"]["sdkVersion"], "0.3.293");
    let node_version = open["data"]["nodeVersion"]
        .as_str()
        .expect("the sidecar reports its executing Node version");
    assert_eq!(
        node_version,
        sidecar.node_version(),
        "the sidecar reports the version of its selected executable truthfully"
    );
    swallowtail_core::InterfaceVersion::new(node_version)
        .expect("the sidecar reports a semantic Node version");
    assert!(sidecar.sdk_was_constructed());
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true);
}

#[test]
fn card126_selected_skill_is_labelled_and_presented_through_the_frozen_plain_string_prompt() {
    let selected_skill: Value =
        serde_json::from_str(CARD126_SELECTED_SKILL).expect("Card 126 fixture is valid JSON");
    let mut sidecar = SidecarProcess::start();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({
            "cwd": sidecar.cwd(),
            "model": "m-1",
            "selectedSkillBundle": selected_skill,
        }),
    );
    assert_eq!(open["success"], true, "selected bundle opens: {open}");
    let options = sidecar.observed_options();
    assert_eq!(options["settingSources"], json!([]));
    assert_eq!(options["skills"], json!([]));
    let system_prompt = options["systemPrompt"]
        .as_str()
        .expect("plain-string system prompt");
    let inner = system_prompt
        .strip_prefix("<swallowtail-selected-skill-bundle>\n")
        .and_then(|rest| rest.strip_suffix("\n</swallowtail-selected-skill-bundle>"))
        .expect("selected skill bundle wrapper");
    let presented: Value =
        serde_json::from_str(inner).expect("selected skill bundle payload is valid JSON");
    assert_eq!(presented, selected_skill);
    assert!(!system_prompt.contains("claude_code"));
    assert_eq!(
        open["data"]["selectedSkillBundle"],
        serde_json::from_str::<Value>(CARD126_SELECTED_SKILL).expect("fixture JSON")
    );
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true);
}

#[test]
fn card126_tampered_selected_skill_digest_fails_before_sdk_construction() {
    let mut selected_skill: Value =
        serde_json::from_str(CARD126_SELECTED_SKILL).expect("Card 126 fixture is valid JSON");
    selected_skill["digest"] =
        json!("sha256:0000000000000000000000000000000000000000000000000000000000000000");
    let mut sidecar = SidecarProcess::start();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1", "selectedSkillBundle": selected_skill}),
    );
    assert_eq!(open["success"], false, "tampered bundle must fail: {open}");
    assert_eq!(open["failure"]["code"], "selected_skill_digest_mismatch");
    assert!(!sidecar.sdk_was_constructed());
}

#[test]
fn card126_oversized_selected_skill_body_fails_before_sdk_construction() {
    let mut selected_skill: Value =
        serde_json::from_str(CARD126_SELECTED_SKILL).expect("Card 126 fixture is valid JSON");
    selected_skill["body"]["content"] = json!("x".repeat(64 * 1024 + 1));
    let mut sidecar = SidecarProcess::start();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1", "selectedSkillBundle": selected_skill}),
    );
    assert_eq!(open["success"], false, "oversized bundle must fail: {open}");
    assert_eq!(open["failure"]["code"], "selected_skill_limit_exceeded");
    assert!(!sidecar.sdk_was_constructed());
}

#[test]
fn mismatching_sdk_package_identity_fails_before_sdk_construction_with_bounded_evidence() {
    let mut sidecar = SidecarProcess::start_scenario("sdk-identity-mismatch");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], false, "mismatch must reject: {open}");
    assert_eq!(open["failure"]["code"], "sdk_version_mismatch");
    assert!(!sidecar.sdk_was_constructed());
    assert_eq!(
        sidecar.next_diagnostic()["evidence"],
        json!({
            "declaredSdkPackage": "@anthropic-ai/claude-agent-sdk",
            "declaredSdkVersion": "0.3.293",
            "loadedSdkPackage": "@anthropic-ai/claude-agent-sdk",
            "loadedSdkVersion": "0.3.258"
        })
    );
}

#[test]
fn sdk_identity_fields_match_the_shared_boundary_and_control_table() {
    let cases: Value =
        serde_json::from_str(EVIDENCE_BOUNDS).expect("evidence bounds fixture is valid JSON");
    for case in cases
        .as_array()
        .expect("evidence bounds fixture is an array")
    {
        let name = case["name"].as_str().expect("fixture case name");
        let unit = case["unit"].as_str().expect("fixture unit");
        let repeat = case["repeat"]
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .expect("fixture repeat is a usize");
        let value = unit.repeat(repeat);
        let valid = case["valid"].as_bool().expect("fixture validity");

        for field in ["loadedSdkPackage", "loadedSdkVersion"] {
            let mut sidecar = SidecarProcess::start_sdk_identity_case(field, &value);
            let open = sidecar.command(
                "open-1",
                "open",
                json!({"cwd": sidecar.cwd(), "model": "m-1"}),
            );
            let expected_code = if valid {
                "sdk_version_mismatch"
            } else {
                "sdk_identity_unverifiable"
            };
            assert_eq!(
                open["failure"]["code"], expected_code,
                "sidecar identity classification for {name}/{field}: {open}"
            );
            assert!(
                !sidecar.sdk_was_constructed(),
                "SDK query ran for {name}/{field}"
            );
            if valid {
                assert_eq!(
                    sidecar.next_diagnostic()["evidence"][field],
                    json!(value.clone()),
                    "sidecar identity evidence for {name}/{field}"
                );
            }
        }
    }
}

#[test]
fn missing_sdk_package_identity_is_typed_before_sdk_construction() {
    let mut sidecar = SidecarProcess::start_scenario("sdk-identity-missing");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(
        open["success"], false,
        "missing identity must reject: {open}"
    );
    assert_eq!(open["failure"]["code"], "sdk_identity_unverifiable");
    assert!(!sidecar.sdk_was_constructed());
}

#[test]
fn package_identity_stays_bound_to_the_nested_sdk_package_root() {
    let mut sidecar = SidecarProcess::start_scenario("sdk-identity-nested-match");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(
        open["success"], true,
        "nested package identity opens: {open}"
    );
    assert_eq!(open["data"]["sdkPackage"], "@anthropic-ai/claude-agent-sdk");
    assert_eq!(open["data"]["sdkVersion"], "0.3.293");
    assert!(sidecar.sdk_was_constructed());
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true);
}

#[test]
fn unrelated_ancestor_identity_is_unverifiable_before_sdk_construction() {
    for scenario in [
        "sdk-identity-unrelated-ancestor",
        "sdk-identity-malformed",
        "sdk-identity-unreadable",
        "sdk-identity-ambiguous",
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(
            open["failure"]["code"], "sdk_identity_unverifiable",
            "identity failure classification for {scenario}: {open}"
        );
        assert!(
            !sidecar.sdk_was_constructed(),
            "SDK query ran for {scenario}"
        );
    }
}

#[test]
fn model_evidence_bounds_and_controls_match_the_shared_fixture_table() {
    let cases: Value =
        serde_json::from_str(EVIDENCE_BOUNDS).expect("model evidence bounds fixture is valid JSON");
    let mut work = Vec::new();
    for case in cases
        .as_array()
        .expect("model evidence fixture is an array")
    {
        let name = case["name"].as_str().expect("fixture case name");
        let unit = case["unit"].as_str().expect("fixture unit");
        let repeat = case["repeat"]
            .as_u64()
            .and_then(|value| usize::try_from(value).ok())
            .expect("fixture repeat is a usize");
        let value = unit.repeat(repeat);
        let valid = case["valid"].as_bool().expect("fixture validity");
        for scenario in ["model-evidence-requested", "model-evidence-effective"] {
            work.push((name, value.clone(), valid, scenario));
        }
    }
    for_each_parallel(&work, |_, (name, value, valid, scenario)| {
        let mut sidecar = SidecarProcess::start_model_evidence_case(scenario, value);
        let requested_model = if *scenario == "model-evidence-requested" {
            value.clone()
        } else {
            "fixture-requested".to_owned()
        };
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": requested_model}),
        );
        assert_eq!(open["success"], true, "fixture open for {name}/{scenario}");
        let response = sidecar.command("query-1", "query", json!({"text": "first turn"}));
        assert_eq!(response["failure"]["code"], "supported_model_rejected");
        let diagnostic = sidecar.next_diagnostic();
        assert_eq!(
            diagnostic.get("evidence").is_some(),
            *valid,
            "sidecar predicate for {name}/{scenario}"
        );
        let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
        assert_eq!(close["success"], true);
    });
}

#[test]
fn the_fake_sdk_calls_spawn_with_one_spawn_options_object() {
    let mut sidecar = SidecarProcess::start();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(
        open["success"], true,
        "object-form spawn hook must construct: {open}"
    );
    assert_eq!(open["data"]["readiness"], "requested-with-supported-list");
    assert_eq!(open["data"]["requestedModel"], "m-1");
    assert!(open["data"].get("model").is_none());
    assert_eq!(
        sidecar.observed_control_calls(),
        vec![
            "initializationResult".to_owned(),
            "supportedModels".to_owned(),
            "accountInfo".to_owned(),
        ]
    );
    assert!(!sidecar.first_input_consumed());
    // This is the argument the fake SDK actually received, not the query
    // options passed into `query()`. A positional callback receives the
    // object in the wrong slot and fails before this response is produced.
    let spawn = sidecar.observed_spawn_hook_argument();
    assert_eq!(
        sidecar.observed_spawn_hook_argument_count(),
        1_usize,
        "the SDK invokes spawnClaudeCodeProcess with one object argument"
    );
    let mut keys = spawn
        .as_object()
        .expect("spawn hook shape is an object")
        .keys()
        .collect::<Vec<_>>();
    keys.sort();
    assert_eq!(keys, vec!["args", "command", "cwd", "env", "signal"]);
    assert!(spawn["command"].is_string());
    assert_eq!(spawn["args"][0], "-e");
    assert_eq!(spawn["cwd"], sidecar.cwd());
    assert_eq!(
        spawn["env"]["keys"],
        json!([
            "COLORTERM",
            "COMMAND_MODE",
            "HOME",
            "LANG",
            "LC_ALL",
            "LC_CTYPE",
            "MallocNanoZone",
            "PATH",
            "SHELL",
            "TERM",
            "TMPDIR",
            "USER",
            "XPC_FLAGS",
            "XPC_SERVICE_NAME",
            "__CF_USER_TEXT_ENCODING"
        ])
    );
    assert_eq!(
        spawn["signal"], true,
        "SpawnOptions.signal must be preserved"
    );
}

#[test]
fn session_input_stays_open_until_close_and_early_eof_is_an_error_result() {
    let mut open_input = SidecarProcess::start_scenario("input-stream-lifetime");
    let open = open_input.command(
        "open-1",
        "open",
        json!({"cwd": open_input.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "open response: {open}");
    open_input.command("query-1", "query", json!({"text": "first turn"}));
    let terminal = open_input.wait_for_turn_end_record();
    assert_eq!(
        open_input.observed_prompt_stream_state().as_deref(),
        Some("open")
    );
    assert_eq!(terminal["subtype"], "success");
    assert_eq!(terminal["isError"], false);
    assert_eq!(terminal["numTurns"], 1);
    assert_eq!(terminal["durationMs"], 7);
    assert_eq!(terminal["errorTextPresent"], false);
    assert_eq!(terminal["errorTextType"], "absent");
    for field in ["duration_ms", "is_error", "num_turns", "subtype", "type"] {
        assert_eq!(
            terminal["resultFieldPresence"][field], true,
            "{field} present"
        );
    }
    for field in ["duration_api_ms", "result", "errors", "uuid", "session_id"] {
        assert_eq!(
            terminal["resultFieldPresence"][field], false,
            "{field} absent"
        );
    }

    let close = open_input.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true, "close response: {close}");
    assert_eq!(
        close["data"]["closeTimeline"],
        json!([
            "close_requested",
            "session_input_closed",
            "sdk_transport_close_ran",
            "native_join_exited"
        ])
    );

    let mut early_eof = SidecarProcess::start_scenario("early-input-eof");
    let open = early_eof.command(
        "open-1",
        "open",
        json!({"cwd": early_eof.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "open response: {open}");
    early_eof.command("query-1", "query", json!({"text": "first turn"}));
    let terminal = early_eof.wait_for_turn_end_record();
    assert_eq!(
        early_eof.observed_prompt_stream_state().as_deref(),
        Some("early-eof")
    );
    assert_eq!(terminal["subtype"], "error_during_execution");
    assert_eq!(terminal["isError"], true);
    assert_eq!(terminal["numTurns"], 1);
    assert_eq!(terminal["durationMs"], 7);
    assert_eq!(terminal["errorTextPresent"], true);
    assert_eq!(terminal["errorTextType"], "string");
    for field in [
        "duration_ms",
        "error",
        "is_error",
        "num_turns",
        "subtype",
        "type",
    ] {
        assert_eq!(
            terminal["resultFieldPresence"][field], true,
            "{field} present"
        );
    }
    for field in ["duration_api_ms", "result", "errors", "uuid", "session_id"] {
        assert_eq!(
            terminal["resultFieldPresence"][field], false,
            "{field} absent"
        );
    }
    assert!(
        !terminal.to_string().contains("fixture early input EOF"),
        "SDK error text must never cross the sidecar wire: {terminal}"
    );
    let close = early_eof.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true, "close response: {close}");
}

#[test]
fn post_init_oversized_prompt_rejection_keeps_sidecar_usable_without_replay() {
    let mut sidecar = SidecarProcess::start_scenario("between-turns");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "open response: {open}");

    let first = sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(first["success"], true, "first query response: {first}");
    sidecar.wait_for_turn_end();
    let barrier = sidecar.command(
        "barrier-1",
        "set_permission_mode",
        json!({"mode": "default"}),
    );
    assert_eq!(
        barrier["success"], true,
        "first-turn drain barrier: {barrier}"
    );
    let input_calls_before_rejection = sidecar.observed_query_input_calls();

    let rejection = sidecar.command(
        "query-2",
        "query",
        json!({"text": "x".repeat(256 * 1024 + 1)}),
    );
    assert_eq!(
        rejection["success"], false,
        "oversized prompt response: {rejection}"
    );
    assert_eq!(rejection["failure"]["code"], "prompt_too_large");
    assert_eq!(
        sidecar.observed_query_input_calls(),
        input_calls_before_rejection,
        "sidecar rejected the oversized prompt before SDK input consumption"
    );

    let next = sidecar.command("query-3", "query", json!({"text": "next turn"}));
    assert_eq!(next["success"], true, "next query response: {next}");
    sidecar.wait_for_turn_end();
    assert!(
        sidecar.observed_query_input_calls() > input_calls_before_rejection,
        "the valid next turn reached the SDK exactly after the local rejection"
    );

    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true, "close response: {close}");
}

#[test]
fn an_unmapped_message_stays_terminal_without_crossing_its_type_or_error_text() {
    let mut sidecar = SidecarProcess::start_scenario("unknown-message");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(
        open["success"], true,
        "unknown-message fixture opens: {open}"
    );
    let terminal = sidecar.terminal_after_query("query-1", json!({"text": "first turn"}));
    assert_eq!(terminal["failure"]["code"], "unknown_message");
    assert_eq!(
        terminal["failure"]["message"],
        "sidecar terminated: unknown_message"
    );
    assert!(!terminal.to_string().contains("fixture_unknown_message"));
}

#[test]
fn usage_projection_keeps_only_bounded_per_turn_counters_and_rejects_invalid_snapshots() {
    for (scenario, expected) in [
        (
            "usage-valid",
            json!({
                "inputTokens": 21,
                "outputTokens": 5,
                "cacheReadInputTokens": 8,
                "cacheWriteInputTokens": 9
            }),
        ),
        (
            "usage-cache-omitted",
            json!({
                "inputTokens": 21,
                "outputTokens": 5,
                "cacheReadInputTokens": null,
                "cacheWriteInputTokens": null
            }),
        ),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true, "{scenario} opens: {open}");
        sidecar.command("query-1", "query", json!({"text": "usage"}));
        let ended = sidecar.wait_for_turn_end_record();
        assert_eq!(ended["usage"], expected, "usage projection: {ended}");
        assert_eq!(ended["resultFieldPresence"]["modelUsage"], true);
        assert!(ended.get("modelUsage").is_none());
        assert!(!ended.to_string().contains("777"));
        assert!(!ended.to_string().contains("4.25"));
        assert!(!ended.to_string().contains("contextWindow"));
        let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
        assert_eq!(close["success"], true);
    }

    for scenario in [
        "usage-negative",
        "usage-overflow",
        "usage-fraction",
        "usage-missing-output",
        "usage-wrong-type",
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true, "{scenario} opens: {open}");
        let terminal = sidecar.terminal_after_query("query-1", json!({"text": "usage"}));
        assert_eq!(
            terminal["failure"]["code"], "unknown_message",
            "invalid usage fails closed: {terminal}"
        );
    }
}

#[test]
fn pinned_advisory_rate_limits_allow_reply_and_successful_result() {
    for scenario in ["rate-allowed", "rate-allowed_warning"] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true);
        sidecar.command("query-1", "query", json!({"text": "first turn"}));
        assert_eq!(sidecar.next_event()["event"], "turn_started");
        assert_eq!(
            sidecar.next_event(),
            json!({"type": "event", "event": "progress"})
        );
        let reply = sidecar.next_event();
        assert_eq!(reply["event"], "output_delta");
        assert_eq!(reply["delta"], "fixture reply");
        let ended = sidecar.next_event();
        assert_eq!(ended["event"], "turn_ended");
        assert_eq!(ended["isError"], false);
        assert_eq!(ended["stopReason"], "success");
        let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
        assert_eq!(close["success"], true);
        assert_eq!(close["data"]["sdkTransportCloseRan"], true);
        assert_eq!(close["data"]["nativeExitObserved"], true);
    }
}

#[test]
fn idle_rate_limit_notifications_do_not_emit_turn_events_and_next_turn_succeeds() {
    let mut sidecar = SidecarProcess::start_scenario("between-turns");
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(sidecar.next_event()["event"], "turn_started");
    assert_eq!(sidecar.next_event()["event"], "output_delta");
    assert_eq!(sidecar.next_event()["event"], "turn_ended");

    // Same-mode control is a fixture barrier: its SDK method waits until the
    // session iterator has projected all three notices while no turn is active.
    let barrier = sidecar.command(
        "idle-barrier",
        "set_permission_mode",
        json!({"mode": "default"}),
    );
    assert_eq!(barrier["success"], true);
    sidecar.command("query-2", "query", json!({"text": "second turn"}));
    // Any idle progress record would be held ahead of this turn_started.
    assert_eq!(sidecar.next_event()["event"], "turn_started");
    let reply = sidecar.next_event();
    assert_eq!(reply["event"], "output_delta");
    assert_eq!(reply["delta"], "fixture reply");
    let ended = sidecar.next_event();
    assert_eq!(ended["event"], "turn_ended");
    assert_eq!(ended["isError"], false);
    assert_eq!(ended["stopReason"], "success");
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true);
    assert_eq!(close["data"]["nativeExitObserved"], true);
}

#[test]
fn idle_malformed_and_unknown_notifications_still_terminate() {
    for scenario in ["between-malformed", "between-unknown"] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        let terminal = sidecar.terminal_after_query("query-1", json!({"text": "first turn"}));
        assert_eq!(terminal["failure"]["code"], "unknown_message");
    }
}

#[test]
fn rejected_rate_limit_preserves_the_provider_error_result() {
    let mut sidecar = SidecarProcess::start_scenario("rate-rejected");
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(sidecar.next_event()["event"], "turn_started");
    assert_eq!(
        sidecar.next_event(),
        json!({"type": "event", "event": "progress"})
    );
    let ended = sidecar.next_event();
    assert_eq!(ended["event"], "turn_ended");
    assert_eq!(ended["isError"], true);
    assert_eq!(ended["errorTextPresent"], true);
    assert!(!ended.to_string().contains("private rejection detail"));
    assert_eq!(
        sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}))["success"],
        true
    );
}

#[test]
fn mid_turn_allowance_exhaustion_preserves_provider_continuation_or_stop() {
    for (scenario, stopped, status) in [
        ("rate-plan-credits", false, "allowed_warning"),
        ("rate-plan-stopped", true, "rejected"),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true);
        sidecar.command("query-1", "query", json!({"text": "first turn"}));
        assert_eq!(sidecar.next_event()["event"], "turn_started");
        assert_eq!(sidecar.next_event()["delta"], "before allowance exhaustion");
        assert_eq!(
            sidecar.next_event(),
            json!({"type": "event", "event": "progress"})
        );
        if !stopped {
            assert_eq!(sidecar.next_event()["delta"], "fixture reply");
        }
        let ended = sidecar.next_event();
        assert_eq!(ended["event"], "turn_ended");
        assert_eq!(ended["isError"], stopped);
        assert_eq!(ended["rateLimitStatus"], status);
        assert_eq!(
            sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}))["success"],
            true
        );
    }
}

#[test]
fn malformed_rate_limits_remain_terminal() {
    for scenario in [
        "rate-missing-info",
        "rate-null-info",
        "rate-array-info",
        "rate-missing-status",
        "rate-numeric-status",
        "rate-future-status",
        "rate-missing-session",
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        let terminal = sidecar.terminal_after_query("query-1", json!({"text": "first turn"}));
        assert_eq!(terminal["failure"]["code"], "unknown_message");
        assert!(!terminal.to_string().contains("private-session"));
    }
}

#[test]
fn rate_limit_progress_preserves_interrupt_and_close() {
    let mut sidecar = SidecarProcess::start_scenario("rate-cancel");
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(sidecar.next_event()["event"], "turn_started");
    assert_eq!(sidecar.next_event()["event"], "progress");
    let interrupt = sidecar.command("interrupt-1", "interrupt", json!({"turnId": "query-1"}));
    assert_eq!(interrupt["success"], true);
    assert_eq!(sidecar.wait_for_turn_end_record()["event"], "turn_ended");
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true);
    assert_eq!(close["data"]["sdkTransportCloseRan"], true);
    assert_eq!(close["data"]["nativeExitObserved"], true);
}

#[test]
fn sidecar_checks_the_turn_id_and_holds_admission_until_interrupt_finishes() {
    let mut sidecar = SidecarProcess::start_scenario("turn-control");
    assert_eq!(
        sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"})
        )["success"],
        true
    );
    sidecar.command("query-1", "query", json!({"text": "hold-interrupt"}));
    sidecar.send_without_reply(json!({
        "type": "command",
        "id": "interrupt-1",
        "command": "interrupt",
        "params": {"turnId": "query-1"}
    }));
    assert_eq!(sidecar.wait_for_turn_end_record()["event"], "turn_ended");
    let early = sidecar.command("too-early", "query", json!({"text": "complete"}));
    assert_eq!(early["failure"]["code"], "turn_active");
    std::fs::write(sidecar.fixture_directory().join("release-interrupt"), "").unwrap();
    let receipt = sidecar
        .next_record_within(std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(receipt["id"], "interrupt-1");
    assert_eq!(receipt["success"], true);
    assert_eq!(
        sidecar.command("query-2", "query", json!({"text": "hold-successor"}))["success"],
        true
    );
    let reply = sidecar.command("interrupt-2", "interrupt", json!({"turnId": "query-1"}));
    assert_eq!(reply["failure"]["code"], "turn_released");
    assert_eq!(
        std::fs::read_to_string(sidecar.fixture_directory().join("interrupts")).unwrap(),
        "interrupt\n"
    );
    std::fs::write(sidecar.fixture_directory().join("finish-successor"), "").unwrap();
    assert_eq!(sidecar.wait_for_turn_end_record()["event"], "turn_ended");
    assert_eq!(
        sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}))["success"],
        true
    );
}

#[test]
fn pinned_result_error_fields_report_presence_without_provider_text() {
    for (scenario, field, kind) in [
        ("pinned-error-result", "errors", "array"),
        ("pinned-success-error", "result", "string"),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true);
        sidecar.command("query-1", "query", json!({"text": "first turn"}));
        let ended = sidecar.wait_for_turn_end_record();
        assert_eq!(ended["isError"], true);
        assert_eq!(ended["errorTextPresent"], true);
        assert_eq!(ended["errorTextType"], kind);
        assert_eq!(ended["resultFieldPresence"][field], true);
        assert!(!ended.to_string().contains("private provider detail"));
        sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    }
}

#[test]
fn structured_provider_failure_facts_cross_the_wire_without_prose() {
    for (scenario, status) in [
        ("structured-402", 402),
        ("structured-400", 400),
        ("structured-429", 429),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true);
        sidecar.command("query-1", "query", json!({"text": "first turn"}));
        let ended = sidecar.wait_for_turn_end_record();
        assert_eq!(ended["isError"], true);
        assert_eq!(ended["apiErrorStatus"], status);
        assert_eq!(ended["terminalReason"], "api_error");
        assert_eq!(ended["resultFieldPresence"]["api_error_status"], true);
        assert_eq!(ended["resultFieldPresence"]["terminal_reason"], true);
        assert!(!ended.to_string().contains("private provider detail"));
        sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    }
}

#[test]
fn malformed_structured_provider_facts_stay_terminal() {
    for scenario in ["structured-malformed-status", "structured-malformed-reason"] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true);
        let terminal = sidecar.terminal_after_query("query-1", json!({"text": "first turn"}));
        assert_eq!(terminal["failure"]["code"], "unknown_message");
        assert!(!terminal.to_string().contains("private provider detail"));
        assert!(!terminal.to_string().contains("API Error"));
    }
}

#[test]
fn active_turn_rate_state_attaches_to_its_result_only() {
    // A turn that observes a rate notice carries its latest status.
    let mut sidecar = SidecarProcess::start_scenario("rate-allowed");
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(sidecar.next_event()["event"], "turn_started");
    assert_eq!(sidecar.next_event()["event"], "progress");
    assert_eq!(sidecar.next_event()["event"], "output_delta");
    let ended = sidecar.next_event();
    assert_eq!(ended["event"], "turn_ended");
    assert_eq!(ended["rateLimitStatus"], "allowed");
    sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));

    // Idle notices never attach: the turn after idle traffic carries null.
    let mut sidecar = SidecarProcess::start_scenario("between-turns");
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(sidecar.next_event()["event"], "turn_started");
    assert_eq!(sidecar.next_event()["event"], "output_delta");
    let first = sidecar.next_event();
    assert_eq!(first["event"], "turn_ended");
    assert_eq!(first["rateLimitStatus"], Value::Null);
    let barrier = sidecar.command(
        "idle-barrier",
        "set_permission_mode",
        json!({"mode": "default"}),
    );
    assert_eq!(barrier["success"], true);
    sidecar.command("query-2", "query", json!({"text": "second turn"}));
    assert_eq!(sidecar.next_event()["event"], "turn_started");
    assert_eq!(sidecar.next_event()["event"], "output_delta");
    let second = sidecar.next_event();
    assert_eq!(second["event"], "turn_ended");
    assert_eq!(second["rateLimitStatus"], Value::Null);
    sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
}

#[test]
fn open_rejections_expose_only_the_fixed_sidecar_code() {
    for (scenario, expected) in [("account-not-first-party", "account_not_first_party")] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let response = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(
            response["success"], false,
            "{scenario} must reject: {response}"
        );
        assert_eq!(response["failure"]["code"], expected);
        let failure = response["failure"].to_string();
        for forbidden in ["/fixture/", "@example", "token", "organization"] {
            assert!(
                !failure.contains(forbidden),
                "{scenario} leaked {forbidden}: {failure}"
            );
        }
    }
}

#[test]
fn first_party_account_fields_are_labelled_observations_not_gates() {
    for (scenario, subscription, token, api_key) in [
        ("read-only", true, false, false),
        ("account-not-subscription", false, false, false),
        ("account-token-source", true, true, false),
        ("account-api-key-source", true, false, true),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(open["success"], true, "{scenario} must open: {open}");
        assert_eq!(open["data"]["account"]["apiProvider"], "firstParty");
        assert_eq!(
            open["data"]["account"]["subscriptionTypePresent"],
            subscription
        );
        assert_eq!(open["data"]["account"]["tokenSourcePresent"], token);
        assert_eq!(open["data"]["account"]["apiKeySourcePresent"], api_key);
    }
}

#[test]
fn an_empty_supported_model_list_is_unavailable() {
    let mut sidecar = SidecarProcess::start_scenario("empty-supported-models");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "empty list is unavailable: {open}");
    assert_eq!(open["data"]["supportedModels"], json!([]));
    let first_turn = sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(
        first_turn["success"], true,
        "empty list must not reject the effective model: {first_turn}"
    );
    assert_eq!(first_turn["data"]["model"], "m-1");
}

#[test]
fn first_turn_init_rejections_expose_their_fixed_sidecar_code() {
    for (scenario, expected) in [
        ("init-missing", "init_missing"),
        ("init-not-first", "init_missing"),
        ("init-throws", "initialization_failed"),
        ("cwd-mismatch", "cwd_mismatch"),
        ("missing-model", "model_missing"),
        ("unsupported-model", "supported_model_rejected"),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        assert_eq!(
            open["success"], true,
            "{scenario} must pass initialize: {open}"
        );
        let response = sidecar.command("query-1", "query", json!({"text": "first turn"}));
        assert_eq!(
            response["success"], false,
            "{scenario} must reject: {response}"
        );
        assert_eq!(response["failure"]["code"], expected);
    }
}

#[test]
fn first_turn_rejection_makes_retry_terminal_without_replaying_sdk_input() {
    let mut sidecar = SidecarProcess::start_scenario("unsupported-model");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true);

    let first_turn = sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(first_turn["success"], false);
    assert_eq!(first_turn["failure"]["code"], "supported_model_rejected");
    assert_eq!(
        sidecar.next_diagnostic()["code"],
        "supported_model_rejected"
    );
    assert_eq!(sidecar.observed_query_input_calls(), 1);

    let retry = sidecar.command("query-2", "query", json!({"text": "retry"}));
    assert_eq!(retry["success"], false);
    assert_eq!(retry["failure"]["code"], "session_rejected_terminal");
    assert_eq!(retry["failure"]["originalCode"], "supported_model_rejected");
    assert_eq!(
        retry["failure"]["message"],
        "sidecar command failed: session_rejected_terminal"
    );
    assert_eq!(sidecar.observed_query_input_calls(), 1);

    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(
        close["success"], true,
        "terminal rejection remains closable"
    );
    assert_eq!(close["data"]["nativeExitObserved"], true);
    assert_eq!(close["data"]["sdkTransportCloseRan"], true);
    assert_eq!(sidecar.observed_close_calls(), 1);
}

#[test]
fn first_turn_rejection_can_close_without_retry_or_replay() {
    let mut sidecar = SidecarProcess::start_scenario("init-missing");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true);

    let first_turn = sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(first_turn["success"], false);
    assert_eq!(first_turn["failure"]["code"], "init_missing");
    assert_eq!(sidecar.observed_query_input_calls(), 1);

    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(
        close["success"], true,
        "init shape rejection remains closable"
    );
    assert_eq!(close["data"]["nativeExitObserved"], true);
    assert_eq!(close["data"]["sdkTransportCloseRan"], true);
    assert_eq!(sidecar.observed_query_input_calls(), 1);
    assert_eq!(sidecar.observed_close_calls(), 1);
}

#[test]
fn model_rejection_evidence_is_bounded_and_does_not_change_the_failure_response() {
    for (scenario, digest, requested_membership, effective_membership) in [
        (
            "alias-only",
            "sha256:a461b472cb41a9ec3dee5c90cf8e4a78",
            true,
            false,
        ),
        (
            "neither-ids",
            "sha256:f9ef6eedd766691f041bc3387784d8dd",
            false,
            false,
        ),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        sidecar.command(
            "open-1",
            "open",
            json!({"cwd": sidecar.cwd(), "model": "m-1"}),
        );
        let response = sidecar.command("query-1", "query", json!({"text": "first turn"}));
        assert_eq!(
            response,
            json!({
                "type": "response",
                "id": "query-1",
                "command": "query",
                "success": false,
                "failure": {
                    "code": "supported_model_rejected",
                    "message": "sidecar command failed: supported_model_rejected"
                }
            }),
            "the rejection response remains byte-identical for {scenario}"
        );
        let diagnostic = sidecar.next_diagnostic();
        assert_eq!(
            diagnostic["code"], "supported_model_rejected",
            "diagnostic code for {scenario}"
        );
        assert_eq!(
            diagnostic["message"],
            "sidecar diagnostic: supported_model_rejected"
        );
        assert_eq!(
            diagnostic["evidence"],
            json!({
                "requestedModel": "m-1",
                "effectiveModel": "claude-sonnet-5-20250929",
                "catalogueSize": 1,
                "catalogueDigest": digest,
                "requestedMembership": requested_membership,
                "effectiveMembership": effective_membership,
                "querySource": "sdk.query",
                "phase": "first-turn-model-qualification",
                "declaredSdkVersion": "0.3.293",
                "loadedSdkVersion": "0.3.293",
                "nativeVersion": "2.1.293"
            })
        );
        let wire = diagnostic.to_string();
        assert!(!wire.contains("first turn"));
        assert!(!wire.contains("fixture-secret"));
        assert!(!wire.contains(&sidecar.cwd()));
        assert!(!wire.contains("Error("));
        let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
        assert_eq!(close["success"], true);
    }
}

#[test]
fn diagnostic_write_failure_keeps_the_supported_model_rejection() {
    let mut sidecar = SidecarProcess::start_scenario("diagnostic-write-failure");
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    let response = sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(
        response,
        json!({
            "type": "response",
            "id": "query-1",
            "command": "query",
            "success": false,
            "failure": {
                "code": "supported_model_rejected",
                "message": "sidecar command failed: supported_model_rejected"
            }
        })
    );
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(close["success"], true);
}

#[test]
fn canonicalized_first_turn_cwd_is_accepted_but_a_different_path_is_rejected() {
    let mut sidecar = SidecarProcess::start_scenario("canonical-cwd");
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "canonical cwd open: {open}");
    let first_turn = sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(
        first_turn["success"], true,
        "canonical cwd init: {first_turn}"
    );
    assert_eq!(first_turn["data"]["cwd"], sidecar.cwd());

    let mut different = SidecarProcess::start_scenario("cwd-mismatch");
    let open = different.command(
        "open-1",
        "open",
        json!({"cwd": different.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "different cwd open: {open}");
    let first_turn = different.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(
        first_turn["success"], false,
        "different cwd must reject: {first_turn}"
    );
    assert_eq!(first_turn["failure"]["code"], "cwd_mismatch");
}

#[test]
fn canonical_effective_model_is_accepted_and_published() {
    let mut sidecar = SidecarProcess::start_scenario("canonical-model");
    let response = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "claude-sonnet-5"}),
    );
    assert_eq!(
        response["success"], true,
        "canonical model must open: {response}"
    );
    assert_eq!(
        response["data"]["readiness"],
        "requested-with-supported-list"
    );
    assert_eq!(response["data"]["requestedModel"], "claude-sonnet-5");
    assert!(response["data"].get("model").is_none());
    let first_turn = sidecar.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(first_turn["success"], true, "first-turn init: {first_turn}");
    assert_eq!(first_turn["data"]["readiness"], "confirmed");
    assert_eq!(first_turn["data"]["model"], "claude-sonnet-5-20250929");
}

#[test]
fn supported_models_drive_confirmed_and_unconfirmed_model_changes() {
    let mut confirmed = SidecarProcess::start_scenario("model-change-confirmed");
    confirmed.command(
        "open-1",
        "open",
        json!({"cwd": confirmed.cwd(), "model": "m-1"}),
    );
    confirmed.command("query-1", "query", json!({"text": "first turn"}));
    let changed = confirmed.command("model-1", "set_model", json!({"model": "claude-opus-5"}));
    assert_eq!(
        changed["success"], true,
        "confirmed model response: {changed}"
    );
    assert_eq!(changed["data"]["model"], "claude-opus-5");
    assert_eq!(confirmed.observed_model_set_calls(), vec!["claude-opus-5"]);

    let mut unconfirmed = SidecarProcess::start_scenario("model-change-unconfirmed");
    unconfirmed.command(
        "open-1",
        "open",
        json!({"cwd": unconfirmed.cwd(), "model": "m-1"}),
    );
    unconfirmed.command("query-1", "query", json!({"text": "first turn"}));
    let response = unconfirmed.command("model-1", "set_model", json!({"model": "claude-opus-5"}));
    assert_eq!(
        response["success"], false,
        "unconfirmed model response: {response}"
    );
    assert_eq!(response["failure"]["code"], "model_change_unconfirmed");
    assert_eq!(
        unconfirmed.observed_model_set_calls(),
        vec!["claude-opus-5"]
    );
}

#[test]
fn a_fake_sdk_rejection_is_typed_unconfirmed_after_query_set_model() {
    let mut rejected = SidecarProcess::start_scenario("model-change-rejected");
    rejected.command(
        "open-1",
        "open",
        json!({"cwd": rejected.cwd(), "model": "m-1"}),
    );
    rejected.command("query-1", "query", json!({"text": "first turn"}));
    let response = rejected.command("model-1", "set_model", json!({"model": "claude-opus-5"}));
    assert_eq!(
        response["success"], false,
        "provider rejection is not confirmation: {response}"
    );
    assert_eq!(response["failure"]["code"], "model_change_unconfirmed");
    assert_eq!(rejected.observed_model_set_calls(), vec!["claude-opus-5"]);
}

#[test]
fn the_sidecar_rejects_a_model_before_query_set_model() {
    let mut sidecar = SidecarProcess::start();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    sidecar.command("query-1", "query", json!({"text": "first turn"}));
    let response = sidecar.command("model-1", "set_model", json!({"model": "claude-opus-5"}));
    assert_eq!(response["success"], false);
    assert_eq!(response["failure"]["code"], "supported_model_rejected");
    assert!(sidecar.observed_model_set_calls().is_empty());
}

#[test]
fn effort_is_optional_at_open_and_init_confirmation_is_preserved() {
    let mut confirmed = SidecarProcess::start_scenario("effort-confirmed");
    let open = confirmed.command(
        "open-1",
        "open",
        json!({"cwd": confirmed.cwd(), "model": "m-1", "effort": "xhigh"}),
    );
    assert_eq!(open["data"]["requestedEffort"], "xhigh");
    assert_eq!(confirmed.observed_options()["effort"], "xhigh");
    let query = confirmed.command("query-1", "query", json!({"text": "first turn"}));
    assert_eq!(query["data"]["effort"], "xhigh");

    let mut requested_only = SidecarProcess::start();
    let open = requested_only.command(
        "open-1",
        "open",
        json!({"cwd": requested_only.cwd(), "model": "m-1", "effort": "max"}),
    );
    assert_eq!(open["data"]["requestedEffort"], "max");
    let query = requested_only.command("query-1", "query", json!({"text": "first turn"}));
    assert!(query["data"].get("effort").is_none());
}

#[test]
fn every_allowed_invocation_crosses_the_callback_with_its_input_intact() {
    let mut sidecar = SidecarProcess::start();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    assert_eq!(open["success"], true, "open response: {open}");
    assert_eq!(open["data"]["readiness"], "requested-with-supported-list");

    let query = sidecar.command("query-1", "query", json!({"text": "read it"}));
    assert_eq!(query["success"], true, "query response: {query}");
    assert_eq!(query["data"]["readiness"], "confirmed");

    // The allowed tool reaches the host as a bounded callback carrying the
    // tool name and nothing else: no input, no path, no provider payload.
    let request = sidecar.next_callback();
    assert_eq!(request["callback"], "can_use_tool");
    assert_eq!(request["toolName"], "Read");
    assert_eq!(
        request.as_object().expect("callback is an object").len(),
        4,
        "callback carries only type, id, callback, and toolName: {request}"
    );
    assert!(request.get("input").is_none());

    sidecar.respond_callback(request["id"].as_str().expect("callback id"), "allow");
    let observations = sidecar.admissions(&["Read"]);

    // An allowed decision returns the provider's own input unchanged. An empty
    // `updatedInput` would silently destroy the path the tool needs.
    let allowed = &observations["Read"];
    assert_eq!(allowed["behavior"], "allow");
    assert_eq!(
        allowed["updatedInput"],
        json!({"file_path": "/fixture/read-me.txt"}),
        "allowed input must survive the round trip"
    );
}

#[test]
fn a_tool_outside_the_read_only_set_is_denied_without_asking_the_host() {
    let mut sidecar = SidecarProcess::start();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    sidecar.command("query-1", "query", json!({"text": "run it"}));

    let request = sidecar.next_callback();
    assert_eq!(
        request["toolName"], "Read",
        "only allowed tools are offered"
    );
    sidecar.respond_callback(request["id"].as_str().expect("callback id"), "allow");

    let observations = sidecar.admissions(&["Read", "Bash"]);
    let denied = &observations["Bash"];
    assert_eq!(denied["behavior"], "deny");
    assert!(
        denied.get("updatedInput").is_none(),
        "a denial never returns tool input"
    );
    // The unadmitted tool produced no consumer round trip at all.
    assert_eq!(
        sidecar.callback_tool_names(),
        vec!["Read".to_owned()],
        "an unadmitted tool must never reach the host"
    );
}

#[test]
fn the_asset_restricts_availability_without_auto_allowing_anything() {
    let mut sidecar = SidecarProcess::start();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );
    let options = sidecar.observed_options();

    // `tools` restricts what exists; `allowedTools` would auto-allow without
    // prompting and must never be set by this route.
    assert_eq!(options["tools"], json!(["Read", "Glob", "Grep"]));
    assert!(
        options.get("allowedTools").is_none(),
        "allowedTools bypasses per-use admission: {options}"
    );
    assert_eq!(options["model"], "m-1");
    assert!(
        options.get("effort").is_none(),
        "the default profile must omit Options.effort: {options}"
    );
    assert_eq!(options["settingSources"], json!([]));
    assert_eq!(options["skills"], json!([]));
    assert!(
        options.get("systemPrompt").is_none(),
        "the absent bundle keeps the ambient system-prompt input absent"
    );
    assert_eq!(options["persistSession"], json!(false));
    assert_eq!(options["mcpServers"], json!({}));
    assert_eq!(
        options["strictMcpConfig"], true,
        "strict MCP config stays on even when no servers are declared"
    );
    assert_eq!(
        options["env"]["keys"],
        json!([
            "COLORTERM",
            "COMMAND_MODE",
            "HOME",
            "LANG",
            "LC_ALL",
            "LC_CTYPE",
            "MallocNanoZone",
            "PATH",
            "SHELL",
            "TERM",
            "TMPDIR",
            "USER",
            "XPC_FLAGS",
            "XPC_SERVICE_NAME",
            "__CF_USER_TEXT_ENCODING"
        ])
    );
    for forbidden in [
        "ANTHROPIC_API_KEY",
        "CLAUDE_CONFIG_DIR",
        "CLAUDE_CODE_USE_BEDROCK",
        "OPENAI_API_KEY",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "GOOGLE_API_KEY",
        "RANDOM_UNRELATED",
    ] {
        assert!(
            !options["env"]["keys"]
                .as_array()
                .unwrap()
                .iter()
                .any(|key| key == forbidden),
            "forbidden environment key was forwarded: {forbidden}"
        );
    }
    for forbidden in ["apiKeyHelper", "awsAuthRefresh", "gcpAuthRefresh"] {
        assert!(
            options.get(forbidden).is_none(),
            "{forbidden} must be unset"
        );
    }
    assert_eq!(options["executable"], "node");
}

#[test]
fn resume_options_are_forwarded_without_replaying_a_transcript() {
    let mut sidecar = SidecarProcess::start();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({
            "cwd": sidecar.cwd(),
            "model": "m-1",
            "persistSession": true,
            "resume": "session-1",
            "resumeSessionAt": "message-boundary-1"
        }),
    );
    assert_eq!(open["success"], true, "resume open response: {open}");
    let options = sidecar.observed_options();
    assert_eq!(options["persistSession"], true);
    assert_eq!(options["resume"], "session-1");
    assert_eq!(options["resumeSessionAt"], "message-boundary-1");

    let query = sidecar.command("query-1", "query", json!({"text": "continue"}));
    assert_eq!(query["success"], true, "resumed query response: {query}");
    assert_eq!(query["data"]["sessionId"], "session-1");
    assert_eq!(query["data"]["accountVerified"], true);
    assert_eq!(query["data"]["account"]["apiProvider"], "firstParty");
    assert!(sidecar.first_input_consumed());
}

#[test]
fn fake_sdk_resume_mismatch_scenarios_fail_on_the_first_turn() {
    for (scenario, expected) in [
        ("resume-session-unknown", "resume_session_unknown"),
        ("resume-cwd-mismatch", "resume_cwd_mismatch"),
        ("resume-account-mismatch", "resume_account_mismatch"),
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let cwd = sidecar.cwd();
        let open = sidecar.command(
            "open-1",
            "open",
            json!({
                "cwd": cwd,
                "model": "m-1",
                "persistSession": true,
                "resume": "session-1"
            }),
        );
        assert_eq!(open["success"], true, "resume open response: {open}");

        let query = sidecar.command("query-1", "query", json!({"text": "continue"}));
        assert_eq!(query["success"], false, "resume mismatch response: {query}");
        assert_eq!(query["failure"]["code"], expected);
        assert!(
            query.get("data").is_none(),
            "a failed resume must not accept a turn: {query}"
        );
    }
}

#[test]
fn listing_forwards_only_the_bounded_provider_metadata_request() {
    let mut sidecar = SidecarProcess::start();
    let response = sidecar.command(
        "list-1",
        "list_sessions",
        json!({"cwd": sidecar.cwd(), "limit": 1000, "offset": 0}),
    );
    assert_eq!(response["success"], true, "listing response: {response}");
    assert_eq!(response["data"]["cwd"], sidecar.cwd());
    assert_eq!(
        response["data"]["sessions"],
        json!([{
            "sessionId": "session-1",
            "cwd": sidecar.cwd(),
            "createdAt": 100,
            "lastModified": 200,
            "title": "Fixture title"
        }])
    );
    assert_eq!(
        sidecar.observed_list_sessions(),
        json!({
            "dir": sidecar.cwd(),
            "limit": 1000,
            "offset": 0,
            "includeWorktrees": false,
            "includeProgrammatic": true
        })
    );
}

const WRITE_TOOLS: [&str; 6] = ["Read", "Glob", "Grep", "Edit", "Write", "MultiEdit"];
const BASH_TOOLS: [&str; 7] = ["Read", "Glob", "Grep", "Edit", "Write", "MultiEdit", "Bash"];

fn open_bash(sidecar: &mut SidecarProcess, permission_mode: &str) -> Value {
    let cwd = sidecar.cwd();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": cwd, "model": "m-1", "tools": BASH_TOOLS,
               "permissionMode": permission_mode}),
    )
}

fn next_bash_request(sidecar: &mut SidecarProcess) -> Value {
    let request = sidecar.next_callback();
    assert_eq!(request["toolName"], "Bash");
    request
}

#[test]
fn bash_is_host_mediated_in_every_permission_mode_with_bounded_views() {
    for permission_mode in ["default", "plan", "acceptEdits"] {
        let mut sidecar = SidecarProcess::start_bash();
        let open = open_bash(&mut sidecar, permission_mode);
        assert_eq!(open["success"], true, "open response: {open}");
        assert_eq!(open["data"]["tools"], json!(BASH_TOOLS));
        assert_eq!(open["data"]["permissionMode"], permission_mode);

        sidecar.command("query-1", "query", json!({"text": "run it"}));
        let denied = next_bash_request(&mut sidecar);
        assert_eq!(
            denied["command"],
            "node -e \"require('fs').writeFileSync('denied.txt','denied')\""
        );
        assert_eq!(denied["description"], "write a denied marker");
        assert_eq!(denied["commandByteLength"], 60);
        assert_eq!(denied["truncated"], false);
        sidecar.respond_callback(denied["id"].as_str().expect("callback id"), "deny");

        let allowed = next_bash_request(&mut sidecar);
        assert_eq!(allowed["command"].as_str().expect("command").len(), 128);
        assert!(
            allowed["commandByteLength"]
                .as_u64()
                .expect("command length")
                > 128
        );
        assert_eq!(
            allowed["description"].as_str().expect("description").len(),
            128
        );
        assert_eq!(allowed["truncated"], true);
        sidecar.respond_callback(allowed["id"].as_str().expect("callback id"), "allow");

        let outcomes = sidecar.bash_outcomes(2);
        assert_eq!(outcomes[0]["allowed"], false);
        assert_eq!(outcomes[0]["ran"], false);
        assert_eq!(outcomes[1]["allowed"], true);
        assert_eq!(outcomes[1]["inputUnchanged"], true);
        assert_eq!(outcomes[1]["ran"], true);
        assert_eq!(outcomes[1]["exitStatus"], 0);
        assert!(outcomes[1]["command"].as_str().expect("full command").len() > 128);
        assert_eq!(
            outcomes[1]["description"]
                .as_str()
                .expect("full description")
                .len(),
            180
        );
        assert_eq!(sidecar.file_under_cwd("denied.txt"), None);
        assert_eq!(
            sidecar.file_under_cwd("allowed.txt").as_deref(),
            Some("allowed")
        );
        assert_eq!(
            sidecar.callback_tool_names(),
            vec!["Bash".to_owned(), "Bash".to_owned()]
        );
    }
}

fn open_editing(sidecar: &mut SidecarProcess, permission_mode: &str) -> Value {
    let cwd = sidecar.cwd();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": cwd, "model": "m-1", "tools": WRITE_TOOLS,
               "permissionMode": permission_mode}),
    )
}

/// Answers the read the editing fixture always makes, then returns the write
/// request the host must decide.
fn next_write_request(sidecar: &mut SidecarProcess) -> Value {
    let read = sidecar.next_callback();
    assert_eq!(read["toolName"], "Read");
    sidecar.respond_callback(read["id"].as_str().expect("callback id"), "allow");
    let write = sidecar.next_callback();
    assert_eq!(write["toolName"], "Write");
    write
}

#[test]
fn a_two_turn_editing_session_writes_only_what_the_host_admitted() {
    let mut sidecar = SidecarProcess::start_editing();
    let open = open_editing(&mut sidecar, "default");
    assert_eq!(open["success"], true, "open response: {open}");
    assert_eq!(open["data"]["tools"], json!(WRITE_TOOLS));
    assert_eq!(open["data"]["permissionMode"], "default");

    sidecar.command("query-1", "query", json!({"text": "edit it"}));
    let first = next_write_request(&mut sidecar);
    sidecar.respond_callback(first["id"].as_str().expect("callback id"), "allow");
    sidecar.wait_for_turn_end();

    sidecar.command("query-2", "query", json!({"text": "edit it again"}));
    let second = next_write_request(&mut sidecar);
    sidecar.respond_callback(second["id"].as_str().expect("callback id"), "deny");

    let writes = sidecar.writes(2);
    assert_eq!(writes[0]["admitted"], "allowed");
    assert_eq!(writes[1]["admitted"], "denied");
    // The filesystem is the evidence: the admitted write landed, the denied
    // one never touched disk.
    assert_eq!(
        sidecar.file_under_cwd("turn-1.txt").as_deref(),
        Some("turn 1\n")
    );
    assert_eq!(sidecar.file_under_cwd("turn-2.txt"), None);
    // Every write crossed the consumer boundary first, in both turns.
    assert_eq!(
        sidecar.callback_tool_names(),
        vec![
            "Read".to_owned(),
            "Write".to_owned(),
            "Read".to_owned(),
            "Write".to_owned()
        ]
    );
}

#[test]
fn accept_edits_skips_admission_for_edits_and_nothing_else() {
    let mut sidecar = SidecarProcess::start_editing();
    let open = open_editing(&mut sidecar, "acceptEdits");
    assert_eq!(open["data"]["permissionMode"], "acceptEdits");

    sidecar.command("query-1", "query", json!({"text": "edit it"}));
    // The read is still mediated; the edit is not offered at all.
    let read = sidecar.next_callback();
    assert_eq!(read["toolName"], "Read");
    sidecar.respond_callback(read["id"].as_str().expect("callback id"), "allow");

    let writes = sidecar.writes(1);
    assert_eq!(writes[0]["admitted"], "skipped");
    assert_eq!(
        sidecar.file_under_cwd("turn-1.txt").as_deref(),
        Some("turn 1\n")
    );
    assert_eq!(sidecar.callback_tool_names(), vec!["Read".to_owned()]);
}

#[test]
fn a_mid_session_permission_mode_change_round_trips_the_confirmed_mode() {
    let mut sidecar = SidecarProcess::start_editing();
    open_editing(&mut sidecar, "default");

    let planned = sidecar.command("mode-1", "set_permission_mode", json!({"mode": "plan"}));
    assert_eq!(planned["success"], true, "mode response: {planned}");
    assert_eq!(planned["data"]["permissionMode"], "plan");

    let restored = sidecar.command("mode-2", "set_permission_mode", json!({"mode": "default"}));
    assert_eq!(restored["data"]["permissionMode"], "default");
    assert_eq!(
        sidecar.observed_permission_modes(),
        vec!["plan".to_owned(), "default".to_owned()],
        "the SDK saw exactly the two requested changes"
    );
}

#[test]
fn an_auto_approving_mode_never_reaches_the_sdk() {
    for mode in ["bypassPermissions", "auto", "dontAsk"] {
        let mut sidecar = SidecarProcess::start_editing();
        let cwd = sidecar.cwd();
        let open = sidecar.command(
            "open-1",
            "open",
            json!({"cwd": cwd, "model": "m-1", "tools": WRITE_TOOLS, "permissionMode": mode}),
        );
        assert_eq!(open["success"], false, "{mode} must be refused: {open}");
        assert_eq!(open["failure"]["code"], "permission_mode_rejected");
        // Refused before construction: the SDK was never even loaded.
        assert!(
            !sidecar.sdk_was_constructed(),
            "{mode} must be refused before the SDK is constructed"
        );
    }
}

#[test]
fn an_unadmitted_tool_name_is_refused_before_the_sdk_is_constructed() {
    let mut sidecar = SidecarProcess::start_editing();
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({"cwd": cwd, "model": "m-1", "tools": ["Read", "BashOutput"],
               "permissionMode": "default"}),
    );
    assert_eq!(open["success"], false, "open response: {open}");
    assert_eq!(open["failure"]["code"], "tools_invalid");
    assert!(!sidecar.sdk_was_constructed());
}

#[test]
fn a_write_profile_restricts_availability_without_auto_allowing_anything() {
    let mut sidecar = SidecarProcess::start_editing();
    open_editing(&mut sidecar, "acceptEdits");
    let options = sidecar.observed_options();

    // Even with writes admitted, `allowedTools` stays unset: the consumer's
    // decision is the only thing that can allow a call.
    assert_eq!(options["tools"], json!(WRITE_TOOLS));
    assert!(
        options.get("allowedTools").is_none(),
        "allowedTools bypasses per-use admission: {options}"
    );
    assert_eq!(options["permissionMode"], "acceptEdits");
    // Bash stays disallowed when this editing profile withholds it; terminal
    // and other later-card tools remain outside the route entirely.
    for forbidden in ["Bash", "BashOutput", "KillShell", "NotebookEdit", "Task"] {
        assert!(
            options["disallowedTools"]
                .as_array()
                .expect("disallowed tools are listed")
                .iter()
                .any(|tool| tool == forbidden),
            "{forbidden} must stay disallowed: {options}"
        );
    }
}

#[test]
fn an_admissible_tool_the_host_withheld_is_disallowed() {
    let mut sidecar = SidecarProcess::start();
    let cwd = sidecar.cwd();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": cwd, "model": "m-1", "tools": ["Read", "Glob", "Grep"],
               "permissionMode": "default"}),
    );
    let options = sidecar.observed_options();
    for withheld in ["Edit", "Write", "MultiEdit"] {
        assert!(
            options["disallowedTools"]
                .as_array()
                .expect("disallowed tools are listed")
                .iter()
                .any(|tool| tool == withheld),
            "{withheld} was not admitted, so it must be disallowed: {options}"
        );
    }
}

#[test]
fn close_reports_the_native_exit_it_actually_observed() {
    let mut sidecar = SidecarProcess::start();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );

    // The fake native child exits on its own well inside the declared bound.
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 2000}));
    assert_eq!(close["success"], true, "close response: {close}");
    assert_eq!(close["data"]["nativeJoin"], "exited");
    assert_eq!(close["data"]["nativeExitObserved"], true);
    assert_eq!(close["data"]["nativeExitEvent"], "exit");
    assert_eq!(close["data"]["nativeExitCode"], 0);
    assert_eq!(close["data"]["nativeExitSignal"], Value::Null);
    assert_eq!(close["data"]["sdkTransportCloseRan"], true);
    assert_eq!(close["data"]["joinBoundMs"], 2000);
    assert_eq!(sidecar.observed_close_calls(), 1);
}

#[test]
fn a_native_child_alive_at_the_bound_is_reported_as_a_survivor() {
    let mut sidecar = SidecarProcess::start_with_surviving_native_child();
    sidecar.command(
        "open-1",
        "open",
        json!({"cwd": sidecar.cwd(), "model": "m-1"}),
    );

    // The child outlives the declared bound. The retained handle still shows it
    // running, which is a positive survivor observation the host turns into
    // cleanup failure, never an absence of news.
    let close = sidecar.command("close-1", "close", json!({"joinBoundMs": 300}));
    assert_eq!(close["data"]["nativeJoin"], "survivor");
    assert_eq!(close["data"]["nativeExitObserved"], false);
    assert_eq!(close["data"]["nativeExitEvent"], Value::Null);
    assert_eq!(close["data"]["nativeExitCode"], Value::Null);
    assert_eq!(close["data"]["nativeExitSignal"], Value::Null);
    assert_eq!(close["data"]["sdkTransportCloseRan"], true);
    assert_eq!(sidecar.observed_close_calls(), 1);
}

fn fixture_mcp_server() -> Value {
    json!({
        "name": "fixture",
        "command": "/usr/bin/node",
        "args": ["server.mjs"],
        "envAllowlistKeys": ["PATH", "HOME"],
        "tools": ["search"],
        "optional": false
    })
}

const NATIVE_SDK_TOOLS: [&str; 7] = ["Read", "Glob", "Grep", "Edit", "Write", "MultiEdit", "Bash"];

fn fixture_registered_only_open(cwd: &str) -> Value {
    json!({
        "cwd": cwd,
        "model": "m-1",
        "tools": ["mcp__swallowtail-registered-tools__desktop_reconcile"],
        "permissionMode": "default",
        "mcpServers": [{
            "name": "swallowtail-registered-tools",
            "command": "/usr/bin/node",
            "args": ["courier.mjs"],
            "envAllowlistKeys": ["PATH", "HOME"],
            "tools": ["desktop_reconcile"],
            "optional": false
        }]
    })
}

#[test]
fn a_registered_only_open_admits_carrier_tools_and_disallows_every_native_sdk_tool() {
    let mut sidecar = SidecarProcess::start_scenario("mcp");
    let cwd = sidecar.cwd();
    let open = sidecar.command("open-1", "open", fixture_registered_only_open(&cwd));
    assert_eq!(open["success"], true, "registered-only open: {open}");
    assert_eq!(
        open["data"]["tools"],
        json!(["mcp__swallowtail-registered-tools__desktop_reconcile"])
    );
    let options = sidecar.observed_options();
    assert_eq!(
        options["tools"],
        json!(["mcp__swallowtail-registered-tools__desktop_reconcile"])
    );
    assert!(
        options.get("allowedTools").is_none(),
        "registered-only must never set allowedTools: {options}"
    );
    let disallowed = options["disallowedTools"]
        .as_array()
        .expect("disallowed tools are listed");
    for native in NATIVE_SDK_TOOLS {
        assert!(
            disallowed.iter().any(|tool| tool == native),
            "{native} must be disallowed on a registered-only open: {options}"
        );
        assert!(
            options["tools"]
                .as_array()
                .expect("tools")
                .iter()
                .all(|tool| tool != native),
            "{native} must not be admitted: {options}"
        );
    }
}

#[test]
fn an_empty_tool_set_stays_invalid_even_when_mcp_servers_are_declared() {
    let mut sidecar = SidecarProcess::start_scenario("mcp");
    let cwd = sidecar.cwd();
    let mut params = fixture_registered_only_open(&cwd);
    params["tools"] = json!([]);
    let open = sidecar.command("open-1", "open", params);
    assert_eq!(open["success"], false, "empty tools must fail: {open}");
    assert_eq!(open["failure"]["code"], "tools_invalid");
    assert!(!sidecar.sdk_was_constructed());
}

fn fixture_mcp_open(cwd: &str, extra_tools: &[&str], optional: bool) -> Value {
    let mut server = fixture_mcp_server();
    server["optional"] = json!(optional);
    let mut tools = vec!["Read", "Glob", "Grep"];
    tools.extend_from_slice(extra_tools);
    json!({
        "cwd": cwd,
        "model": "m-1",
        "tools": tools,
        "permissionMode": "default",
        "mcpServers": [server]
    })
}

#[test]
fn a_declared_stdio_mcp_server_connects_and_its_tool_is_mediated() {
    let mut sidecar = SidecarProcess::start_scenario("mcp");
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], false),
    );
    assert_eq!(open["success"], true, "MCP open response: {open}");
    assert_eq!(
        open["data"]["mcpServerStatus"],
        json!([{"name": "fixture", "status": "connected"}])
    );
    assert_no_mcp_metadata_leak(&open);
    assert_eq!(
        open["data"]["tools"],
        json!(["Read", "Glob", "Grep", "mcp__fixture__search"])
    );
    let options = sidecar.observed_options();
    assert_eq!(options["strictMcpConfig"], true);
    assert!(
        options.get("allowedTools").is_none(),
        "MCP must never be auto-allowed: {options}"
    );
    let server = &options["mcpServers"]["fixture"];
    assert_eq!(server["type"], "stdio");
    assert_eq!(server["command"], "/usr/bin/node");
    assert_eq!(server["alwaysLoad"], true);
    assert!(
        server["env"].is_object(),
        "MCP env must be an explicit object, never inherited process.env: {server}"
    );
    let env_keys: Vec<_> = server["env"]
        .as_object()
        .expect("MCP env is an object")
        .keys()
        .cloned()
        .collect();
    for key in ["PATH", "HOME"] {
        assert!(
            env_keys.iter().any(|existing| existing == key),
            "{key} must be copied into the explicit MCP env"
        );
    }
    assert!(
        !env_keys.iter().any(|key| key == "ANTHROPIC_API_KEY"),
        "credentials must not reach MCP env: {server}"
    );
    assert!(
        sidecar
            .observed_control_calls()
            .contains(&"mcpServerStatus".to_owned())
    );

    sidecar.command("query-1", "query", json!({"text": "search it"}));
    let request = sidecar.next_callback();
    assert_eq!(request["toolName"], "mcp__fixture__search");
    sidecar.respond_callback(request["id"].as_str().expect("callback id"), "allow");
    let admissions = sidecar.admissions(&["mcp__fixture__search", "mcp__fixture__echo"]);
    assert_eq!(admissions["mcp__fixture__search"]["behavior"], "allow");
    assert_eq!(admissions["mcp__fixture__echo"]["behavior"], "deny");
    assert_eq!(
        sidecar.callback_tool_names(),
        vec!["mcp__fixture__search".to_owned()],
        "an unadmitted MCP tool must never reach the host"
    );
    assert_eq!(
        sidecar.observed_mcp_hits(),
        vec!["mcp__fixture__search".to_owned()],
        "a denied MCP call must never reach the server"
    );
}

#[test]
fn an_undeclared_mcp_server_name_is_rejected_before_the_sdk_is_constructed() {
    let mut sidecar = SidecarProcess::start();
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        json!({
            "cwd": cwd,
            "model": "m-1",
            "tools": ["Read", "Glob", "Grep", "mcp__secret__search"],
            "permissionMode": "default"
        }),
    );
    assert_eq!(open["success"], false, "undeclared MCP open: {open}");
    assert_eq!(open["failure"]["code"], "mcp_server_undeclared");
    assert!(!sidecar.sdk_was_constructed());
}

#[test]
fn a_failing_required_mcp_server_fails_open() {
    // The fake row now carries the declared `error` and the rest of the
    // declared optional metadata (Card 146). Before the projection repair
    // this shape returned `mcp_status_invalid` instead of the bounded
    // `mcp_server_failed`, exactly the Card 145 contradiction class.
    let mut sidecar = SidecarProcess::start_scenario("mcp-required-fail");
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], false),
    );
    assert_eq!(open["success"], false, "required MCP failure: {open}");
    assert_eq!(open["failure"]["code"], "mcp_server_failed");
    assert_no_mcp_metadata_leak(&open);
}

#[test]
fn an_optional_mcp_server_failure_is_recorded_without_failing_open() {
    let mut sidecar = SidecarProcess::start_scenario("mcp-optional-fail");
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], true),
    );
    assert_eq!(open["success"], true, "optional MCP failure open: {open}");
    assert_eq!(
        open["data"]["mcpServerStatus"],
        json!([{
            "name": "fixture",
            "status": "failed",
            "failureCode": "mcp_server_failed"
        }])
    );
    assert_no_mcp_metadata_leak(&open);
    let options = sidecar.observed_options();
    assert_eq!(options["mcpServers"]["fixture"]["alwaysLoad"], false);
}

#[test]
fn native_stdio_mcp_status_metadata_preserves_the_bounded_projection() {
    for (scenario, sdk, native, expected_status) in [
        ("mcp-native-stdio", "0.3.323", "2.1.323", Some("connected")),
        ("mcp-native-stdio", "0.3.337", "2.1.337", Some("connected")),
        (
            "mcp-native-stdio-failed",
            "0.3.337",
            "2.1.337",
            Some("failed"),
        ),
        ("mcp-native-stdio", "0.3.322", "2.1.322", None),
        ("mcp-native-http", "0.3.337", "2.1.337", None),
        ("mcp-native-error-code", "0.3.337", "2.1.337", None),
        ("mcp-native-capabilities", "0.3.337", "2.1.337", None),
        ("mcp-native-unknown", "0.3.337", "2.1.337", None),
    ] {
        let mut sidecar = SidecarProcess::start_scenario_with_pair(scenario, sdk, native);
        let mut params = fixture_mcp_open(&sidecar.cwd(), &["mcp__fixture__search"], true);
        params["expectedSdkVersion"] = json!(sdk);
        params["expectedNativeVersion"] = json!(native);
        let open = sidecar.command("open-1", "open", params);
        if let Some(status) = expected_status {
            let mut row = json!({"name": "fixture", "status": status});
            if status == "failed" {
                row["failureCode"] = json!("mcp_server_failed");
            }
            assert_eq!(open["success"], true, "{scenario} {sdk}: {open}");
            assert_eq!(open["data"]["mcpServerStatus"], json!([row]));
            assert_no_mcp_metadata_leak(&open);
        } else {
            assert_eq!(open["success"], false, "{scenario} {sdk}: {open}");
            assert_eq!(open["failure"]["code"], "mcp_status_invalid");
        }
    }
}

/// The fake's faithful `0.3.293` status rows carry fixture-only marker values
/// in every declared optional field (`serverInfo`, `error`, `config`, `scope`,
/// `tools`). None of that metadata may cross the safe projection into any
/// sidecar response; its absence is the Card 146 non-leak oracle.
fn assert_no_mcp_metadata_leak(value: &Value) {
    let text = value.to_string();
    assert!(
        !text.contains("fixture-only"),
        "declared MCP-status metadata crossed the projection: {text}"
    );
}

#[test]
fn a_required_needs_auth_row_fails_open_with_the_typed_auth_code() {
    let mut sidecar = SidecarProcess::start_scenario("mcp-needs-auth");
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], false),
    );
    assert_eq!(open["success"], false, "required needs-auth open: {open}");
    assert_eq!(open["failure"]["code"], "mcp_server_needs_auth");
    assert_no_mcp_metadata_leak(&open);
}

#[test]
fn an_optional_needs_auth_row_is_recorded_as_a_bounded_needs_auth_failure() {
    let mut sidecar = SidecarProcess::start_scenario("mcp-needs-auth");
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], true),
    );
    assert_eq!(open["success"], true, "optional needs-auth open: {open}");
    assert_eq!(
        open["data"]["mcpServerStatus"],
        json!([{
            "name": "fixture",
            "status": "failed",
            "failureCode": "mcp_server_needs_auth"
        }])
    );
    assert_no_mcp_metadata_leak(&open);
}

#[test]
fn a_disabled_optional_server_is_recorded_as_a_bounded_failure() {
    let mut sidecar = SidecarProcess::start_scenario("mcp-disabled");
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], true),
    );
    assert_eq!(open["success"], true, "optional disabled open: {open}");
    assert_eq!(
        open["data"]["mcpServerStatus"],
        json!([{
            "name": "fixture",
            "status": "failed",
            "failureCode": "mcp_server_failed"
        }])
    );
    assert_no_mcp_metadata_leak(&open);
}

#[test]
fn a_pending_optional_server_is_recorded_pending_and_a_required_one_fails_bounded() {
    let mut optional = SidecarProcess::start_scenario("mcp-pending");
    let cwd = optional.cwd();
    let open = optional.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], true),
    );
    assert_eq!(open["success"], true, "optional pending open: {open}");
    assert_eq!(
        open["data"]["mcpServerStatus"],
        json!([{"name": "fixture", "status": "pending"}])
    );
    assert_no_mcp_metadata_leak(&open);

    let mut required = SidecarProcess::start_scenario("mcp-pending");
    let cwd = required.cwd();
    let open = required.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], false),
    );
    assert_eq!(open["success"], false, "required pending open: {open}");
    assert_eq!(open["failure"]["code"], "mcp_server_failed");
    assert_no_mcp_metadata_leak(&open);
}

#[test]
fn an_unknown_status_row_stays_invalid_even_with_declared_metadata() {
    let mut sidecar = SidecarProcess::start_scenario("mcp-unknown-status");
    let cwd = sidecar.cwd();
    let open = sidecar.command(
        "open-1",
        "open",
        fixture_mcp_open(&cwd, &["mcp__fixture__search"], true),
    );
    assert_eq!(open["success"], false, "unknown status open: {open}");
    assert_eq!(open["failure"]["code"], "mcp_status_invalid");
    assert_no_mcp_metadata_leak(&open);
}

#[test]
fn undeclared_top_level_row_fields_stay_invalid() {
    // `url` and `headers` are config members in 0.3.293, never top-level
    // `McpServerStatus` row fields; an undeclared top-level key stays
    // fail-closed even though every declared optional field is now admitted.
    for scenario in ["mcp-undeclared-url", "mcp-undeclared-headers"] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let cwd = sidecar.cwd();
        let open = sidecar.command(
            "open-1",
            "open",
            fixture_mcp_open(&cwd, &["mcp__fixture__search"], true),
        );
        assert_eq!(open["success"], false, "{scenario} open: {open}");
        assert_eq!(open["failure"]["code"], "mcp_status_invalid");
    }
}

#[test]
fn extra_malformed_and_foreign_rows_stay_invalid() {
    for scenario in [
        "mcp-count-mismatch",
        "mcp-malformed-row",
        "mcp-foreign-name",
    ] {
        let mut sidecar = SidecarProcess::start_scenario(scenario);
        let cwd = sidecar.cwd();
        let open = sidecar.command(
            "open-1",
            "open",
            fixture_mcp_open(&cwd, &["mcp__fixture__search"], true),
        );
        assert_eq!(open["success"], false, "{scenario} open: {open}");
        assert_eq!(open["failure"]["code"], "mcp_status_invalid");
    }
}
