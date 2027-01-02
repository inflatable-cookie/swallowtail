//! Counterexample to using registered bridge teardown as retirement evidence.

mod effect;
mod restart;

use super::super::{CountingDispatcher, PendingCanUseTool};
use super::{
    BOUND, SDK_VERSION, SdkFixtureHost, SdkScenario, Workspace, capture_process, courier_binary,
    fixture_admission, host_id, opt_in_profile, preparation_for, preparation_with_deadline,
    prepare_claude_agent_sdk_session, start_registered_turn, turn_request, with_sidecar,
};
use crate::sdk_support::SanitizedWireCapture;
use futures_executor::block_on;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkPackageNativePair, ClaudeAgentSdkPreparedSession, ClaudeAgentSdkSessionProfile,
};
use swallowtail_host_local::{LocalHostServices, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    BoxFuture, CallbackPayload, CallbackResponse, CallbackResult, CleanupOutcome, Deadline,
    EnvironmentRef, ExecutableRef, HostServices, InteractiveSessionHandle, ProcessExit,
    ProcessTreeCompletion, RegisteredToolCall, RegisteredToolDispatchContext,
    RegisteredToolDispatcher, RegisteredToolOutcome, RequestId, RuntimeFailure, RuntimeTurnId,
    SessionCleanupRequest, SessionOptions, SessionResumeBinding, WorkingResourceRef,
};
use swallowtail_testkit::{ScratchDir, ScriptedAdmissionPort};

struct Dispatches {
    generations: Mutex<Vec<u64>>,
    inner: CountingDispatcher,
}

impl RegisteredToolDispatcher for Dispatches {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        self.generations
            .lock()
            .unwrap()
            .push(call.binding().lease_generation().get());
        self.inner.dispatch(call, context)
    }
}

fn deadline(services: &HostServices) -> Deadline {
    Deadline::at(
        services
            .time()
            .unwrap()
            .now()
            .saturating_add_duration(BOUND),
    )
}

fn assert_resume_refused(
    prepared: &ClaudeAgentSdkPreparedSession,
    binding: &SessionResumeBinding,
    services: &HostServices,
    code: &str,
) {
    let Err(error) = block_on(
        prepared
            .resume_session(
                RequestId::new("retirement-probe").unwrap(),
                binding.clone(),
                services.clone(),
            )
            .unwrap(),
    ) else {
        panic!("registered resume must refuse with {code}");
    };
    assert_eq!(error.diagnostic().code(), code);
}

fn bridge_turn_for(prepared: &ClaudeAgentSdkPreparedSession) -> RuntimeTurnId {
    RuntimeTurnId::new(format!(
        "claude-agent-sdk:registered:{}",
        prepared.request().request_id().as_str()
    ))
    .unwrap()
}

fn generation(local: &LocalHostServices, prepared: &ClaudeAgentSdkPreparedSession) -> u64 {
    let generations = local.operation_bridge_generations(&bridge_turn_for(prepared));
    let [("registered-tool", generation)] = generations.as_slice() else {
        panic!("expected one registered generation, got {generations:?}");
    };
    *generation
}

struct Witness(BufReader<TcpStream>);

impl Witness {
    fn accept(listener: TcpListener) -> Self {
        listener.set_nonblocking(true).unwrap();
        let stream = wait_for(BOUND, || match listener.accept() {
            Ok((stream, _)) => Some(stream),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
            Err(error) => panic!("witness connection failed: {error}"),
        });
        // An accepted socket can inherit the listener's nonblocking mode.
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(BOUND)).unwrap();
        stream.set_write_timeout(Some(BOUND)).unwrap();
        let mut witness = Self(BufReader::new(stream));
        assert_eq!(witness.line("handshake"), "ready");
        witness
    }

    fn line(&mut self, operation: &str) -> String {
        let mut response = String::new();
        self.0.read_line(&mut response).unwrap_or_else(|error| {
            panic!("witness {operation} response did not arrive: {error}");
        });
        response.trim_end().to_owned()
    }

    fn command(&mut self, command: &str) -> String {
        writeln!(self.0.get_mut(), "{command}").unwrap();
        self.line(command)
    }

    fn close(mut self) {
        assert_eq!(
            self.command("close"),
            "",
            "witness closed its control connection"
        );
    }
}

