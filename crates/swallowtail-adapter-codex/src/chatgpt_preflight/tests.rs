//! Unit tests for internal trusted session/resume preflight gating,
//! pump-level `account/updated` invalidation, and client-side resume drift.

use super::evaluate::{verify_effective_thread_binding, verify_resume_drift};
use super::wire::WireThreadEffectiveResponse;
use super::{
    CodexAccountFingerprint, CodexAccountPlan, CodexChatgptPreflightOutcome,
    CodexChatgptPreflightRequest, CodexPreflightBlocker, CodexPreflightRefusal,
    SessionPreflightContext, TrustedChatgptGate, enforce_session_preflight_gate,
};
use crate::CodexAppServerDriver;
use crate::app_server::InitBound;
use crate::preflight_fixture::{app_server_plan_for_version, bounded_workspace_plan_for};
use crate::process_close::AppServerTask;
use crate::rpc::RpcConnection;
use crate::session::CodexSessionHandle;
use crate::session_access::{CodexSessionAccess, codex_bounded_workspace_access_policy};
use crate::session_input::CodexSessionInput;
use futures_executor::block_on;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use swallowtail_core::{
    Capability, CapabilityRequirement, ConfiguredInstanceId, DriverRole, ExecutionHostId,
    InstanceTargetRef, ReasoningMode, SessionRef,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, Deadline, EnvironmentRef, HostServices, InteractiveSessionDriver,
    InteractiveSessionHandle, MonotonicInstant, OpenSessionRequest, OperationContent, ProcessExit,
    ProcessHandle, ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream, ProcessRequest,
    ProcessService, RequestId, ResumeSessionRequest, RuntimeFailure, RuntimeSessionId,
    RuntimeTurnId, ScopeId, SessionOptions, SessionResumeBinding, TurnRequest, WorkingResourceRef,
};
use swallowtail_testkit::{
    FakeClock, FakeTaskService, RecordingHostServices, RecordingOutcome, ScriptedProcess,
};

struct GateServerState {
    messages: Mutex<Vec<Value>>,
    output: Mutex<VecDeque<ProcessOutputChunk>>,
    input: Mutex<Vec<u8>>,
    closed: AtomicBool,
    forced: AtomicBool,
    waited: AtomicBool,
    config: Value,
    auth_status: Value,
    account: Value,
    listed_model: String,
}

impl GateServerState {
    fn new(listed_model: &str) -> Self {
        Self {
            messages: Mutex::new(Vec::new()),
            output: Mutex::new(VecDeque::new()),
            input: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            forced: AtomicBool::new(false),
            waited: AtomicBool::new(false),
            config: json!({
                "config": {
                    "model_provider": "openai",
                    "chatgpt_base_url": "https://chatgpt.com/backend-api/",
                    "forced_login_method": "chatgpt",
                    "forced_chatgpt_workspace_id": "fixture-workspace-a",
                },
                "origins": {}
            }),
            auth_status: json!({
                "authMethod": "chatgpt",
                "authToken": Value::Null,
                "requiresOpenaiAuth": true
            }),
            account: json!({
                "account": { "type": "chatgpt", "planType": "team" },
                "userId": "fixture-user-a",
                "requiresOpenaiAuth": true,
                "workspaceRouting": {
                    "chatgptAccountId": "fixture-workspace-a",
                    "backendOrigin": "https://chatgpt.com",
                    "accountRoutingOverride": "NO_CONSTRAINT"
                }
            }),
            listed_model: listed_model.to_owned(),
        }
    }

    fn methods(&self) -> Vec<String> {
        self.messages
            .lock()
            .expect("lock")
            .iter()
            .filter_map(|m| m.get("method")?.as_str().map(str::to_owned))
            .collect()
    }

    fn push_json(&self, value: &Value) {
        let mut bytes = serde_json::to_vec(value).expect("json");
        bytes.push(b'\n');
        self.output
            .lock()
            .expect("lock")
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
    }
}

struct GateServer(Arc<GateServerState>);

impl ProcessService for GateServer {
    fn start(
        &self,
        _scope: ScopeId,
        _request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        let state = Arc::clone(&self.0);
        Box::pin(async move { Ok(Box::new(GateHandle(state)) as Box<dyn ProcessHandle>) })
    }
}

struct GateHandle(Arc<GateServerState>);

