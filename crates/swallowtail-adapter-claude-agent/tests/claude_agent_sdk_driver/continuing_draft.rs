//! Public continuing text turns on the ordinary local process supervisor.

use super::{local_sidecar::with_sidecar, registered_tool_route::Workspace};
use crate::host_id;
use crate::sdk_support::{
    CleanupEvent, SdkFixtureHost, SdkScenario, capture_process, preparation_with_deadline,
    turn_request,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkPackageNativePair, ClaudeAgentSdkSessionProfile, prepare_claude_agent_sdk_session,
};
use swallowtail_core::{ResourceAccess, SessionProviderStatePolicy};
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    ActivityKind, BoxEventStream, CleanupOutcome, Deadline, ProcessExit, ProcessTreeCompletion,
    RuntimeEventKind, SessionCleanupRequest, SessionOptions, TerminalStatus, WorkingResourceRef,
};
use swallowtail_testkit::ScratchDir;

const SDK_VERSION: &str = "0.3.337";
const BOUND: Duration = Duration::from_secs(10);

#[test]
fn local_continuing_draft_revision_and_interrupt_share_one_query() {
    let scratch = ScratchDir::new("claude-local-continuing-draft");
    let root = scratch.path().canonicalize().unwrap();
    let workspace_root = root.join("workspace");
    fs::create_dir(&workspace_root).unwrap();
    let seed = workspace_root.join("seed.txt");
    fs::write(&seed, "synthetic seed\n").unwrap();

    let host = host_id("claude-agent-sdk.fixture.local-continuing-draft");
    let builder = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(
            WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
            &workspace_root,
        );
    let local =
        with_sidecar(builder, &root, SDK_VERSION, "continuing-draft").build_services(host.clone());
    let workspace = Arc::new(Workspace::observing(
        Arc::clone(local.process_host()),
        workspace_root.clone(),
    ));
    // The fixture port supplies only an opaque delegated lease, with no secret bytes.
    let credentials = SdkFixtureHost::new(SdkScenario::Complete);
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
    let prepared = prepare_claude_agent_sdk_session(
        preparation_with_deadline(host, deadline())
            .with_package_native_pair(
                ClaudeAgentSdkPackageNativePair::from_package_version(SDK_VERSION).unwrap(),
            )
            .with_session_profile(ClaudeAgentSdkSessionProfile::read_only())
            .with_incremental_text(),
        SessionOptions::default(),
    )
    .unwrap();
    assert_eq!(
        prepared.request().access_policy().resource_access(),
        Some(ResourceAccess::Read)
    );
    assert_eq!(
        prepared.request().provider_state_policy(),
        Some(SessionProviderStatePolicy::Prohibited)
    );
    assert!(prepared.registered_tools().is_none());

    let mut session = block_on(prepared.open_session(services.clone())).unwrap();
    let session_id = session.session_id().clone();
    let observations = || -> Value {
        serde_json::from_slice(&fs::read(root.join("observations.json")).unwrap()).unwrap()
    };
    assert_eq!(
        observations()["queryInputCalls"],
        0,
        "open does not submit a prompt"
    );

    let turns = [
        (
            "draft",
            "Propose a short planting draft.",
            "Draft: plan",
            "Draft: plant the seed.",
        ),
        (
            "revision",
            "Revise it so watering comes first.",
            "Revision: wate",
            "Revision: water the seed first.",
        ),
        (
            "cancel",
            "Try a different revision.",
            "before interrup",
            "before interrup",
        ),
        (
            "follow-up",
            "Continue after that interruption.",
            "Next answe",
            "Next answer after interrupt.",
        ),
    ];
    for (index, (id, prompt, first, rendered)) in turns.into_iter().enumerate() {
        let request = turn_request(id, prompt).with_deadline(deadline());
        let mut turn = block_on(session.start_turn(request, services.clone())).unwrap();
        assert_eq!(turn.turn_id().as_str(), id);
        let mut events = turn.take_events().unwrap();
        let mut text = next_text(&mut events).expect("incremental text arrives before snapshot");
        assert_eq!(text, first);

        let terminal = if id == "cancel" {
            block_on(turn.cancellation().request()).unwrap();
            TerminalStatus::Cancelled
        } else {
            // The fake cannot send the complete assistant snapshot until this gate opens.
            fs::write(root.join(format!("message-{}-visible", index + 1)), "").unwrap();
            TerminalStatus::Completed
        };
        while let Some(delta) = next_text(&mut events) {
            text.push_str(&delta);
        }
        assert_eq!(text, rendered, "{id}");
        assert_eq!(
            block_on(turn.take_terminal_outcome().unwrap()).status(),
            &terminal
        );
        assert!(block_on(turn.close()).diagnostic().is_none());

        assert_eq!(session.session_id(), &session_id);
        assert!(session.provider_session_ref().is_none());
        assert!(session.resume_binding().is_none());
        let observed = observations();
        assert_eq!(observed["queryCalls"], 1);
        assert_eq!(
            observed["prompts"],
            json!(
                turns[..=index]
                    .iter()
                    .map(|(_, prompt, _, _)| {
                        json!({
                            "sessionId": "session-1",
                            "message": {"role": "user", "content": [{"type": "text", "text": prompt}]}
                        })
                    })
                    .collect::<Vec<_>>()
            ),
            "the existing query receives only the newly submitted user message"
        );
    }

    let started = Instant::now();
    let outcome = block_on(session.close(SessionCleanupRequest::new(deadline()), services.clone()));
    assert!(started.elapsed() < BOUND);
    assert!(matches!(outcome, CleanupOutcome::Degraded(_)));
    assert_eq!(
        outcome.diagnostic().unwrap().code(),
        "swallowtail.claude-agent.sdk.close_root_only_degraded"
    );
    let wire = capture.lock().unwrap();
    assert_eq!(wire.process_starts, 1);
    assert_eq!(
        wire.root_exit.map(ProcessExit::tree_completion),
        Some(ProcessTreeCompletion::RootOnly)
    );
    assert_eq!(wire.native_exit_observed, Some(true));
    assert_eq!(wire.native_join.as_deref(), Some("exited"));
    workspace.assert_released();
    assert_eq!(credentials.credential_acquisitions(), 1);
    assert_eq!(
        credentials.cleanup_events(),
        [CleanupEvent::CredentialRelease]
    );

    let observed = observations();
    let options = &observed["options"];
    assert_eq!(options["cwd"], workspace_root.to_str().unwrap());
    assert_eq!(options["tools"], json!(["Read", "Glob", "Grep"]));
    assert_eq!(options["permissionMode"], "default");
    assert_eq!(options["includePartialMessages"], true);
    assert_eq!(options["persistSession"], false);
    assert!(options.get("resume").is_none());
    assert!(options.get("resumeSessionAt").is_none());
    assert!(options.get("allowedTools").is_none());
    assert_eq!(options["settingSources"], json!([]));
    assert_eq!(options["skills"], json!([]));
    assert_eq!(options["mcpServers"], json!({}));
    let env_keys = options["env"]["keys"].as_array().unwrap();
    assert!(env_keys.contains(&json!("HOME")));
    assert!(env_keys.iter().all(|key| match key.as_str() {
        Some("HOME") => true,
        // macOS can add this to the process environment at spawn.
        Some("__CF_USER_TEXT_ENCODING") => cfg!(target_os = "macos"),
        _ => false,
    }));
    assert_eq!(observed["admissions"], json!({}));
    assert_eq!(observed["controlCalls"], json!(["continuing-close"]));
    assert_eq!(fs::read_to_string(seed).unwrap(), "synthetic seed\n");
    assert_eq!(fs::read_dir(workspace_root).unwrap().count(), 1);
    assert_eq!(fs::read_dir(root.join("home")).unwrap().count(), 0);
    local.shutdown_task_reapers().unwrap();
}

#[test]
fn restricted_profile_refuses_empty_native_admission_without_registered_tools() {
    let failure = ClaudeAgentSdkSessionProfile::from_names([], "default").unwrap_err();
    assert_eq!(
        failure.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.tool_set_empty"
    );
}

fn next_text(events: &mut BoxEventStream) -> Option<String> {
    while let Some(event) = block_on(events.next()).transpose().unwrap() {
        match event.kind() {
            RuntimeEventKind::OutputDelta => {
                return Some(event.content().unwrap().as_str().to_owned());
            }
            RuntimeEventKind::Activity(activity) => {
                assert_eq!(activity.kind(), &ActivityKind::AssistantMessage);
            }
            RuntimeEventKind::CallbackRequested(_)
            | RuntimeEventKind::DirectToolCallAvailable(_) => {
                panic!("unexpected tool request: {:?}", event.kind());
            }
            _ => {}
        }
    }
    None
}
