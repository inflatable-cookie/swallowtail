//! Scripted stdio driver integration tests for opt-in Codex `0.179.0` strict
//! turn observation (`CodexAppServerDriver::with_strict_turn_observation` and
//! `CodexSessionProfileInput::with_strict_turn_observation`).
//!
//! Exercises the real `CodexAppServerDriver` -> `RpcConnection` + pump ->
//! `PendingSessionOpen` -> `CodexSessionHandle` -> `ActiveTurn` path over
//! scripted stdio without live providers, credentials, or consumer changes.

use crate::support::registered::wait_until;
use crate::support::{
    FakeProcessService, app_server_plan_for_version, app_server_session_agreement, close_session,
    host_services, session_resume_binding, working_resource,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use swallowtail_adapter_codex::{
    CODEX_CLI_AXIS, CodexAppServerDriver, CodexModelSelection, CodexPreparationInput,
    CodexPreparationProbe, CodexPreparedDriver, CodexSessionProfileInput,
    codex_chatgpt_subscription_access_profile, prepare_codex,
};
use swallowtail_core::{
    AccessProfileId, AccessStatus, Capability, CapabilityConstraint, CapabilityRequirement,
    ConfiguredInstanceId, CredentialState, DriverRole, EndpointAuthorization, EntitlementState,
    ExecutionHostId, FailureKind, HostServiceKind, InstanceRevision, InstanceTargetRef,
    InterfaceVersionAxis, ModelId, ModelRouteId, ModelRouteRevision, ReasoningMode,
    RuntimeReadiness, SessionAccessPolicy, SupportAuthority,
};
use swallowtail_runtime::{
    BoxFuture, CancellationAcknowledgement, CleanupOutcome, Deadline, DiscoveryCancellation,
    EnvironmentRef, ExecutableRef, HostServices, InstalledExecutableTarget,
    InteractiveSessionDriver, JoinedTask, MonotonicInstant, OpenSessionRequest, OperationContent,
    PreparedAccessEvidence, ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk,
    ProcessOutputStream, ProcessRequest, ProcessService, RequestId, ResumeSessionRequest,
    RuntimeEventKind, RuntimeFailure, RuntimeTurnId, ScopeId, ScopedTaskService, SessionOptions,
    TerminalStatus, TimeService, TurnRequest, WorkingResourceRef,
};

use swallowtail_testkit::FakeTaskService;

const QUALIFIED_0_179_0: &str = "0.179.0";
const DEFAULT_PLANNED_MODEL: &str = "gpt-5.4-mini";

struct TurnScript {
    turn_id: String,
    notifications: Vec<Value>,
    disconnect_after: bool,
    hold_open: bool,
}

impl TurnScript {
    fn new(turn_id: &str, notifications: Vec<Value>) -> Self {
        Self {
            turn_id: turn_id.to_owned(),
            notifications,
            disconnect_after: false,
            hold_open: false,
        }
    }

    fn disconnect_after(mut self) -> Self {
        self.disconnect_after = true;
        self
    }

    fn hold_open(mut self) -> Self {
        self.hold_open = true;
        self
    }
}

struct ScriptedStrictState {
    thread_start_response: Value,
    thread_resume_response: Option<Value>,
    turns: Mutex<VecDeque<TurnScript>>,
    delay_interrupt_completion: AtomicBool,
    messages: Mutex<Vec<Value>>,
    output: Mutex<VecDeque<ProcessOutputChunk>>,
    input: Mutex<Vec<u8>>,
    closed: AtomicBool,
    forced: AtomicBool,
    waited: AtomicBool,
    started: AtomicBool,
    output_enqueued: AtomicUsize,
    output_delivered: AtomicUsize,
    output_processed: AtomicUsize,
}

impl ScriptedStrictState {
    fn new(thread_model: &str, turns: Vec<TurnScript>) -> Self {
        Self {
            thread_start_response: json!({
                "thread": {"id": "thread-strict-1"},
                "model": thread_model,
                "modelProvider": "openai"
            }),
            thread_resume_response: None,
            turns: Mutex::new(turns.into()),
            delay_interrupt_completion: AtomicBool::new(false),
            messages: Mutex::new(Vec::new()),
            output: Mutex::new(VecDeque::new()),
            input: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            forced: AtomicBool::new(false),
            waited: AtomicBool::new(false),
            started: AtomicBool::new(false),
            output_enqueued: AtomicUsize::new(0),
            output_delivered: AtomicUsize::new(0),
            output_processed: AtomicUsize::new(0),
        }
    }

    fn wait_until_processed(&self, frame: usize) {
        wait_until(|| self.output_processed.load(Ordering::SeqCst) >= frame);
    }

    fn with_delayed_interrupt_completion(self) -> Self {
        self.delay_interrupt_completion
            .store(true, Ordering::SeqCst);
        self
    }

    fn messages(&self) -> Vec<Value> {
        self.messages.lock().expect("messages lock").clone()
    }

    fn with_thread_start_response(mut self, response: Value) -> Self {
        self.thread_start_response = response;
        self
    }

    fn with_thread_resume_response(mut self, response: Value) -> Self {
        self.thread_resume_response = Some(response);
        self
    }

    fn push(&self, message: Value) {
        self.push_tracked(message);
    }

    fn push_tracked(&self, message: Value) -> usize {
        let mut bytes = serde_json::to_vec(&message).expect("fixture JSON serializes");
        bytes.push(b'\n');
        let mut output = self.output.lock().expect("output lock");
        output.push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
        self.output_enqueued.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }

    fn methods(&self) -> Vec<String> {
        self.messages
            .lock()
            .expect("messages lock")
            .iter()
            .filter_map(|msg| msg.get("method")?.as_str().map(str::to_owned))
            .collect()
    }

    fn turn_start_count(&self) -> usize {
        self.methods()
            .iter()
            .filter(|method| method.as_str() == "turn/start")
            .count()
    }
}

struct ScriptedStrictServer {
    state: Arc<ScriptedStrictState>,
}

impl ScriptedStrictServer {
    fn new(state: ScriptedStrictState) -> (Arc<Self>, Arc<ScriptedStrictState>) {
        let state = Arc::new(state);
        (
            Arc::new(Self {
                state: Arc::clone(&state),
            }),
            state,
        )
    }
}

impl ProcessService for ScriptedStrictServer {
    fn start(
        &self,
        _scope: ScopeId,
        _request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        self.state.started.store(true, Ordering::SeqCst);
        let handle = ScriptedStrictHandle {
            state: Arc::clone(&self.state),
        };
        Box::pin(async move { Ok(Box::new(handle) as Box<dyn ProcessHandle>) })
    }
}

// ProcessHandle::wait can return before the pump publishes its idle failure.
#[derive(Default)]
struct PumpTrackingTasks {
    tasks: FakeTaskService,
    pump_finished: Arc<AtomicBool>,
}

impl ScopedTaskService for PumpTrackingTasks {
    fn spawn(
        &self,
        scope: ScopeId,
        task: BoxFuture<'static, ()>,
    ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
        if !scope.as_str().starts_with("codex-app-server:session:") {
            return self.tasks.spawn(scope, task);
        }
        let finished = Arc::clone(&self.pump_finished);
        self.tasks.spawn(
            scope,
            Box::pin(async move {
                task.await;
                finished.store(true, Ordering::SeqCst);
            }),
        )
    }
}

fn track_pump(process: Arc<ScriptedStrictServer>) -> (HostServices, Arc<PumpTrackingTasks>) {
    let tasks = Arc::new(PumpTrackingTasks::default());
    let services = host_services(process).with_task(tasks.clone());
    (services, tasks)
}

struct ScriptedStrictHandle {
    state: Arc<ScriptedStrictState>,
}

impl ScriptedStrictHandle {
    fn respond(&self, message: &Value) {
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            return;
        };
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            return;
        };
        match method {
            "initialize" => self.state.push(json!({
                "id": id,
                "result": {
                    "codexHome": "/private/codex-home",
                    "platformFamily": "unix",
                    "platformOs": "macos",
                    "userAgent": "fixture"
                }
            })),
            "thread/start" => self.state.push(json!({
                "id": id,
                "result": self.state.thread_start_response.clone()
            })),
            "thread/resume" => {
                let result = self
                    .state
                    .thread_resume_response
                    .clone()
                    .unwrap_or_else(|| self.state.thread_start_response.clone());
                self.state.push(json!({
                    "id": id,
                    "result": result
                }));
            }
            "turn/start" => {
                let script = self
                    .state
                    .turns
                    .lock()
                    .expect("turns lock")
                    .pop_front()
                    .expect("scripted turn available");
                self.state.push(json!({
                    "id": id,
                    "result": {"turn": {"id": script.turn_id}}
                }));
                for notification in script.notifications {
                    self.state.push(notification);
                }
                if script.disconnect_after {
                    self.state.closed.store(true, Ordering::SeqCst);
                }
                let _ = script.hold_open;
            }
            "turn/interrupt" => {
                let thread_id = message["params"]["threadId"]
                    .as_str()
                    .unwrap_or("thread-strict-1");
                let turn_id = message["params"]["turnId"].as_str().unwrap_or("turn-1");
                self.state.push(json!({"id": id, "result": {}}));
                if !self.state.delay_interrupt_completion.load(Ordering::SeqCst) {
                    self.state.push(json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": thread_id,
                            "turn": {"id": turn_id, "items": [], "status": "interrupted"}
                        }
                    }));
                }
            }
            _ => {}
        }
    }
}