impl ProcessHandle for GateHandle {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let mut buf = self.0.input.lock().expect("lock");
        buf.extend_from_slice(chunk.bytes());
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let msg: Value = serde_json::from_slice(&line).expect("json");
            let method = msg
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let id = msg.get("id").cloned();
            let Some(id) = id else {
                self.0.messages.lock().expect("lock").push(msg);
                continue;
            };
            let result = match method.as_str() {
                "initialize" => json!({ "userAgent": "codex/0.179.0" }),
                "config/read" => {
                    assert_eq!(msg["params"]["includeLayers"], false);
                    self.0.config.clone()
                }
                "getAuthStatus" => {
                    assert_eq!(
                        msg["params"],
                        json!({ "includeToken": false, "refreshToken": false })
                    );
                    self.0.auth_status.clone()
                }
                "account/read" => {
                    assert_eq!(msg["params"], json!({ "refreshToken": false }));
                    self.0.account.clone()
                }
                "model/list" => json!({
                    "data": [{
                        "id": self.0.listed_model,
                        "model": self.0.listed_model,
                        "displayName": "Codex Model",
                        "description": "desc",
                        "isDefault": true,
                        "hidden": false,
                        "defaultReasoningEffort": "medium",
                        "supportedReasoningEfforts": [
                            { "reasoningEffort": "medium", "description": "m" },
                            { "reasoningEffort": "high", "description": "h" }
                        ]
                    }],
                    "nextCursor": Value::Null
                }),
                // Record any newly introduced request and return a rejection so the
                // calling test can assert the full transcript without hanging.
                _ => {
                    self.0.messages.lock().expect("lock").push(msg);
                    self.0.push_json(&json!({
                        "id": id, "error": { "code": -32601, "message": "unexpected method" }
                    }));
                    continue;
                }
            };
            self.0.messages.lock().expect("lock").push(msg);
            self.0.push_json(&json!({ "id": id, "result": result }));
        }
        Box::pin(async { Ok(()) })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.0.closed.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        let state = Arc::clone(&self.0);
        Box::pin(async move {
            loop {
                if let Some(chunk) = state.output.lock().expect("lock").pop_front() {
                    return Ok(Some(chunk));
                }
                if state.closed.load(Ordering::SeqCst) || state.forced.load(Ordering::SeqCst) {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.0.closed.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.0.forced.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        let state = Arc::clone(&self.0);
        Box::pin(async move {
            state.waited.store(true, Ordering::SeqCst);
            Ok(ProcessExit::new(true, Some(0)))
        })
    }
}

fn bounded_plan_0_179_0() -> swallowtail_core::PreflightPlan {
    bounded_workspace_plan_for(
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
    )
}

const PREFLIGHT_METHODS: &[&str] = &[
    "initialize",
    "initialized",
    "config/read",
    "getAuthStatus",
    "account/read",
    "model/list",
];

fn gate_plan(
    capabilities: impl IntoIterator<Item = CapabilityRequirement>,
) -> swallowtail_core::PreflightPlan {
    app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        "0.179.0",
        capabilities,
        [],
    )
}

fn gate_services(
    plan: &swallowtail_core::PreflightPlan,
    state: &Arc<GateServerState>,
) -> HostServices {
    HostServices::new(plan.execution_host_id().clone())
        .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
        .with_time(Arc::new(FakeClock::at(10)))
        .with_process(Arc::new(GateServer(Arc::clone(state))))
}

fn pinned_account() -> CodexAccountFingerprint {
    CodexAccountFingerprint::derive("fixture-user-a", Some("fixture-workspace-a"))
}

#[test]
fn matching_login_constraints_leave_plan_evidence_unverified_and_block_open() {
    let plan = gate_plan([]);
    let model = plan.model_id().expect("plan binds model").clone();
    let driver = CodexAppServerDriver::new(EnvironmentRef::new("codex.env").expect("env"));
    let effort = ReasoningMode::new("high").expect("effort");
    let pinned = pinned_account();

    // Read the plan anew from each peer. The same identity can have a different plan.
    for (wire_plan, expected_plan) in [
        ("team", CodexAccountPlan::Team),
        ("enterprise", CodexAccountPlan::Enterprise),
    ] {
        let mut state = GateServerState::new(model.as_str());
        state.account["account"]["planType"] = json!(wire_plan);
        let state = Arc::new(state);
        let request = CodexChatgptPreflightRequest::new(
            RequestId::new("plan-evidence").expect("id"),
            model.clone(),
        )
        .with_pinned_account(pinned.clone())
        .with_reasoning_effort(effort.clone());
        let outcome = block_on(driver.run_chatgpt_model_preflight(
            &plan,
            &request,
            &gate_services(&plan, &state),
        ))
        .expect("preflight completes");
        let CodexChatgptPreflightOutcome::Unverified {
            evidence,
            blocker: CodexPreflightBlocker::UnverifiedAuthIdentityContinuity,
            cleanup: CleanupOutcome::Clean,
        } = outcome
        else {
            panic!("expected clean, unverified plan evidence, got {outcome:?}");
        };
        assert_eq!(evidence.plan(), expected_plan);
        assert_eq!(evidence.fingerprint(), &pinned);
        assert!(!evidence.catalog().proves_entitlement_or_execution());
        assert!(state.waited.load(Ordering::SeqCst));
        assert_eq!(state.methods(), PREFLIGHT_METHODS);
    }

    let driver =
        driver.with_trusted_chatgpt_gate(TrustedChatgptGate::new(Some(pinned), Some(effort)));
    let state = Arc::new(GateServerState::new(model.as_str()));
    let services = gate_services(&plan, &state);
    let request = OpenSessionRequest::from_plan(
        &plan,
        RequestId::new("gated-open-mp06").expect("id"),
        WorkingResourceRef::new("workspace.main").expect("ws"),
        None,
    )
    .expect("open request");
    let err = block_on(driver.open_session(plan, request, services))
        .err()
        .expect("MP-06 must fail closed without thread/start");
    assert_eq!(
        err.diagnostic().code(),
        CodexPreflightBlocker::UnverifiedAuthIdentityContinuity.diagnostic_code()
    );
    assert_eq!(err.cleanup(), Some(&CleanupOutcome::Clean));
    assert!(state.waited.load(Ordering::SeqCst));
    assert_eq!(state.methods(), PREFLIGHT_METHODS);
}

#[test]
fn login_constraints_cannot_substitute_for_auth_person_workspace_or_provider_on_resume() {
    let plan = gate_plan([CapabilityRequirement::new(Capability::Resume, [])]);
    let model = plan.model_id().expect("plan binds model");
    let gate = TrustedChatgptGate::new(Some(pinned_account()), None);
    let driver = CodexAppServerDriver::new(EnvironmentRef::new("codex.env").expect("env"))
        .with_trusted_chatgpt_gate(gate);

    let mut other_user = GateServerState::new(model.as_str());
    other_user.account["userId"] = json!("fixture-user-b");
    let mut missing_user = GateServerState::new(model.as_str());
    missing_user.account["userId"] = Value::Null;
    let mut other_workspace = GateServerState::new(model.as_str());
    other_workspace.config["config"]["forced_chatgpt_workspace_id"] = json!("fixture-workspace-b");
    other_workspace.account["workspaceRouting"]["chatgptAccountId"] = json!("fixture-workspace-b");
    let mut external_auth = GateServerState::new(model.as_str());
    external_auth.auth_status["authMethod"] = json!("chatgptAuthTokens");
    let mut other_provider = GateServerState::new(model.as_str());
    other_provider.config["config"]["model_provider"] = json!("azure");

    for (case, state, expected) in [
        (
            "another person in the forced workspace",
            other_user,
            "account_mismatch",
        ),
        (
            "workspace without a person",
            missing_user,
            "missing_account_identity",
        ),
        (
            "same person after workspace change",
            other_workspace,
            "account_mismatch",
        ),
        (
            "external ChatGPT mode",
            external_auth,
            "external_token_auth",
        ),
        ("different provider", other_provider, "non_openai_provider"),
    ] {
        let state = Arc::new(state);
        let resource = WorkingResourceRef::new("workspace.main").expect("ws");
        let binding = SessionResumeBinding::new(
            &plan,
            SessionRef::new("thr-pinned").expect("ref"),
            resource.clone(),
            plan.requirements()
                .session_access_policy()
                .expect("policy")
                .clone(),
        );
        let request = ResumeSessionRequest::from_plan(
            &plan,
            RequestId::new("gated-resume").expect("id"),
            binding,
            resource,
            None,
        )
        .expect("resume request");
        let err =
            block_on(driver.resume_session(plan.clone(), request, gate_services(&plan, &state)))
                .err()
                .unwrap_or_else(|| panic!("{case} must fail closed"));
        assert_eq!(
            err.diagnostic().code(),
            format!("swallowtail.codex.preflight.{expected}"),
            "{case}"
        );
        assert_eq!(err.cleanup(), Some(&CleanupOutcome::Clean), "{case}");
        assert!(state.waited.load(Ordering::SeqCst), "{case}");
        assert_eq!(state.methods(), &PREFLIGHT_METHODS[..5], "{case}");
    }
}

#[test]
fn gated_deadline_without_time_service_closes_and_joins_initialized_connection() {
    block_on(async {
        let plan = gate_plan([]);
        let model = plan.model_id().expect("plan binds model");
        let state = Arc::new(GateServerState::new(model.as_str()));
        let tasks = Arc::new(FakeTaskService::threaded());
        let services = HostServices::new(plan.execution_host_id().clone())
            .with_task(Arc::clone(&tasks) as _)
            .with_process(Arc::new(GateServer(Arc::clone(&state))));
        let driver = CodexAppServerDriver::new(EnvironmentRef::new("codex.env").expect("env"));
        let (connection, task) = driver
            .start_connection(
                &plan,
                driver.validate_plan(&plan).expect("valid plan"),
                ScopeId::new("gate-without-time").expect("scope"),
                None,
                &services,
                InitBound {
                    experimental_api: true,
                    cancellation: None,
                    deadline: None,
                    timed_out: ("fixture.initialize_timed_out", "initialize timed out"),
                },
            )
            .await
            .expect("fake connection initializes");

        // Public session entry points reject session deadlines, so exercise the
        // defensive cleanup branch directly with an already initialized connection.
        let result = enforce_session_preflight_gate(
            &TrustedChatgptGate::new(None, None),
            SessionPreflightContext {
                request_id: &RequestId::new("gate-without-time").expect("id"),
                model,
                cwd: None,
                cancellation: None,
                deadline: Some(Deadline::at(MonotonicInstant::from_ticks(20))),
            },
            &connection,
            task,
            &services,
        )
        .await;
        let err = result.err().expect("deadline requires a time service");
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.codex.app_server.time_service_missing"
        );
        assert_eq!(err.cleanup(), Some(&CleanupOutcome::Clean));
        assert!(state.closed.load(Ordering::SeqCst));
        assert!(state.waited.load(Ordering::SeqCst));
        assert_eq!(tasks.joined_count(), 1);
        assert_eq!(state.methods(), ["initialize", "initialized"]);
    });
}

