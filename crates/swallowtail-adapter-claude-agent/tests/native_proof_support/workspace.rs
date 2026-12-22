use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use swallowtail_testkit::ScratchDir;

fn proof(scenario: &str, official_sdk: Option<&Path>) -> Output {
    let scratch = ScratchDir::new("swallowtail-workspace-proof");
    let root = scratch
        .path()
        .canonicalize()
        .expect("fixture root resolves");
    for directory in ["home", "tmp"] {
        std::fs::create_dir(root.join(directory)).expect("private fixture directory");
    }
    let node =
        std::env::var_os("SWALLOWTAIL_CLAUDE_AGENT_SDK_NODE").unwrap_or_else(|| "node".into());
    let runner = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/native_proof_support/workspace-proof.mjs");
    let mut command = Command::new(node);
    command
        .arg(runner)
        .arg(&root)
        .arg(scenario)
        .current_dir(&root)
        .env_clear()
        .env(
            "PATH",
            std::env::var_os("PATH").expect("Node is on the test PATH"),
        )
        .env("HOME", root.join("home"))
        .env("CLAUDE_CONFIG_DIR", root.join("home/.claude"))
        .env("TMPDIR", root.join("tmp"))
        .env("TMP", root.join("tmp"))
        .env("TEMP", root.join("tmp"));
    if let Some(path) = official_sdk {
        command.arg(path.canonicalize().expect("wrapper file resolves"));
    }
    command.output().expect("workspace proof launches Node")
}

fn assert_receipt(scenario: &str, wrapper: &str, result: Output) {
    assert!(
        result.status.success(),
        "{scenario} ({wrapper}) failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let receipt: Value = serde_json::from_slice(&result.stdout).expect("workspace proof receipt");
    assert_eq!(
        receipt,
        json!({
            "scenario": scenario,
            "wrapper": wrapper,
            "discovery": "simulated",
            "native": "unsupported: requires a confined disposable native runner",
        })
    );
}

#[test]
fn trusted_workspace_proof() {
    let scenarios = ["allow", "deny", "sibling", "restricted"];
    for scenario in scenarios {
        assert_receipt(scenario, "simulated", proof(scenario, None));
    }

    let early = proof("early-effect", None);
    assert!(!early.status.success(), "unapproved effect was accepted");
    assert!(
        String::from_utf8_lossy(&early.stderr)
            .contains("Bash must be approved before any marker effect"),
        "wrong refusal: {}",
        String::from_utf8_lossy(&early.stderr)
    );

    if let Some(path) = std::env::var_os("SWALLOWTAIL_WORKSPACE_PROOF_SDK") {
        for scenario in scenarios {
            assert_receipt(
                scenario,
                "official-0.3.317",
                proof(scenario, Some(Path::new(&path))),
            );
        }
    }
}
