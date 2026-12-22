use super::{NativeProofLaunch, SidecarProcess, sha256_hex};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use swallowtail_testkit::ScratchDir;

const SDK_VERSION: &str = "0.3.337";
const NATIVE_VERSION: &str = "2.1.337";
const SESSION: &str = "6d830619-5dbd-4705-b62c-3a65ee109e91";
const FAKE_SDK: &[u8] = include_bytes!("fake-sdk-native-wire.mjs");

fn read_original_sdk(path: &Path) -> Vec<u8> {
    let bytes = fs::read(path).expect("read requested official sdk.mjs");
    let ledger: Value = serde_json::from_str(include_str!(
        "../fixtures/claude-agent-sdk-0.3.337/dist-inventory.json"
    ))
    .expect("frozen wrapper inventory");
    assert_eq!(
        sha256_hex(&bytes),
        ledger["per_file_sha256"][SDK_VERSION]["sdk.mjs"]
            .as_str()
            .expect("frozen sdk.mjs SHA-256"),
        "only the frozen wrapper may execute in the original-wrapper proof"
    );
    bytes
}

struct Case<'a> {
    scenario: &'a str,
    resume: bool,
    credits: Option<bool>,
    send_restricted_prompt: bool,
    expected_code: &'a str,
}

fn run_case(sdk: &[u8], workspace: &Path, case: Case<'_>) -> (Value, Value) {
    let scratch = ScratchDir::new("claude-sdk-account-source");
    let directory = scratch.path();
    let home = directory.join("home");
    let temp = directory.join("tmp");
    fs::create_dir(&home).expect("private home");
    fs::create_dir(&temp).expect("private temp");
    for (name, bytes) in [
        ("sdk.mjs", sdk),
        (
            "account-source-sdk.mjs",
            include_bytes!("account-source-sdk.mjs").as_slice(),
        ),
        (
            "account-source-peer.mjs",
            include_bytes!("account-source-peer.mjs").as_slice(),
        ),
        (
            "subscription-preflight-classifier.mjs",
            include_bytes!("../../sidecar/subscription-preflight-classifier.mjs").as_slice(),
        ),
    ] {
        fs::write(directory.join(name), bytes).expect("write proof fixture");
    }
    let mut scenario = json!({"scenario": case.scenario, "originalSession": SESSION});
    if let Some(credits) = case.credits {
        scenario["credits"] = json!(credits);
    }
    for (name, record) in [
        ("scenario.json", scenario),
        (
            "package.json",
            json!({"name": "@anthropic-ai/claude-agent-sdk", "version": SDK_VERSION}),
        ),
        ("manifest.json", json!({"version": NATIVE_VERSION})),
    ] {
        fs::write(directory.join(name), record.to_string()).expect("write proof metadata");
    }
    let environment = [
        (
            "PATH".to_owned(),
            std::env::var("PATH").expect("Node search path"),
        ),
        (
            "HOME".to_owned(),
            home.to_str().expect("UTF-8 home").to_owned(),
        ),
        (
            "TMPDIR".to_owned(),
            temp.to_str().expect("UTF-8 temp").to_owned(),
        ),
    ];
    let mut sidecar = SidecarProcess::start_native_proof(&NativeProofLaunch {
        directory,
        sdk_module: &directory.join("account-source-sdk.mjs"),
        native_binary: &directory.join("account-source-peer.mjs"),
        native_manifest: &directory.join("manifest.json"),
        scenario: case.scenario,
        native_lifetime_ms: "0",
        environment: &environment,
    });
    let mut open = json!({
        "cwd": workspace,
        "model": "claude-sonnet-5",
        "permissionMode": "default",
        "persistSession": true,
        "expectedSdkVersion": SDK_VERSION,
        "expectedNativeVersion": NATIVE_VERSION,
    });
    if case.resume {
        open["resume"] = json!(SESSION);
    }
    let ready = sidecar.command("open", "open", open);
    assert_eq!(ready["success"], case.scenario != "cloud", "{ready}");
    let receipt = fs::read_to_string(directory.join("preflight.json")).expect("classifier receipt");
    for label in ["fixture-account.invalid", "fixture-organization.invalid"] {
        assert!(!receipt.contains(label));
        assert!(!ready.to_string().contains(label));
    }
    let preflight: Value = serde_json::from_str(&receipt).expect("bounded classifier results");
    let phase = if case.resume { "resume" } else { "open" };
    assert_eq!(preflight["before"], preflight["after"], "{preflight}");
    assert_eq!(preflight["after"]["phase"], phase, "{preflight}");
    assert_eq!(preflight["after"]["decision"], "refuse", "{preflight}");
    assert_eq!(
        preflight["after"]["code"], case.expected_code,
        "{preflight}"
    );

    // Only the restricted control sends a synthetic prompt. It confirms the
    // peer would detect a user frame if it crossed a refused preflight.
    if case.send_restricted_prompt {
        let turn = sidecar.command(
            "query",
            "query",
            json!({"turnId": "fixture-turn", "text": "offline fixture"}),
        );
        assert_eq!(turn["success"], true, "{turn}");
        assert_eq!(turn["data"]["sessionId"], SESSION, "{turn}");
        sidecar.wait_for_turn_end();
    }
    let closed = sidecar.command("close", "close", json!({"joinBoundMs": 2_000}));
    assert_eq!(closed["success"], true, "{closed}");
    let peer: Value = serde_json::from_slice(
        &fs::read(directory.join("peer.json")).expect("joined peer observations"),
    )
    .expect("peer receipt");
    assert_eq!(peer["initialized"], true, "{peer}");
    assert_eq!(
        peer["userFrames"],
        u64::from(case.send_restricted_prompt),
        "{peer}"
    );
    assert_eq!(
        peer["sourceChanged"],
        case.scenario == "source_changed",
        "{peer}"
    );
    if sdk != FAKE_SDK {
        assert_eq!(peer["resumeArg"], case.resume, "{peer}");
    }
    (preflight["after"].clone(), peer)
}