impl ProcessHandle for ScriptedStrictHandle {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let mut input = self.state.input.lock().expect("input lock");
        input.extend_from_slice(chunk.bytes());
        let mut lines = Vec::new();
        while let Some(newline) = input.iter().position(|byte| *byte == b'\n') {
            lines.push(input.drain(..=newline).collect::<Vec<_>>());
        }
        drop(input);
        for line in lines {
            let message: Value = serde_json::from_slice(&line).expect("driver sends valid JSONL");
            self.state
                .messages
                .lock()
                .expect("messages lock")
                .push(message.clone());
            self.respond(&message);
        }
        Box::pin(async { Ok(()) })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.closed.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        Box::pin(async move {
            // The pump requests its next frame only after dispatching the
            // previously delivered frame.
            self.state.output_processed.store(
                self.state.output_delivered.load(Ordering::SeqCst),
                Ordering::SeqCst,
            );
            loop {
                if let Some(chunk) = self.state.output.lock().expect("output lock").pop_front() {
                    self.state.output_delivered.fetch_add(1, Ordering::SeqCst);
                    return Ok(Some(chunk));
                }
                if self.state.closed.load(Ordering::SeqCst)
                    || self.state.forced.load(Ordering::SeqCst)
                {
                    return Ok(None);
                }
                thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.closed.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.forced.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        self.state.waited.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(ProcessExit::new(true, Some(0))) })
    }
}

fn plan_for(version: &str) -> swallowtail_core::PreflightPlan {
    app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        version,
        [],
        [],
    )
}

fn strict_driver() -> CodexAppServerDriver {
    CodexAppServerDriver::new(EnvironmentRef::new("codex-saved-login").expect("env"))
        .with_strict_turn_observation()
}

fn standard_driver() -> CodexAppServerDriver {
    CodexAppServerDriver::new(EnvironmentRef::new("codex-saved-login").expect("env"))
}

fn open_request(id: &str) -> OpenSessionRequest {
    OpenSessionRequest::new(
        RequestId::new(id).expect("request id"),
        working_resource(),
        None,
        app_server_session_agreement(SessionAccessPolicy::read_only()),
    )
}

fn turn_request(id: &str, prompt: &str) -> TurnRequest {
    TurnRequest::new(
        RuntimeTurnId::new(id).expect("turn id"),
        OperationContent::new(prompt).expect("prompt"),
    )
}

#[test]
fn strict_turn_observation_rejects_non_0_179_0_before_process_start() {
    let (process, state) =
        ScriptedStrictServer::new(ScriptedStrictState::new(DEFAULT_PLANNED_MODEL, Vec::new()));
    let err = block_on(strict_driver().open_session(
        plan_for("0.174.0"),
        open_request("strict-old-version"),
        host_services(process),
    ))
    .err()
    .expect("0.174.0 must be rejected before spawn");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.turn_observation_version_unsupported"
    );
    assert!(!state.started(), "rejected version must not spawn process");
}

