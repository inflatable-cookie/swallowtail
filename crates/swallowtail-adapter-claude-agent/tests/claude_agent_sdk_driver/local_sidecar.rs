//! Shared launch recipe for the shipped sidecar and owned SDK fixtures.

use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use swallowtail_adapter_claude_agent::sdk::CLAUDE_AGENT_SDK_SIDECAR_SOURCE;
use swallowtail_host_local::{LocalExecutableLaunch, LocalProcessHostBuilder};
use swallowtail_runtime::{EnvironmentRef, ExecutableRef};

pub(super) fn with_sidecar(
    builder: LocalProcessHostBuilder,
    root: &Path,
    sdk_version: &str,
    scenario: &str,
) -> LocalProcessHostBuilder {
    let node = node_executable();
    let entry = root.join("sidecar.mjs");
    fs::write(&entry, CLAUDE_AGENT_SDK_SIDECAR_SOURCE).unwrap();
    let sdk = root.join("fake-sdk.mjs");
    fs::write(&sdk, include_str!("../sidecar_asset_support/fake-sdk.mjs")).unwrap();
    fs::write(
        root.join("package.json"),
        json!({"name": "@anthropic-ai/claude-agent-sdk", "version": sdk_version}).to_string(),
    )
    .unwrap();
    let manifest = root.join("manifest.json");
    fs::write(
        &manifest,
        json!({"version": sdk_version.replacen("0.3.", "2.1.", 1)}).to_string(),
    )
    .unwrap();

    let home = root.join("home");
    fs::create_dir(&home).unwrap();

    builder
        .approve_executable_launch(
            ExecutableRef::new("claude-agent-sdk.fixture.launch-recipe").unwrap(),
            LocalExecutableLaunch::interpreted_script(&node, entry),
        )
        .approve_environment(
            EnvironmentRef::new("claude-agent-sdk.fixture.environment").unwrap(),
            [
                (
                    "CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE".into(),
                    sdk.into_os_string(),
                ),
                (
                    "CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY".into(),
                    node.into_os_string(),
                ),
                (
                    "CLAUDE_AGENT_SDK_SIDECAR_MANIFEST".into(),
                    manifest.into_os_string(),
                ),
                (
                    "FAKE_SDK_OBSERVATIONS".into(),
                    root.join("observations.json").into_os_string(),
                ),
                ("FAKE_SDK_SCENARIO".into(), scenario.into()),
                ("HOME".into(), home.into_os_string()),
            ],
        )
}

fn node_executable() -> PathBuf {
    let node =
        std::env::var_os("SWALLOWTAIL_CLAUDE_AGENT_SDK_NODE").unwrap_or_else(|| "node".into());
    let path = Path::new(&node);
    if path.components().count() > 1 {
        return path.canonicalize().expect("configured Node executable");
    }
    std::env::split_paths(&std::env::var_os("PATH").expect("driver PATH"))
        .map(|directory| directory.join(&node))
        .find(|candidate| candidate.is_file())
        .expect("Node executable on PATH")
        .canonicalize()
        .unwrap()
}