#[test]
fn pump_account_updated_and_decode_failure_block_next_start_turn() {
    block_on(async {
        let plan = bounded_plan_0_179_0();
        let recording = RecordingHostServices::for_host(
            plan.execution_host_id().clone(),
            RecordingOutcome::Succeed,
        );
        let process = Arc::new(ScriptedProcess::new());
        let services = HostServices::new(plan.execution_host_id().clone())
            .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
            .with_working_resource(recording.services().working_resource().expect("ws").clone());
        let scope = ScopeId::new("codex-turn-guard-test").expect("scope");
        let resource = WorkingResourceRef::new("workspace.main").expect("ws");
        let access = CodexSessionAccess::prepare(
            &plan,
            &codex_bounded_workspace_access_policy(),
            &resource,
            scope.clone(),
            &services,
        )
        .await
        .expect("access prepares");
        let connection = RpcConnection::new(
            Arc::clone(&process) as Arc<dyn ProcessHandle>,
            services.clone(),
        );
        let baseline = connection.account_update_snapshot();
        let task = AppServerTask::spawn(
            services.task().expect("task").clone(),
            scope,
            Box::pin(async {}),
        )
        .expect("task spawns");
        let input = CodexSessionInput::for_open(&plan, &SessionOptions::default(), &services)
            .expect("input prepares");
        let runtime = input.into_runtime(
            false,
            access.turn_sandbox_policy(),
            access.provider_requests(),
        );
        let binding = SessionResumeBinding::new(
            &plan,
            SessionRef::new("thr-guard").expect("ref"),
            resource,
            access.policy().clone(),
        );
        let mut handle = CodexSessionHandle::new(
            RequestId::new("req-guard").expect("id"),
            RuntimeSessionId::new("codex:guard").expect("session id"),
            binding,
            Arc::clone(&connection),
            task,
            runtime,
            access,
        )
        .with_account_guard(baseline);

        // Deliver same-owner workspaceRoutingReady through the real RPC pump:
        // distinguished from hard switch as reverify_required.
        let routing_ready = serde_json::to_vec(&json!({
            "method": "account/updated",
            "params": {
                "authMode": "chatgpt",
                "planType": "team",
                "reason": "workspaceRoutingReady"
            }
        }))
        .expect("json");
        connection
            .dispatch(&routing_ready)
            .await
            .expect("dispatch ok");

        let turn_req0 = TurnRequest::new(
            RuntimeTurnId::new("turn-blocked-reverify").expect("turn id"),
            OperationContent::new("Must reverify before turn/start").expect("content"),
        );
        let err0 = handle
            .start_turn(turn_req0, services.clone())
            .await
            .err()
            .expect("workspaceRoutingReady requires re-verification before turn/start");
        assert_eq!(
            err0.diagnostic().code(),
            "swallowtail.codex.preflight.reverify_required"
        );
        assert!(process.written_stdin().is_empty());

        // Deliver an account/updated switch through the real RPC pump dispatch.
        let switched = serde_json::to_vec(&json!({
            "method": "account/updated",
            "params": { "authMode": "apikey", "planType": Value::Null, "reason": Value::Null }
        }))
        .expect("json");
        connection.dispatch(&switched).await.expect("dispatch ok");

        let turn_req = TurnRequest::new(
            RuntimeTurnId::new("turn-blocked-switch").expect("turn id"),
            OperationContent::new("Must never reach turn/start").expect("content"),
        );
        let err = handle
            .start_turn(turn_req, services.clone())
            .await
            .err()
            .expect("switched account must block turn/start");
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.codex.preflight.account_changed"
        );
        assert!(
            process.written_stdin().is_empty(),
            "zero turn/start frames written on switched account"
        );

        // Deliver a malformed account/updated through the real RPC pump dispatch.
        let malformed = serde_json::to_vec(&json!({
            "method": "account/updated",
            "params": { "authMode": "unknownMode99" }
        }))
        .expect("json");
        connection.dispatch(&malformed).await.expect("dispatch ok");

        let turn_req2 = TurnRequest::new(
            RuntimeTurnId::new("turn-blocked-decode").expect("turn id"),
            OperationContent::new("Must never reach turn/start").expect("content"),
        );
        let err2 = handle
            .start_turn(turn_req2, services)
            .await
            .err()
            .expect("malformed account/updated must block turn/start");
        assert_eq!(
            err2.diagnostic().code(),
            "swallowtail.codex.preflight.account_update_decode_failed"
        );
        assert!(process.written_stdin().is_empty());
    });
}