#[test]
fn prepared_session_strict_turn_observation_gates_exact_0_179_0_and_forwards_driver() {
    let probe_services = |version_line: &str| {
        let (process, _state) = FakeProcessService::completed(version_line);
        host_services(process)
            .with_time(Arc::new(swallowtail_testkit::FakeClock::at(0)))
            .with_working_resource(
                swallowtail_testkit::RecordingHostServices::default()
                    .services()
                    .working_resource()
                    .expect("working resource")
                    .clone(),
            )
    };
    let prepare_for = |version_line: &str| {
        let services = probe_services(version_line);
        let profile = codex_chatgpt_subscription_access_profile(
            AccessProfileId::new("codex.chatgpt.subscription").expect("profile"),
        );
        let status = AccessStatus::new(
            profile.id().clone(),
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            SupportAuthority::ProviderSupported,
        );
        let input = CodexPreparationInput::new(
            CodexPreparedDriver::AppServer,
            ConfiguredInstanceId::new("codex.app-server.strict").expect("instance"),
            InstanceRevision::new("rev-1").expect("rev"),
            ExecutionHostId::new("host.local").expect("host id"),
            InstalledExecutableTarget::new(
                ExecutableRef::new("/usr/local/bin/codex").expect("exe"),
                InterfaceVersionAxis::new(CODEX_CLI_AXIS).expect("axis"),
            ),
            EnvironmentRef::new("codex-saved-login").expect("env"),
            profile,
            PreparedAccessEvidence::caller_asserted(status),
        );
        let probe = CodexPreparationProbe::new(
            RequestId::new("probe-strict").expect("req"),
            ScopeId::new("probe-strict-scope").expect("scope"),
            Deadline::at(MonotonicInstant::from_ticks(1_000)),
            DiscoveryCancellation::new(),
        );
        block_on(prepare_codex(input, probe, services)).expect("preparation succeeds")
    };

    let make_profile = |req: &str| {
        CodexSessionProfileInput::new(
            RequestId::new(req).expect("req"),
            CodexModelSelection::new(
                ModelRouteId::new("route.gpt-5.4").expect("route"),
                ModelRouteRevision::new("rev-1").expect("rev"),
                ModelId::new(DEFAULT_PLANNED_MODEL).expect("model"),
            ),
            WorkingResourceRef::new("workspace.main").expect("workspace"),
            None,
            SessionOptions::default(),
        )
        .with_strict_turn_observation()
    };

    // 0.174.0 fails preparation before any spawn.
    let prepared_old = prepare_for("codex-cli 0.174.0\n");
    let err = prepared_old
        .prepare_read_only_session(make_profile("prep-old"))
        .expect_err("0.174.0 must fail strict turn observation preparation");
    assert_eq!(
        err.diagnostic().safe().code(),
        "swallowtail.codex.preparation.turn_observation_version_unsupported"
    );

    // Unverified newer 0.179.1 also fails preparation.
    let prepared_newer = prepare_for("codex-cli 0.179.1\n");
    let err = prepared_newer
        .prepare_read_only_session(make_profile("prep-newer"))
        .expect_err("unverified 0.179.1 must fail strict turn observation preparation");
    assert_eq!(
        err.diagnostic().safe().code(),
        "swallowtail.codex.preparation.turn_observation_version_unsupported"
    );

    // Exact 0.179.0 succeeds and marks strict_turn_observation() == true.
    let prepared_exact = prepare_for("codex-cli 0.179.0\n");
    let session = prepared_exact
        .prepare_read_only_session(make_profile("prep-exact"))
        .expect("exact 0.179.0 prepares strict turn observation");
    assert!(session.strict_turn_observation());
}

#[test]
fn strict_effective_model_drift_fails_closed_on_open_and_resume_with_clean_teardown() {
    // 1. thread/start returns substituted model.
    let (process, state) =
        ScriptedStrictServer::new(ScriptedStrictState::new("gpt-5.3-codex", Vec::new()));
    let services = host_services(process);
    let err = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-drift-open"),
        services,
    ))
    .err()
    .expect("drifted model on thread/start must fail closed");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.effective_model_drift"
    );
    assert_eq!(
        err.diagnostic().failure_classification().kind(),
        FailureKind::ModelUnavailable
    );
    assert_eq!(state.turn_start_count(), 0);
    assert!(state.forced.load(Ordering::SeqCst));
    assert!(state.waited.load(Ordering::SeqCst));

    // 2. thread/resume omits model field -> also fails closed.
    let plan = plan_for(QUALIFIED_0_179_0);
    let binding = session_resume_binding(&plan, "thread-strict-1");
    let (process, state) = ScriptedStrictServer::new(
        ScriptedStrictState::new(DEFAULT_PLANNED_MODEL, Vec::new())
            .with_thread_resume_response(json!({"thread": {"id": "thread-strict-1"}})),
    );
    let err = block_on(strict_driver().resume_session(
        plan,
        ResumeSessionRequest::new(
            RequestId::new("strict-drift-resume").expect("req"),
            binding,
            working_resource(),
            None,
            app_server_session_agreement(SessionAccessPolicy::read_only()),
        ),
        host_services(process),
    ))
    .err()
    .expect("missing model on thread/resume must fail closed");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.effective_model_drift"
    );
    assert_eq!(state.turn_start_count(), 0);
}