fn wait_for<T>(bound: Duration, mut ready: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(
            started.elapsed() < bound,
            "fixture did not settle within {bound:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn bounded_exit(mut child: Child) -> ExitStatus {
    let started = Instant::now();
    while started.elapsed() < BOUND {
        match child.try_wait() {
            Ok(Some(exit)) => return exit,
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("fixture child failed to join inside its independent deadline");
}

fn assert_replay_refused(pending: &PendingCanUseTool) {
    assert!(pending.respond(pending.turn_id.clone(), true).is_err());
}

fn allow_response(pending: &PendingCanUseTool) -> CallbackResponse {
    CallbackResponse::new(
        pending.request.callback_id().clone(),
        pending.turn_id.clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"decision":"allow"}"#.to_vec(), 4096).unwrap(),
        ),
    )
}

#[test]
fn root_only_retirement_blocks_resume_even_after_registered_revocation() {
    exercise_retained_writer(false);
}

#[test]
fn leaked_sidecar_output_writer_blocks_verified_close_and_retirement() {
    exercise_retained_writer(true);
}

fn exercise_retained_writer(hold_output_open: bool) {
    let scratch = ScratchDir::new("claude-retirement-witness");
    let root = scratch.path().canonicalize().unwrap();
    let workspace_root = root.join("workspace");
    fs::create_dir(&workspace_root).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();

    let host = host_id("claude-agent-sdk.fixture.retirement-witness");
    let courier = courier_binary();
    let executable = ExecutableRef::new("fixture.registered-tool.courier").unwrap();
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").unwrap();
    let dispatches = Arc::new(Dispatches {
        generations: Mutex::default(),
        inner: CountingDispatcher {
            calls: Default::default(),
        },
    });
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(
            WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
            &workspace_root,
        )
        .approve_executable(executable.clone(), courier.path())
        .approve_environment(environment.clone(), [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(dispatches.clone());
    let local =
        with_sidecar(local, &root, SDK_VERSION, "registered-activity").build_services(host.clone());
    let fixture_home = root.join("home");
    fs::write(
        fixture_home.join("witness-port"),
        listener.local_addr().unwrap().port().to_string(),
    )
    .unwrap();
    if hold_output_open {
        fs::write(fixture_home.join("hold-output-open"), []).unwrap();
    }
    fs::rename(root.join("fake-sdk.mjs"), root.join("base-sdk.mjs")).unwrap();
    fs::write(
        root.join("fake-sdk.mjs"),
        include_str!("retirement-peer.mjs"),
    )
    .unwrap();

    let workspace = Arc::new(Workspace::observing(
        Arc::clone(local.process_host()),
        workspace_root.clone(),
    ));
    let credentials = SdkFixtureHost::new(SdkScenario::Complete);
    let capture = Arc::new(Mutex::new(SanitizedWireCapture::default()));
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
    let admission = Arc::new(ScriptedAdmissionPort::current());
    let prepare = |profile| {
        let registered = preparation_for(
            host.clone(),
            fixture_admission(Arc::clone(&admission)),
            executable.clone(),
            environment.clone(),
        );
        prepare_claude_agent_sdk_session(
            preparation_with_deadline(host.clone(), deadline(&services))
                .with_package_native_pair(
                    ClaudeAgentSdkPackageNativePair::from_package_version(SDK_VERSION).unwrap(),
                )
                .with_session_profile(profile)
                .with_registered_tools(registered, local.clone())
                .unwrap(),
            SessionOptions::default(),
        )
        .unwrap()
    };

    let prepared = prepare(opt_in_profile());
    let mut seed = block_on(prepared.open_route_session(services.clone())).unwrap();
    let mut witness = Witness::accept(listener);
    let old_generation = generation(&local, &prepared);
    let turn = |id, prompt| turn_request(id, prompt).with_deadline(deadline(&services));
    let first = start_registered_turn(
        &mut seed,
        turn("retirement-seed", "Seed the conversation"),
        services.clone(),
    );
    let old_callbacks = first.callbacks.responder();
    let old_grant = allow_response(&first);
    first.decide(true);
    let binding = seed.resume_binding().unwrap().clone();
    let observation: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("observations.json")).unwrap()).unwrap();
    assert_eq!(
        observation["options"]["settingSources"],
        serde_json::json!([])
    );
    let old_args = observation["options"]["mcpServers"]["swallowtail-registered-tools"]["args"]
        .as_array()
        .unwrap();
    let [wire_tag, rendezvous] = old_args.as_slice() else {
        panic!("unexpected courier argv")
    };
    let rendezvous = Path::new(rendezvous.as_str().unwrap());
    assert_eq!(*dispatches.generations.lock().unwrap(), [old_generation]);
    assert_resume_refused(
        &prepared,
        &binding,
        &services,
        "swallowtail.claude-agent.sdk.registered_resume_predecessor_active",
    );

    let pending = start_registered_turn(
        &mut seed,
        turn("retirement-pending", "Ask for another action"),
        services.clone(),
    );
    let close_started = Instant::now();
    let outcome = block_on(Box::new(seed).close(
        SessionCleanupRequest::new(deadline(&services)),
        services.clone(),
    ));
    assert!(close_started.elapsed() < BOUND);
    let root_exit = capture
        .lock()
        .unwrap()
        .root_exit
        .map(ProcessExit::tree_completion);
    let code = outcome.diagnostic().unwrap().code();
    if hold_output_open {
        assert_eq!(code, "swallowtail.claude-agent.sdk.close_root_unconfirmed");
        assert_eq!(root_exit, None);
    } else {
        assert_eq!(
            code,
            "swallowtail.claude-agent.sdk.close_root_only_degraded"
        );
        assert_eq!(root_exit, Some(ProcessTreeCompletion::RootOnly));
    }
    assert!(
        local
            .operation_bridge_generations(&bridge_turn_for(&prepared))
            .is_empty()
    );
    assert_eq!(local.registered_tool_lease_count(), 0);
    assert_eq!(local.operation_bridge_listener_count(), 0);
    assert!(!rendezvous.parent().unwrap().exists());
    workspace.assert_released();
    assert_eq!(
        credentials.cleanup_events(),
        [crate::sdk_support::CleanupEvent::CredentialRelease]
    );
    assert_replay_refused(&pending);
    assert_resume_refused(
        &prepared,
        &binding,
        &services,
        "swallowtail.claude-agent.sdk.registered_resume_retirement_missing",
    );
    assert_eq!(capture.lock().unwrap().process_starts, 1);
    assert_eq!(credentials.credential_acquisitions(), 1);

    // Independent fresh control only. The rejected resume is never retried as
    // a fresh conversation. Reuse the same host and logical bridge turn to
    // exercise a different generation at the closest possible boundary.
    let fresh = prepare(ClaudeAgentSdkSessionProfile::read_only());
    let fresh_services = services
        .clone()
        .with_working_resource(local.process_host().clone());
    let mut successor = block_on(fresh.open_route_session(fresh_services.clone())).unwrap();
    let new_generation = generation(&local, &fresh);
    assert_ne!(old_generation, new_generation);
    let denied = start_registered_turn(
        &mut successor,
        turn("fresh-denied", "Wait for a fresh decision"),
        fresh_services.clone(),
    );
    assert!(block_on(old_callbacks.respond(old_grant)).is_err());
    assert_replay_refused(&pending);

    let replay = Command::new(courier.path())
        .args([
            std::ffi::OsStr::new(wire_tag.as_str().unwrap()),
            rendezvous.as_os_str(),
        ])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(
        !bounded_exit(replay).success(),
        "old courier recipe cannot reattach"
    );
    denied.decide(false);
    assert_eq!(*dispatches.generations.lock().unwrap(), [old_generation]);

    // A hypothetical reader of the old conversation would see a late
    // predecessor write even while the fresh dispatcher is properly fenced.
    let transcript = fixture_home.join("synthetic-transcript");
    let mut would_be_reader = File::open(&transcript).unwrap();
    let mut before = String::new();
    would_be_reader.read_to_string(&mut before).unwrap();
    assert_eq!(before, "seed");
    assert_eq!(witness.command("read"), "seed");
    assert_eq!(witness.command("append"), "written");
    let mut late = String::new();
    would_be_reader.read_to_string(&mut late).unwrap();
    assert_eq!(late, "+retained-write");
    assert_eq!(*dispatches.generations.lock().unwrap(), [old_generation]);

    let approved = start_registered_turn(
        &mut successor,
        turn("fresh-allowed", "Use one fresh decision"),
        fresh_services.clone(),
    );
    let fresh_responder = approved.callbacks.responder();
    let fresh_grant = allow_response(&approved);
    approved.decide(true);
    assert!(block_on(fresh_responder.respond(fresh_grant)).is_err());
    assert_eq!(
        *dispatches.generations.lock().unwrap(),
        [old_generation, new_generation]
    );
    assert!(
        successor.resume_binding().is_none(),
        "fresh control is nonpersistent"
    );

    witness.close();
    let outcome = block_on(Box::new(successor).close(
        SessionCleanupRequest::new(deadline(&fresh_services)),
        fresh_services,
    ));
    assert!(matches!(outcome, CleanupOutcome::Degraded(_)));
    assert_eq!(local.registered_tool_lease_count(), 0);
    assert_eq!(local.operation_bridge_listener_count(), 0);
    local.shutdown_task_reapers().unwrap();
}