#[test]
fn client_side_resume_drift_catches_thread_account_provider_model_and_effort_drift() {
    let pinned_fp = CodexAccountFingerprint::derive("user_A", Some("org_1"));
    let other_fp = CodexAccountFingerprint::derive("user_B", Some("org_1"));
    let matching = WireThreadEffectiveResponse::from_value(&json!({
        "thread": { "id": "thr-1" },
        "model": "gpt-6.3-astra",
        "modelProvider": "openai",
        "reasoningEffort": "high",
    }))
    .expect("thread response decodes");

    verify_effective_thread_binding("gpt-6.3-astra", Some("high"), &matching)
        .expect("matching thread binding succeeds");
    verify_resume_drift(
        "thr-1",
        &pinned_fp,
        &pinned_fp,
        "gpt-6.3-astra",
        Some("high"),
        &matching,
    )
    .expect("matching resume succeeds");

    // Account fingerprint drift
    assert!(matches!(
        verify_resume_drift(
            "thr-1",
            &pinned_fp,
            &other_fp,
            "gpt-6.3-astra",
            Some("high"),
            &matching,
        ),
        Err(CodexPreflightRefusal::ResumeDrift { .. })
    ));

    // Thread ID drift
    assert!(matches!(
        verify_resume_drift(
            "thr-other",
            &pinned_fp,
            &pinned_fp,
            "gpt-6.3-astra",
            Some("high"),
            &matching,
        ),
        Err(CodexPreflightRefusal::ResumeDrift { .. })
    ));

    // Provider drift
    let wrong_provider = WireThreadEffectiveResponse {
        model_provider: "azure".to_owned(),
        ..matching.clone()
    };
    assert!(matches!(
        verify_effective_thread_binding("gpt-6.3-astra", Some("high"), &wrong_provider),
        Err(CodexPreflightRefusal::ResumeDrift { .. })
    ));

    // Model substitution drift
    let wrong_model = WireThreadEffectiveResponse {
        model: "gpt-5.3-codex".to_owned(),
        ..matching.clone()
    };
    assert!(matches!(
        verify_effective_thread_binding("gpt-6.3-astra", Some("high"), &wrong_model),
        Err(CodexPreflightRefusal::ResumeDrift { .. })
    ));

    // Effort drift
    let wrong_effort = WireThreadEffectiveResponse {
        reasoning_effort: Some("low".to_owned()),
        ..matching
    };
    assert!(matches!(
        verify_effective_thread_binding("gpt-6.3-astra", Some("high"), &wrong_effort),
        Err(CodexPreflightRefusal::ResumeDrift { .. })
    ));
}
