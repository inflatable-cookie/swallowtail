//! Registered resume with the ordinary local process supervisor.

use super::opt_in_resume::opt_in_profile;
use super::resume_prerequisites::Workspace;
use super::{CountingDispatcher, courier_binary, preparation_for, start_registered_turn};
use crate::host_id;
use crate::sdk_support::{
    CleanupEvent, SdkFixtureHost, SdkScenario, capture_process, preparation_with_deadline,
    turn_request,
};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_SIDECAR_SOURCE, ClaudeAgentSdkPackageNativePair,
    prepare_claude_agent_sdk_session,
};
use swallowtail_host_local::{LocalExecutableLaunch, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, EnvironmentRef, ExecutableRef, InteractiveSessionHandle, ProcessExit,
    ProcessTreeCompletion, RequestId, RuntimeTurnId, SessionCleanupRequest, SessionOptions,
    WorkingResourceRef,
};
use swallowtail_testkit::{ScratchDir, ScriptedAdmissionPort, fixture_admission};

const SDK_VERSION: &str = "0.3.356";
const BOUND: Duration = Duration::from_secs(10);

#[test]
fn local_supervisor_root_completion_cannot_retire_registered_session() {
    let scratch = ScratchDir::new("claude-local-registered-resume");
    let root = scratch.path().canonicalize().unwrap();
    let workspace_root = root.join("workspace");
    fs::create_dir(&workspace_root).unwrap();
    let host = host_id("claude-agent-sdk.fixture.local-registered-resume");
    let executable = ExecutableRef::new("fixture.registered-tool.courier").unwrap();
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").unwrap();
    let courier = courier_binary();
    let calls = Arc::new(AtomicUsize::new(0));
    let admission = Arc::new(ScriptedAdmissionPort::current());
    let credentials = SdkFixtureHost::new(SdkScenario::Complete);
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(
            WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
            &workspace_root,
        )
        .approve_executable(executable.clone(), courier.path())
        .approve_environment(environment.clone(), [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(Arc::new(CountingDispatcher {
            calls: Arc::clone(&calls),
        }));
    let local = with_sidecar(local, &root).build_services(host.clone());
    let workspace = Arc::new(Workspace::observing(
        Arc::clone(local.process_host()),
        workspace_root,
    ));
    let capture = Arc::new(Mutex::new(Default::default()));
    let services = local
        .services()
        .clone()
        .with_process(capture_process(
            Arc::clone(local.services().process().unwrap()),
            Arc::clone(&capture),
            None,
        ))
        .with_credential(Arc::new(credentials.clone()))
        .with_working_resource(workspace.clone());
    let deadline = || {
        Deadline::at(
            services
                .time()
                .unwrap()
                .now()
                .saturating_add_duration(BOUND),
        )
    };
    let registered = preparation_for(
        host.clone(),
        fixture_admission(Arc::clone(&admission)),
        executable,
        environment,
    );
    let prepared = prepare_claude_agent_sdk_session(
        preparation_with_deadline(host, deadline())
            .with_package_native_pair(
                ClaudeAgentSdkPackageNativePair::from_package_version(SDK_VERSION).unwrap(),
            )
            .with_session_profile(opt_in_profile())
            .with_registered_tools(registered, local.clone())
            .unwrap(),
        SessionOptions::default(),
    )
    .unwrap();

    let mut seed = block_on(prepared.open_route_session(services.clone())).unwrap();
    let bridge_turn = RuntimeTurnId::new(format!(
        "claude-agent-sdk:registered:{}",
        prepared.request().request_id().as_str()
    ))
    .unwrap();
    assert_eq!(local.operation_bridge_generations(&bridge_turn).len(), 1);
    assert_eq!(local.registered_tool_lease_count(), 1);
    assert_eq!(local.operation_bridge_listener_count(), 1);
    assert_eq!(capture.lock().unwrap().process_starts, 1);
    assert_eq!(credentials.credential_acquisitions(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let turn = turn_request("local-seed", "Read the synthetic workspace").with_deadline(deadline());
    start_registered_turn(&mut seed, turn, services.clone()).decide(true);
    let binding = seed
        .resume_binding()
        .expect("issued after seed turn")
        .clone();
    assert_eq!(
        binding.provider_session_ref().as_provider_value(),
        "session-1"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let started = Instant::now();
    let outcome =
        block_on(Box::new(seed).close(SessionCleanupRequest::new(deadline()), services.clone()));
    assert!(
        started.elapsed() < BOUND,
        "close exceeded the cleanup deadline"
    );
    assert!(matches!(outcome, CleanupOutcome::Degraded(_)));
    assert_eq!(
        outcome.diagnostic().unwrap().code(),
        "swallowtail.claude-agent.sdk.close_root_only_degraded"
    );
    {
        let wire = capture.lock().unwrap();
        // The host can force-stop the group after the close response but
        // before the sidecar exits on its own. Either status confirms root exit.
        assert_eq!(
            wire.root_exit.map(ProcessExit::tree_completion),
            Some(ProcessTreeCompletion::RootOnly)
        );
        assert_eq!(wire.native_exit_observed, Some(true));
        assert_eq!(wire.native_join.as_deref(), Some("exited"));
    }
    let observations = fs::read(root.join("observations.json")).unwrap();
    let sdk: Value = serde_json::from_slice(&observations).unwrap();
    assert_eq!(sdk["options"]["persistSession"], true);
    assert_eq!(sdk["registeredCourierExited"], true);
    assert!(
        sdk["registeredResult"]
            .to_string()
            .contains("from-dispatcher")
    );
    let rendezvous = sdk["options"]["mcpServers"]["swallowtail-registered-tools"]["args"][1]
        .as_str()
        .unwrap();
    assert!(!Path::new(rendezvous).parent().unwrap().exists());
    workspace.assert_released();
    assert_eq!(
        credentials.cleanup_events(),
        [CleanupEvent::CredentialRelease]
    );
    assert!(local.operation_bridge_generations(&bridge_turn).is_empty());
    assert_eq!(local.registered_tool_lease_count(), 0);
    assert_eq!(local.operation_bridge_listener_count(), 0);

    let admission_count = admission.validation_count();
    let Err(error) = block_on(
        prepared
            .resume_session(
                RequestId::new("local-successor").unwrap(),
                binding,
                services.clone(),
            )
            .unwrap(),
    ) else {
        panic!("a genuine binding cannot resume after root-only cleanup");
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_retirement_missing"
    );
    assert_eq!(credentials.credential_acquisitions(), 1);
    assert_eq!(admission.validation_count(), admission_count);
    assert_eq!(capture.lock().unwrap().process_starts, 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        fs::read(root.join("observations.json")).unwrap(),
        observations
    );
    assert_eq!(local.registered_tool_lease_count(), 0);
    assert_eq!(local.operation_bridge_listener_count(), 0);
    local.shutdown_task_reapers().unwrap();
}

fn with_sidecar(
    builder: swallowtail_host_local::LocalProcessHostBuilder,
    root: &Path,
) -> swallowtail_host_local::LocalProcessHostBuilder {
    let node = node_executable();
    let entry = root.join("sidecar.mjs");
    fs::write(&entry, CLAUDE_AGENT_SDK_SIDECAR_SOURCE).unwrap();
    let sdk = root.join("fake-sdk.mjs");
    fs::write(
        &sdk,
        include_str!("../../sidecar_asset_support/fake-sdk.mjs"),
    )
    .unwrap();
    fs::write(
        root.join("package.json"),
        json!({"name": "@anthropic-ai/claude-agent-sdk", "version": SDK_VERSION}).to_string(),
    )
    .unwrap();
    let manifest = root.join("manifest.json");
    fs::write(&manifest, br#"{"version":"2.1.356"}"#).unwrap();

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
                ("FAKE_SDK_SCENARIO".into(), "registered-resume".into()),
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