#[test]
fn strict_mid_stream_reroute_fails_without_output_and_preserves_subsequent_reuse() {
    let (process, state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![
            TurnScript::new(
                "turn-rerouted-1",
                vec![
                    json!({
                        "method": "turn/started",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turn": {"id": "turn-rerouted-1", "items": [], "status": "inProgress"}
                        }
                    }),
                    json!({
                        "method": "item/started",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-rerouted-1",
                            "item": {
                                "id": "item-1",
                                "type": "agentMessage",
                                "phase": "final_answer",
                                "text": ""
                            }
                        }
                    }),
                    json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-rerouted-1",
                            "itemId": "item-1",
                            "delta": "early delta"
                        }
                    }),
                    json!({
                        "method": "model/rerouted",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-rerouted-1",
                            "fromModel": DEFAULT_PLANNED_MODEL,
                            "toModel": "gpt-5.3-codex",
                            "reason": "highRiskCyberActivity"
                        }
                    }),
                    json!({
                        "method": "item/agentMessage/delta",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-rerouted-1",
                            "itemId": "item-1",
                            "delta": "post-reroute substituted delta"
                        }
                    }),
                    json!({
                        "method": "item/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-rerouted-1",
                            "completedAtMs": 1,
                            "item": {
                                "id": "item-1",
                                "type": "agentMessage",
                                "phase": "final_answer",
                                "text": "rerouted fallback text"
                            }
                        }
                    }),
                    json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turn": {"id": "turn-rerouted-1", "items": [], "status": "completed"}
                        }
                    }),
                ],
            ),
            TurnScript::new(
                "turn-clean-2",
                vec![
                    json!({
                        "method": "turn/started",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turn": {"id": "turn-clean-2", "items": [], "status": "inProgress"}
                        }
                    }),
                    json!({
                        "method": "item/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-clean-2",
                            "completedAtMs": 2,
                            "item": {
                                "id": "item-2",
                                "type": "agentMessage",
                                "text": "verified clean output"
                            }
                        }
                    }),
                    json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turn": {"id": "turn-clean-2", "items": [], "status": "completed"}
                        }
                    }),
                ],
            ),
        ],
    ));
    let services = host_services(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-mid-reroute"),
        services.clone(),
    ))
    .expect("session opens");

    // Turn 1: mid-stream reroute fails closed with no output and no fallback retry.
    let mut turn1 = block_on(session.start_turn(turn_request("t1", "first"), services.clone()))
        .expect("turn 1 starts");
    let mut events1 = turn1.take_events().expect("events");
    let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal"));
    let TerminalStatus::ProviderFailed(diagnostic) = terminal1.status() else {
        panic!("expected ProviderFailed, got {:?}", terminal1.status());
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.codex.app_server.model_rerouted"
    );
    assert!(terminal1.output().is_none());
    let events1_collected = block_on(async move {
        let mut collected = Vec::new();
        while let Some(event) = events1.next().await {
            collected.push(event.expect("valid"));
        }
        collected
    });
    assert!(
        !events1_collected
            .iter()
            .any(|event| event.kind() == &RuntimeEventKind::OutputAvailable)
    );
    for event in &events1_collected {
        if let Some(content) = event.content() {
            assert!(
                !content.as_str().contains("post-reroute substituted delta")
                    && !content.as_str().contains("rerouted fallback text"),
                "event content leaked rerouted text: {}",
                content.as_str()
            );
        }
        if let RuntimeEventKind::Activity(activity) = event.kind()
            && let Some(content) = activity.content()
        {
            let text = content.content().as_str();
            assert!(
                !text.contains("post-reroute substituted delta")
                    && !text.contains("rerouted fallback text"),
                "activity event leaked rerouted text: {text}"
            );
        }
    }
    assert_eq!(state.turn_start_count(), 1, "no automatic fallback retry");
    assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

    // Turn 2: subsequent clean turn reuses the session normally.
    let mut turn2 = block_on(session.start_turn(turn_request("t2", "second"), services.clone()))
        .expect("turn 2 starts");
    let terminal2 = block_on(turn2.take_terminal_outcome().expect("terminal"));
    assert_eq!(terminal2.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal2.output().map(|content| content.as_str()),
        Some("verified clean output")
    );
    assert_eq!(block_on(turn2.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_unrelated_ids_and_duplicate_or_out_of_order_terminal_fail_closed() {
    // 1. Unrelated turnId on turn/completed fails closed.
    let (process, _state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![TurnScript::new(
            "turn-active-1",
            vec![
                json!({
                    "method": "turn/started",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-active-1", "items": [], "status": "inProgress"}
                    }
                }),
                json!({
                    "method": "item/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turnId": "turn-active-1",
                        "completedAtMs": 1,
                        "item": {"id": "item-1", "type": "agentMessage", "text": "unconfirmed"}
                    }
                }),
                json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-other", "items": [], "status": "completed"}
                    }
                }),
            ],
        )],
    ));
    let services = host_services(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-unrelated-turn"),
        services.clone(),
    ))
    .expect("session opens");
    let mut turn = block_on(session.start_turn(turn_request("t1", "prompt"), services.clone()))
        .expect("turn starts");
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
    let TerminalStatus::RuntimeFailed(diagnostic) = terminal.status() else {
        panic!(
            "unrelated turn/completed must fail as RuntimeFailed, got {:?}",
            terminal.status()
        );
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.codex.app_server.turn_id_mismatch"
    );
    assert!(terminal.output().is_none());
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );

    // 2. Duplicate turn/completed after completion poisons the connection so
    //    subsequent turns cannot run on a desynchronized stream.
    let (process, _) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![TurnScript::new(
            "turn-dup-1",
            vec![
                json!({
                    "method": "turn/started",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-dup-1", "items": [], "status": "inProgress"}
                    }
                }),
                json!({
                    "method": "item/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turnId": "turn-dup-1",
                        "completedAtMs": 1,
                        "item": {"id": "item-1", "type": "agentMessage", "text": "first answer"}
                    }
                }),
                json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-dup-1", "items": [], "status": "completed"}
                    }
                }),
                json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-dup-1", "items": [], "status": "completed"}
                    }
                }),
            ],
        )],
    ));
    let (services, tasks) = track_pump(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-dup-terminal"),
        services.clone(),
    ))
    .expect("session opens");
    let mut turn1 = block_on(session.start_turn(turn_request("t1", "first"), services.clone()))
        .expect("turn 1 starts");
    let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal"));
    assert_eq!(terminal1.status(), &TerminalStatus::Completed);
    assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

    // Wait for the pump to publish the duplicate-terminal diagnostic.
    wait_until(|| tasks.pump_finished.load(Ordering::SeqCst));
    let next_err = block_on(session.start_turn(turn_request("t2", "second"), services.clone()))
        .err()
        .expect("desynchronized connection must refuse subsequent turn");
    assert_eq!(
        next_err.diagnostic().code(),
        "swallowtail.codex.app_server.duplicate_terminal_notification"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_quota_entitlement_retryable_and_missing_terminal_over_transport() {
    // 1. Quota (gatewaySpendLimitExceeded) + retryable notification + entitlement.
    let (process, _state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![
            TurnScript::new(
                "turn-quota",
                vec![
                    json!({
                        "method": "error",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-quota",
                            "willRetry": false,
                            "error": {
                                "message": "private gateway budget detail",
                                "codexErrorInfo": "gatewaySpendLimitExceeded"
                            }
                        }
                    }),
                    json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turn": {"id": "turn-quota", "items": [], "status": "failed"}
                        }
                    }),
                ],
            ),
            TurnScript::new(
                "turn-retryable",
                vec![
                    json!({
                        "method": "error",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-retryable",
                            "willRetry": true,
                            "error": {
                                "message": "transient rate limit",
                                "codexErrorInfo": "rateLimitExceeded"
                            }
                        }
                    }),
                    json!({
                        "method": "item/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-retryable",
                            "completedAtMs": 2,
                            "item": {"id": "item-2", "type": "agentMessage", "text": "after retry"}
                        }
                    }),
                    json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turn": {"id": "turn-retryable", "items": [], "status": "completed"}
                        }
                    }),
                ],
            ),
            TurnScript::new(
                "turn-entitlement",
                vec![json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {
                            "id": "turn-entitlement",
                            "items": [],
                            "status": "failed",
                            "error": {
                                "message": "private entitlement detail",
                                "codexErrorInfo": "policyCapacityUnavailable"
                            }
                        }
                    }
                })],
            ),
            TurnScript::new(
                "turn-missing-terminal",
                vec![json!({
                    "method": "item/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turnId": "turn-missing-terminal",
                        "completedAtMs": 4,
                        "item": {"id": "item-4", "type": "agentMessage", "text": "unconfirmed"}
                    }
                })],
            )
            .disconnect_after(),
        ],
    ));
    let services = host_services(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-classifications"),
        services.clone(),
    ))
    .expect("session opens");

    // Quota turn
    let mut t1 = block_on(session.start_turn(turn_request("t1", "q"), services.clone())).unwrap();
    let out1 = block_on(t1.take_terminal_outcome().unwrap());
    let TerminalStatus::ProviderFailed(diag1) = out1.status() else {
        panic!("expected quota ProviderFailed");
    };
    assert_eq!(diag1.code(), "swallowtail.codex.app_server.quota_exceeded");
    assert_eq!(
        diag1.failure_classification().kind(),
        FailureKind::QuotaExhausted
    );
    assert!(!diag1.message().contains("private gateway budget detail"));
    assert!(out1.output().is_none());
    assert_eq!(block_on(t1.close()), CleanupOutcome::NotApplicable);

    // Retryable turn succeeds
    let mut t2 = block_on(session.start_turn(turn_request("t2", "r"), services.clone())).unwrap();
    let out2 = block_on(t2.take_terminal_outcome().unwrap());
    assert_eq!(out2.status(), &TerminalStatus::Completed);
    assert_eq!(out2.output().map(|c| c.as_str()), Some("after retry"));
    assert_eq!(block_on(t2.close()), CleanupOutcome::NotApplicable);

    // Entitlement turn
    let mut t3 = block_on(session.start_turn(turn_request("t3", "e"), services.clone())).unwrap();
    let out3 = block_on(t3.take_terminal_outcome().unwrap());
    let TerminalStatus::ProviderFailed(diag3) = out3.status() else {
        panic!("expected entitlement ProviderFailed");
    };
    assert_eq!(
        diag3.code(),
        "swallowtail.codex.app_server.entitlement_denied"
    );
    assert_eq!(
        diag3.failure_classification().kind(),
        FailureKind::EntitlementUnavailable
    );
    assert!(!diag3.message().contains("private entitlement detail"));
    assert!(out3.output().is_none());
    assert_eq!(block_on(t3.close()), CleanupOutcome::NotApplicable);

    // Missing terminal turn
    let mut t4 = block_on(session.start_turn(turn_request("t4", "m"), services.clone())).unwrap();
    let out4 = block_on(t4.take_terminal_outcome().unwrap());
    let TerminalStatus::HostFailed(diag4) = out4.status() else {
        panic!("expected missing terminal HostFailed");
    };
    assert_eq!(
        diag4.code(),
        "swallowtail.codex.app_server.missing_terminal_evidence"
    );
    assert!(out4.output().is_none());
    assert_eq!(block_on(t4.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_account_invalidation_while_active_fails_turn_and_blocks_next_turn_without_identifiers() {
    let (process, state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![TurnScript::new(
            "turn-account-invalid",
            vec![
                json!({
                    "method": "item/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turnId": "turn-account-invalid",
                        "completedAtMs": 1,
                        "item": {"id": "item-1", "type": "agentMessage", "text": "stale output"}
                    }
                }),
                json!({
                    "method": "account/updated",
                    "params": {
                        "authMode": "apikey",
                        "planType": "team",
                        "email": "sensitive.user@example.com",
                        "userId": "user_01J_PRIVATE"
                    }
                }),
                json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-account-invalid", "items": [], "status": "completed"}
                    }
                }),
            ],
        )],
    ));
    let services = host_services(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-account-invalidation"),
        services.clone(),
    ))
    .expect("session opens");

    let mut turn1 = block_on(session.start_turn(turn_request("t1", "first"), services.clone()))
        .expect("turn 1 starts");
    let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal"));
    let TerminalStatus::ProviderFailed(diag1) = terminal1.status() else {
        panic!("expected ProviderFailed on account invalidation");
    };
    assert_eq!(
        diag1.code(),
        "swallowtail.codex.app_server.account_invalidated"
    );
    assert!(!diag1.message().contains("sensitive.user@example.com"));
    assert!(!diag1.message().contains("user_01J_PRIVATE"));
    assert!(terminal1.output().is_none());
    assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

    // Subsequent start_turn must fail closed BEFORE sending turn/start.
    let err2 = block_on(session.start_turn(turn_request("t2", "second"), services.clone()))
        .err()
        .expect("next turn must be blocked after account invalidation");
    assert_eq!(
        err2.diagnostic().code(),
        "swallowtail.codex.preflight.account_changed"
    );
    assert!(!err2.diagnostic().message().contains("sensitive.user"));
    assert!(!err2.diagnostic().message().contains("user_01J_PRIVATE"));
    assert_eq!(
        state.turn_start_count(),
        1,
        "blocked second turn must not dispatch turn/start"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_caller_cancellation_and_standard_default_behavior_remain_preserved() {
    // 1. Caller cancellation in strict mode still yields TerminalStatus::Cancelled.
    let (process, _state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![TurnScript::new("turn-cancel", vec![]).hold_open()],
    ));
    let services = host_services(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-cancel"),
        services.clone(),
    ))
    .expect("session opens");
    let mut turn = block_on(session.start_turn(turn_request("t1", "cancel me"), services.clone()))
        .expect("turn starts");
    assert_eq!(
        block_on(turn.cancellation().request()).expect("cancel succeeds"),
        CancellationAcknowledgement::Requested
    );
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
    assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
    assert!(terminal.output().is_none());
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );

    // 2. Default (standard) driver preserves existing behavior even on 0.179.0
    //    when thread/start omits `model`.
    let (process, _state) = ScriptedStrictServer::new(
        ScriptedStrictState::new(DEFAULT_PLANNED_MODEL, vec![TurnScript::new(
            "turn-default",
            vec![
                json!({
                    "method": "item/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turnId": "turn-default",
                        "completedAtMs": 1,
                        "item": {"id": "item-1", "type": "agentMessage", "text": "default answer"}
                    }
                }),
                json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-default", "items": [], "status": "completed"}
                    }
                }),
            ],
        )])
        .with_thread_start_response(json!({"thread": {"id": "thread-strict-1"}})),
    );
    let services = host_services(process);
    let mut session = block_on(standard_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("standard-default"),
        services.clone(),
    ))
    .expect("default driver does not require thread/start.model");
    let mut turn = block_on(session.start_turn(turn_request("t1", "hello"), services.clone()))
        .expect("turn starts");
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal.output().map(|content| content.as_str()),
        Some("default answer")
    );
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_malformed_turn_completed_without_items_fails_closed_over_stdio() {
    let (process, _state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![TurnScript::new(
            "turn-malformed-terminal",
            vec![
                json!({
                    "method": "item/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turnId": "turn-malformed-terminal",
                        "completedAtMs": 1,
                        "item": {"id": "item-1", "type": "agentMessage", "text": "unconfirmed"}
                    }
                }),
                json!({
                    "method": "turn/completed",
                    "params": {
                        "threadId": "thread-strict-1",
                        "turn": {"id": "turn-malformed-terminal", "status": "completed"}
                    }
                }),
            ],
        )],
    ));
    let services = host_services(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-malformed-terminal"),
        services.clone(),
    ))
    .expect("session opens");
    let mut turn = block_on(session.start_turn(turn_request("t1", "prompt"), services.clone()))
        .expect("turn starts");
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
    let TerminalStatus::RuntimeFailed(diagnostic) = terminal.status() else {
        panic!(
            "malformed turn/completed must fail as RuntimeFailed, got {:?}",
            terminal.status()
        );
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.codex.app_server.malformed_notification"
    );
    assert!(terminal.output().is_none());
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_non_default_reasoning_effort_opens_and_applies_on_turn_start() {
    let (process, state) = ScriptedStrictServer::new(
        ScriptedStrictState::new(
            DEFAULT_PLANNED_MODEL,
            vec![TurnScript::new(
                "turn-effort-high",
                vec![
                    json!({
                        "method": "item/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turnId": "turn-effort-high",
                            "completedAtMs": 1,
                            "item": {"id": "item-1", "type": "agentMessage", "text": "high effort answer"}
                        }
                    }),
                    json!({
                        "method": "turn/completed",
                        "params": {
                            "threadId": "thread-strict-1",
                            "turn": {"id": "turn-effort-high", "items": [], "status": "completed"}
                        }
                    }),
                ],
            )],
        )
        .with_thread_start_response(json!({
            "thread": {"id": "thread-strict-1"},
            "model": DEFAULT_PLANNED_MODEL,
            "modelProvider": "openai",
            "reasoningEffort": "medium"
        })),
    );
    let plan = app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        QUALIFIED_0_179_0,
        [CapabilityRequirement::new(
            Capability::ReasoningSelection,
            [CapabilityConstraint::reasoning_mode(
                ReasoningMode::new("high").expect("high"),
            )],
        )],
        [],
    );
    let services = host_services(process);
    let mut session = block_on(
        strict_driver().open_session(
            plan,
            open_request("strict-effort-high").with_options(
                SessionOptions::default()
                    .with_reasoning_mode(ReasoningMode::new("high").expect("high")),
            ),
            services.clone(),
        ),
    )
    .expect("strict session opens when thread default effort differs from per-turn effort");

    let mut turn = block_on(session.start_turn(turn_request("t1", "deep work"), services.clone()))
        .expect("turn starts");
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal.output().map(|content| content.as_str()),
        Some("high effort answer")
    );

    let messages = state.messages();
    let thread_start = messages
        .iter()
        .find(|msg| msg.get("method").and_then(Value::as_str) == Some("thread/start"))
        .expect("thread/start recorded");
    assert!(
        thread_start["params"].get("effort").is_none()
            && thread_start["params"].get("reasoningEffort").is_none(),
        "thread/start does not send per-turn effort"
    );
    let turn_start = messages
        .iter()
        .find(|msg| msg.get("method").and_then(Value::as_str) == Some("turn/start"))
        .expect("turn/start recorded");
    assert_eq!(turn_start["params"]["effort"], json!("high"));

    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_idle_account_invalidation_before_turn_dispatch_blocks_turn_start() {
    let (process, state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![TurnScript::new("turn-should-never-run", vec![])],
    ));
    let services = host_services(process);
    let mut session = block_on(strict_driver().open_session(
        plan_for(QUALIFIED_0_179_0),
        open_request("strict-idle-account-invalid"),
        services.clone(),
    ))
    .expect("session opens");

    // Push account/updated while idle before start_turn runs.
    let update = state.push_tracked(json!({
        "method": "account/updated",
        "params": {
            "authMode": "apikey",
            "planType": "team",
            "email": "idle.leak@example.com"
        }
    }));
    state.wait_until_processed(update);

    let err = block_on(session.start_turn(turn_request("t1", "prompt"), services.clone()))
        .err()
        .expect("account invalidation observed before dispatch must block turn/start");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.preflight.account_changed"
    );
    assert!(!err.diagnostic().message().contains("idle.leak@example.com"));
    assert_eq!(state.turn_start_count(), 0);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_delayed_terminal_after_deadline_keeps_session_reusable_and_unowned_terminal_fails() {
    // 1. Delayed turn/completed arriving AFTER deadline local resolution is
    //    accepted as the expected cleanup receipt, leaving the session reusable.
    let (process, state) = ScriptedStrictServer::new(
        ScriptedStrictState::new(
            DEFAULT_PLANNED_MODEL,
            vec![
                TurnScript::new("turn-deadline-1", vec![]).hold_open(),
                TurnScript::new(
                    "turn-after-deadline-2",
                    vec![
                        json!({
                            "method": "item/completed",
                            "params": {
                                "threadId": "thread-strict-1",
                                "turnId": "turn-after-deadline-2",
                                "completedAtMs": 2,
                                "item": {"id": "item-2", "type": "agentMessage", "text": "reused ok"}
                            }
                        }),
                        json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "thread-strict-1",
                                "turn": {"id": "turn-after-deadline-2", "items": [], "status": "completed"}
                            }
                        }),
                    ],
                ),
            ],
        )
        .with_delayed_interrupt_completion(),
    );
    let clock = Arc::new(swallowtail_testkit::FakeClock::at(0));
    let plan = app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        QUALIFIED_0_179_0,
        [],
        [HostServiceKind::Time],
    );
    let (services, tasks) = track_pump(process);
    let services = services.with_time(Arc::clone(&clock) as Arc<dyn TimeService>);
    let mut session = block_on(strict_driver().open_session(
        plan,
        open_request("strict-delayed-deadline"),
        services.clone(),
    ))
    .expect("session opens");

    let mut turn1 = block_on(session.start_turn(
        turn_request("t1", "slow").with_deadline(Deadline::at(MonotonicInstant::from_ticks(50))),
        services.clone(),
    ))
    .expect("turn 1 starts");
    clock.advance_to(50);
    let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal 1"));
    assert_eq!(terminal1.status(), &TerminalStatus::TimedOut);
    assert!(terminal1.output().is_none());
    assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

    // Deliver the delayed provider turn/completed(interrupted) after local cleanup.
    let receipt = state.push_tracked(json!({
        "method": "turn/completed",
        "params": {
            "threadId": "thread-strict-1",
            "turn": {"id": "turn-deadline-1", "items": [], "status": "interrupted"}
        }
    }));
    state.wait_until_processed(receipt);

    // Turn 2 succeeds on the same session!
    let mut turn2 = block_on(session.start_turn(turn_request("t2", "next"), services.clone()))
        .expect("session remains reusable after delayed cleanup receipt");
    let terminal2 = block_on(turn2.take_terminal_outcome().expect("terminal 2"));
    assert_eq!(terminal2.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal2.output().map(|content| content.as_str()),
        Some("reused ok")
    );
    assert_eq!(block_on(turn2.close()), CleanupOutcome::NotApplicable);

    // 2. Now deliver an unowned turn/completed while idle -> fails closed with
    //    unexpected_terminal_notification on the next start_turn.
    state.push(json!({
        "method": "turn/completed",
        "params": {
            "threadId": "thread-strict-1",
            "turn": {"id": "turn-never-owned", "items": [], "status": "completed"}
        }
    }));
    wait_until(|| tasks.pump_finished.load(Ordering::SeqCst));
    let err3 = block_on(session.start_turn(turn_request("t3", "after unowned"), services.clone()))
        .err()
        .expect("unowned idle turn/completed must poison strict session");
    assert_eq!(
        err3.diagnostic().code(),
        "swallowtail.codex.app_server.unexpected_terminal_notification"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_overlapping_delayed_interruption_receipt_stays_isolated_from_next_turn() {
    // 1. Turn 1 times out locally; Turn 2 starts and receives turn/started;
    //    THEN Turn 1's delayed turn/completed(interrupted) arrives while Turn 2
    //    is active. Turn 2 must NOT fail with turn_id_mismatch and must finish
    //    with its own verified output.
    let (process, state) = ScriptedStrictServer::new(
        ScriptedStrictState::new(
            DEFAULT_PLANNED_MODEL,
            vec![
                TurnScript::new("turn-overlap-1", vec![]).hold_open(),
                TurnScript::new(
                    "turn-overlap-2",
                    vec![
                        json!({
                            "method": "turn/started",
                            "params": {
                                "threadId": "thread-strict-1",
                                "turn": {"id": "turn-overlap-2", "items": [], "status": "inProgress"}
                            }
                        }),
                        // Delayed cleanup receipt for turn 1 arrives AFTER turn 2 started.
                        json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "thread-strict-1",
                                "turn": {"id": "turn-overlap-1", "items": [], "status": "interrupted"}
                            }
                        }),
                        json!({
                            "method": "item/completed",
                            "params": {
                                "threadId": "thread-strict-1",
                                "turnId": "turn-overlap-2",
                                "completedAtMs": 2,
                                "item": {"id": "item-2", "type": "agentMessage", "text": "turn 2 verified"}
                            }
                        }),
                        json!({
                            "method": "turn/completed",
                            "params": {
                                "threadId": "thread-strict-1",
                                "turn": {"id": "turn-overlap-2", "items": [], "status": "completed"}
                            }
                        }),
                    ],
                ),
                TurnScript::new("turn-malformed-receipt-3", vec![]).hold_open(),
            ],
        )
        .with_delayed_interrupt_completion(),
    );
    let clock = Arc::new(swallowtail_testkit::FakeClock::at(0));
    let plan = app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        QUALIFIED_0_179_0,
        [],
        [HostServiceKind::Time],
    );
    let (services, tasks) = track_pump(process);
    let services = services.with_time(Arc::clone(&clock) as Arc<dyn TimeService>);
    let mut session = block_on(strict_driver().open_session(
        plan,
        open_request("strict-overlapping-receipt"),
        services.clone(),
    ))
    .expect("session opens");

    let mut turn1 = block_on(session.start_turn(
        turn_request("t1", "first").with_deadline(Deadline::at(MonotonicInstant::from_ticks(50))),
        services.clone(),
    ))
    .expect("turn 1 starts");
    clock.advance_to(50);
    let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal 1"));
    assert_eq!(terminal1.status(), &TerminalStatus::TimedOut);
    assert!(terminal1.output().is_none());
    assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

    // Start Turn 2 BEFORE Turn 1's delayed receipt arrives on the wire.
    let mut turn2 = block_on(session.start_turn(turn_request("t2", "second"), services.clone()))
        .expect("turn 2 starts");
    let terminal2 = block_on(turn2.take_terminal_outcome().expect("terminal 2"));
    assert_eq!(terminal2.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal2.output().map(|content| content.as_str()),
        Some("turn 2 verified")
    );
    assert_eq!(block_on(turn2.close()), CleanupOutcome::NotApplicable);

    // 2. A malformed delayed cleanup receipt (missing required `items` array)
    //    must fail closed rather than silently consuming the retained entry.
    let mut turn3 = block_on(session.start_turn(
        turn_request("t3", "third").with_deadline(Deadline::at(MonotonicInstant::from_ticks(100))),
        services.clone(),
    ))
    .expect("turn 3 starts");
    clock.advance_to(100);
    let terminal3 = block_on(turn3.take_terminal_outcome().expect("terminal 3"));
    assert_eq!(terminal3.status(), &TerminalStatus::TimedOut);
    assert_eq!(block_on(turn3.close()), CleanupOutcome::NotApplicable);

    state.push(json!({
        "method": "turn/completed",
        "params": {
            "threadId": "thread-strict-1",
            "turn": {"id": "turn-malformed-receipt-3", "status": "interrupted"}
        }
    }));
    wait_until(|| tasks.pump_finished.load(Ordering::SeqCst));
    let err4 = block_on(session.start_turn(turn_request("t4", "fourth"), services.clone()))
        .err()
        .expect("malformed delayed receipt must fail closed");
    assert_eq!(
        err4.diagnostic().code(),
        "swallowtail.codex.app_server.malformed_notification"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_account_invalidation_during_registered_tool_admission_blocks_turn_start() {
    use crate::support::registered::{
        RouteDispatcher, registered_binding, registered_options, registered_services, text_result,
    };
    use swallowtail_runtime::{
        RegisteredToolBridgeHostService, RegisteredToolBridgeLease, RegisteredToolCleanupCause,
        RegisteredToolCompletionState, RegisteredToolOpenRequest,
    };
    use swallowtail_testkit::ScriptedAdmissionPort;

    struct PausingBridge {
        inner: Arc<dyn RegisteredToolBridgeHostService>,
        entered_open: Arc<AtomicBool>,
        release_open: Arc<AtomicBool>,
    }

    impl RegisteredToolBridgeHostService for PausingBridge {
        fn open(
            &self,
            request: RegisteredToolOpenRequest,
        ) -> BoxFuture<'_, Result<RegisteredToolBridgeLease, RuntimeFailure>> {
            Box::pin(async move {
                self.entered_open.store(true, Ordering::SeqCst);
                while !self.release_open.load(Ordering::SeqCst) {
                    thread::sleep(std::time::Duration::from_millis(2));
                }
                self.inner.open(request).await
            })
        }

        fn completion_gate(
            &self,
            lease: &RegisteredToolBridgeLease,
        ) -> BoxFuture<'_, Result<RegisteredToolCompletionState, RuntimeFailure>> {
            self.inner.completion_gate(lease)
        }

        fn close(
            &self,
            lease: RegisteredToolBridgeLease,
            cause: RegisteredToolCleanupCause,
        ) -> BoxFuture<'_, Result<CleanupOutcome, RuntimeFailure>> {
            self.inner.close(lease, cause)
        }
    }

    let admission = Arc::new(ScriptedAdmissionPort::current());
    let binding = registered_binding(&admission);
    let (process, state) = ScriptedStrictServer::new(ScriptedStrictState::new(
        DEFAULT_PLANNED_MODEL,
        vec![TurnScript::new("turn-should-never-start", vec![])],
    ));
    let dispatcher = RouteDispatcher::new(|call| Ok(text_result(call, "ok")));
    let (base_services, _local) = registered_services(process, dispatcher);
    let entered_open = Arc::new(AtomicBool::new(false));
    let release_open = Arc::new(AtomicBool::new(false));
    let pausing_bridge: Arc<dyn RegisteredToolBridgeHostService> = Arc::new(PausingBridge {
        inner: base_services
            .registered_tool_bridge()
            .expect("registered tool bridge present")
            .clone(),
        entered_open: Arc::clone(&entered_open),
        release_open: Arc::clone(&release_open),
    });
    let services = base_services.with_registered_tool_bridge(pausing_bridge);
    let plan = app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        QUALIFIED_0_179_0,
        [CapabilityRequirement::new(
            Capability::ToolCalls,
            [
                CapabilityConstraint::ToolMaximumCount(4),
                CapabilityConstraint::ToolMaximumSchemaBytes(4096),
                CapabilityConstraint::tool_schema_dialect("json-schema-2020-12")
                    .expect("dialect is valid"),
            ],
        )],
        [],
    );
    let driver = strict_driver().with_registered_tools(binding.clone());
    let mut session = block_on(
        driver.open_session(
            plan,
            open_request("strict-mid-admission-invalidation")
                .with_options(registered_options(&binding)),
            services.clone(),
        ),
    )
    .expect("registered strict session opens");

    // Start the turn on a background thread so it passes the early account
    // guard and pauses deterministically inside registered.open_turn().await
    // BEFORE install_active_turn_guarded.
    let start_services = services.clone();
    let handle = thread::spawn(move || {
        let result = block_on(session.start_turn(
            turn_request("t1", "prompt during admission"),
            start_services,
        ));
        (session, result)
    });

    wait_until(|| entered_open.load(Ordering::SeqCst));

    // Deliver account/updated while start_turn is paused mid-admission and wait
    // until the pump calls read_output() again, proving it finished dispatching
    // the account/updated frame.
    let update = state.push_tracked(json!({
        "method": "account/updated",
        "params": {
            "authMode": "apikey",
            "planType": "team",
            "email": "mid.admission@example.com"
        }
    }));
    state.wait_until_processed(update);

    release_open.store(true, Ordering::SeqCst);
    let (session, result) = handle.join().expect("start_turn thread joins");
    let err = result.err().expect(
        "guarded active-turn installation must reject turn after mid-admission account/updated",
    );
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.preflight.account_changed"
    );
    assert!(
        !err.diagnostic()
            .message()
            .contains("mid.admission@example.com")
    );
    assert_eq!(
        state.turn_start_count(),
        0,
        "mid-admission invalidation must prevent turn/start dispatch"
    );
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn strict_invalid_or_nonterminal_status_on_cleanup_receipt_fails_without_consuming_history() {
    for bad_status in ["unknownFixtureStatus", "inProgress"] {
        let (process, state) = ScriptedStrictServer::new(
            ScriptedStrictState::new(
                DEFAULT_PLANNED_MODEL,
                vec![TurnScript::new("turn-bad-status-1", vec![]).hold_open()],
            )
            .with_delayed_interrupt_completion(),
        );
        let clock = Arc::new(swallowtail_testkit::FakeClock::at(0));
        let plan = app_server_plan_for_version(
            DriverRole::InteractiveSession,
            ExecutionHostId::new("host.local").expect("host id"),
            ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
            InstanceTargetRef::new("codex-app-server-executable").expect("target"),
            QUALIFIED_0_179_0,
            [],
            [HostServiceKind::Time],
        );
        let (services, tasks) = track_pump(process);
        let services = services.with_time(Arc::clone(&clock) as Arc<dyn TimeService>);
        let mut session = block_on(strict_driver().open_session(
            plan,
            open_request("strict-bad-receipt-status"),
            services.clone(),
        ))
        .expect("session opens");

        let mut turn1 = block_on(
            session.start_turn(
                turn_request("t1", "first")
                    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(50))),
                services.clone(),
            ),
        )
        .expect("turn 1 starts");
        clock.advance_to(50);
        let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal 1"));
        assert_eq!(terminal1.status(), &TerminalStatus::TimedOut);
        assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

        // Send a turn/completed with invalid or non-terminal status followed by
        // the real interrupted receipt: the first frame must fail closed as
        // malformed_notification (never consuming history or turning the real
        // receipt into duplicate_terminal_notification).
        state.push(json!({
            "method": "turn/completed",
            "params": {
                "threadId": "thread-strict-1",
                "turn": {"id": "turn-bad-status-1", "items": [], "status": bad_status}
            }
        }));
        state.push(json!({
            "method": "turn/completed",
            "params": {
                "threadId": "thread-strict-1",
                "turn": {"id": "turn-bad-status-1", "items": [], "status": "interrupted"}
            }
        }));
        wait_until(|| tasks.pump_finished.load(Ordering::SeqCst));
        let err = block_on(session.start_turn(turn_request("t2", "second"), services.clone()))
            .err()
            .expect("invalid or non-terminal receipt status must fail closed");
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.codex.app_server.malformed_notification",
            "bad_status={bad_status}"
        );
        assert_eq!(
            block_on(close_session(session, services)),
            CleanupOutcome::Clean
        );
    }
}
