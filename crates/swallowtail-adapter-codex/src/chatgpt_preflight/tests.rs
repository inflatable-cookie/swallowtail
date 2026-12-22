//! Unit tests for internal trusted session/resume preflight gating,
//! pump-level `account/updated` invalidation, and client-side resume drift.

use super::evaluate::{verify_effective_thread_binding, verify_resume_drift};
use super::wire::WireThreadEffectiveResponse;
use super::{CodexAccountFingerprint, CodexPreflightRefusal, TrustedChatgptGate};
use crate::CodexAppServerDriver;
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
    BoxFuture, CleanupOutcome, EnvironmentRef, HostServices, InteractiveSessionDriver,
    InteractiveSessionHandle, OpenSessionRequest, OperationContent, ProcessExit, ProcessHandle,
    ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream, ProcessRequest, ProcessService,
    RequestId, ResumeSessionRequest, RuntimeFailure, RuntimeSessionId, RuntimeTurnId, ScopeId,
    SessionOptions, SessionResumeBinding, TurnRequest, WorkingResourceRef,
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
    auth_method: &'static str,
    listed_model: String,
}

impl GateServerState {
    fn new(auth_method: &'static str, listed_model: impl Into<String>) -> Self {
        Self {
            messages: Mutex::new(Vec::new()),
            output: Mutex::new(VecDeque::new()),
            input: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            forced: AtomicBool::new(false),
            waited: AtomicBool::new(false),
            auth_method,
            listed_model: listed_model.into(),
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
            self.0.messages.lock().expect("lock").push(msg);
            let Some(id) = id else {
                continue;
            };
            let result = match method.as_str() {
                "initialize" => json!({ "userAgent": "codex/0.179.0" }),
                "config/read" => json!({
                    "config": { "model_provider": "openai" },
                    "origins": {}
                }),
                "getAuthStatus" => json!({
                    "authMethod": self.0.auth_method,
                    "authToken": Value::Null,
                    "requiresOpenaiAuth": true
                }),
                "account/read" => json!({
                    "account": { "type": "chatgpt", "email": "a@example.com", "planType": "pro", "workspaceName": Value::Null },
                    "userId": "user_01J_GATE",
                    "requiresOpenaiAuth": true,
                    "workspaceRouting": Value::Null
                }),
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
                other => panic!("unexpected method {other} on gated server"),
            };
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

#[test]
fn gated_open_and_resume_fail_closed_with_zero_thread_or_prompt_effects() {
    let plan = app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        "0.179.0",
        [],
        [],
    );
    let gate = TrustedChatgptGate::new(None, Some(ReasoningMode::new("high").expect("effort")));
    let driver = CodexAppServerDriver::new(EnvironmentRef::new("codex.env").expect("env"))
        .with_trusted_chatgpt_gate(gate);

    // 1. Passing observable checks still fail closed on MP-06 continuity with zero thread/start.
    let bound_model = plan
        .model_id()
        .expect("plan binds model")
        .as_str()
        .to_owned();
    let state = Arc::new(GateServerState::new("chatgpt", bound_model));
    let services = HostServices::new(plan.execution_host_id().clone())
        .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
        .with_time(Arc::new(FakeClock::at(10)))
        .with_process(Arc::new(GateServer(Arc::clone(&state))));
    let open_req = OpenSessionRequest::from_plan(
        &plan,
        RequestId::new("gated-open-mp06").expect("id"),
        WorkingResourceRef::new("workspace.main").expect("ws"),
        None,
    )
    .expect("open request");
    let err = block_on(driver.open_session(plan, open_req, services))
        .err()
        .expect("MP-06 must fail closed without thread/start");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.preflight_continuity_unverified"
    );
    assert_eq!(err.cleanup(), Some(&CleanupOutcome::Clean));
    assert!(state.waited.load(Ordering::SeqCst));
    assert_eq!(
        state.methods(),
        vec![
            "initialize",
            "initialized",
            "config/read",
            "getAuthStatus",
            "account/read",
            "model/list",
        ]
    );

    // 2. External token mode fails closed on resume_session before model/list or thread/resume.
    let resume_plan = app_server_plan_for_version(
        DriverRole::InteractiveSession,
        ExecutionHostId::new("host.local").expect("host id"),
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceTargetRef::new("codex-app-server-executable").expect("target"),
        "0.179.0",
        [CapabilityRequirement::new(Capability::Resume, [])],
        [],
    );
    let state2 = Arc::new(GateServerState::new("chatgptAuthTokens", "gpt-5.3-codex"));
    let services2 = HostServices::new(resume_plan.execution_host_id().clone())
        .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
        .with_time(Arc::new(FakeClock::at(10)))
        .with_process(Arc::new(GateServer(Arc::clone(&state2))));
    let binding = SessionResumeBinding::new(
        &resume_plan,
        SessionRef::new("thr-pinned").expect("ref"),
        WorkingResourceRef::new("workspace.main").expect("ws"),
        resume_plan
            .requirements()
            .session_access_policy()
            .expect("policy")
            .clone(),
    );
    let resume_req = ResumeSessionRequest::from_plan(
        &resume_plan,
        RequestId::new("gated-resume-external").expect("id"),
        binding,
        WorkingResourceRef::new("workspace.main").expect("ws"),
        None,
    )
    .expect("resume request");
    let err2 = block_on(driver.resume_session(resume_plan, resume_req, services2))
        .err()
        .expect("external token must fail closed on resume");
    assert_eq!(
        err2.diagnostic().code(),
        "swallowtail.codex.preflight.external_token_auth"
    );
    assert_eq!(err2.cleanup(), Some(&CleanupOutcome::Clean));
    assert_eq!(
        state2.methods(),
        vec![
            "initialize",
            "initialized",
            "config/read",
            "getAuthStatus",
            "account/read",
        ]
    );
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