fn prove_launch_limit(sdk: &[u8]) {
    let workspace = ScratchDir::new("claude-sdk-account-workspace");
    let workspace = workspace.path();
    let (plan, _) = run_case(
        sdk,
        workspace,
        Case {
            scenario: "plan",
            resume: false,
            credits: None,
            send_restricted_prompt: true,
            expected_code: "delegated_auth_missing",
        },
    );
    for (scenario, expected_code) in [
        ("plan", "delegated_auth_missing"),
        ("direct_key", "metered_api_key_source"),
        ("console_key", "metered_api_key_source"),
        ("keyless_console", "delegated_auth_missing"),
        ("cloud", "metered_non_first_party_provider"),
        ("ambiguous", "token_source_unverified"),
        ("source_changed", "delegated_auth_missing"),
        ("resumed_same_account", "delegated_auth_missing"),
        ("resumed_drift", "delegated_auth_missing"),
    ] {
        let resume = scenario.starts_with("resumed_");
        for credits in if scenario == "plan" {
            &[Some(false), Some(true)][..]
        } else {
            &[None]
        } {
            let (decision, peer) = run_case(
                sdk,
                workspace,
                Case {
                    scenario,
                    resume,
                    credits: *credits,
                    send_restricted_prompt: false,
                    expected_code,
                },
            );
            if expected_code == "delegated_auth_missing" {
                assert_eq!(decision["evidence"], plan["evidence"], "{scenario}");
            }
            assert_eq!(
                peer["accountChanged"],
                scenario == "resumed_drift",
                "{peer}"
            );
        }
    }
}

#[test]
fn prepared_launch_snapshot_refuses_unproven_plan_source_and_account_continuity() {
    prove_launch_limit(FAKE_SDK);
    // Conventional CI stays offline. An explicit local proof input admits
    // only the exact wrapper bytes, always against the owned stdio peer.
    if let Some(path) = std::env::var_os("SWALLOWTAIL_CLAUDE_ACCOUNT_PROOF_SDK") {
        prove_launch_limit(&read_original_sdk(Path::new(&path)));
    }
}
