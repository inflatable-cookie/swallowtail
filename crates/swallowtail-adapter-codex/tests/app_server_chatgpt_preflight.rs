//! Scripted stdio integration tests exercising the real
//! `CodexPreparedIntegration::preflight_chatgpt_model` -> `CodexAppServerDriver`
//! -> `RpcConnection` + pump path on exact qualified `0.179.0`.

use crate::support::FakeProcessService;
use crate::support::app_server::{AppServerMode, ScriptedAppServer};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use swallowtail_adapter_codex::{
    CODEX_CLI_AXIS, CodexAccountFingerprint, CodexAccountPlan, CodexChatgptPreflightOutcome,
    CodexChatgptPreflightRequest, CodexModelSelection, CodexPreflightBlocker,
    CodexPreflightCancellation, CodexPreflightRefusal, CodexPreparationInput,
    CodexPreparationProbe, CodexPreparedDriver, CodexPreparedIntegration, CodexSessionProfileInput,
    codex_chatgpt_subscription_access_profile, prepare_codex,
};
use swallowtail_core::{
    AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialState, EndpointAuthorization,
    EntitlementState, ExecutionHostId, InstanceRevision, InterfaceVersionAxis, ModelId,
    ModelRouteId, ModelRouteRevision, ReasoningMode, ResourceAccess, ResourceRepresentation,
    RuntimeReadiness, SupportAuthority,
};
use swallowtail_runtime::{
    BoxFuture, CancellationControl, CleanupOutcome, Deadline, DiscoveryCancellation,
    EnvironmentRef, ExecutableRef, HostServices, InstalledExecutableTarget,
    MaterializedResourceRef, MonotonicInstant, PreparedAccessEvidence, ProcessExit, ProcessHandle,
    ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream, ProcessRequest, ProcessService,
    RequestId, ResourceLease, RuntimeFailure, ScopeId, SessionCleanupRequest, SessionOptions,
    WorkingResourceRef, WorkingResourceService,
};
use swallowtail_testkit::{FakeClock, FakeTaskService};

const ASTRA_MODEL_ID: &str = "gpt-6.3-astra";
const EXACT_PREFLIGHT_VERSION: &str = "0.179.0";

#[derive(Clone)]
enum ScriptAction {
    Reply(Value),
    Error(i64, &'static str),
    InterleaveThenReply {
        notifications: Vec<Value>,
        reply: Value,
    },
    RawLineThenReply {
        raw_line: Vec<u8>,
        reply: Value,
    },
    Hold,
}

#[derive(Default)]
struct ScriptedPreflightState {
    messages: Mutex<Vec<Value>>,
    messages_changed: Condvar,
    output: Mutex<VecDeque<ProcessOutputChunk>>,
    input: Mutex<Vec<u8>>,
    closed: AtomicBool,
    forced: AtomicBool,
    waited: AtomicBool,
    started: AtomicBool,
    config_read: Mutex<VecDeque<ScriptAction>>,
    get_auth_status: Mutex<VecDeque<ScriptAction>>,
    account_read: Mutex<VecDeque<ScriptAction>>,
    model_list: Mutex<VecDeque<ScriptAction>>,
}

impl ScriptedPreflightState {
    fn new_valid_chatgpt_astra() -> Self {
        let state = Self::default();
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("chatgpt"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(account_read_chatgpt(
                Some("user_01J_STABLE"),
                Some("alice.sensitive@example.com"),
                "team",
                Some("Confidential Workspace"),
                Some("org_01J_WS"),
                true,
            )));
        state
            .model_list
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(astra_catalog_page(None)));
        state
    }

    fn methods(&self) -> Vec<String> {
        self.messages
            .lock()
            .expect("messages lock")
            .iter()
            .filter_map(|msg| msg.get("method")?.as_str().map(str::to_owned))
            .collect()
    }

    fn messages(&self) -> Vec<Value> {
        self.messages.lock().expect("messages lock").clone()
    }

    fn has_prompt_or_thread_effect(&self) -> bool {
        self.methods()
            .iter()
            .any(|m| matches!(m.as_str(), "thread/start" | "thread/resume" | "turn/start"))
    }

    fn wait_for_method(&self, target: &str) {
        let guard = self.messages.lock().expect("messages lock");
        let (_guard, timeout) = self
            .messages_changed
            .wait_timeout_while(guard, Duration::from_secs(2), |msgs| {
                !msgs
                    .iter()
                    .any(|m| m.get("method").and_then(Value::as_str) == Some(target))
            })
            .expect("condvar lock");
        assert!(
            !timeout.timed_out(),
            "timed out waiting for method {target}"
        );
    }

    fn push_json(&self, value: &Value) {
        let mut bytes = serde_json::to_vec(value).expect("valid JSON");
        bytes.push(b'\n');
        self.push_raw(bytes);
    }

    fn push_raw(&self, bytes: Vec<u8>) {
        self.output
            .lock()
            .expect("output lock")
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
    }
}

struct ScriptedPreflightServer {
    state: Arc<ScriptedPreflightState>,
}

impl ScriptedPreflightServer {
    fn new(state: ScriptedPreflightState) -> (Arc<Self>, Arc<ScriptedPreflightState>) {
        let state = Arc::new(state);
        (
            Arc::new(Self {
                state: Arc::clone(&state),
            }),
            state,
        )
    }
}

impl ProcessService for ScriptedPreflightServer {
    fn start(
        &self,
        _scope: ScopeId,
        _request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        self.state.started.store(true, Ordering::SeqCst);
        let handle = ScriptedPreflightHandle {
            state: Arc::clone(&self.state),
        };
        Box::pin(async move { Ok(Box::new(handle) as Box<dyn ProcessHandle>) })
    }
}

struct ScriptedPreflightHandle {
    state: Arc<ScriptedPreflightState>,
}

impl ScriptedPreflightHandle {
    fn respond(&self, message: Value) {
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let id = message.get("id").cloned();
        {
            self.state.messages.lock().expect("lock").push(message);
            self.state.messages_changed.notify_all();
        }
        let Some(id) = id else {
            return;
        };
        if method == "initialize" {
            self.state.push_json(&json!({
                "id": id,
                "result": { "userAgent": "codex-app-server/0.179.0" }
            }));
            return;
        }
        let action = match method.as_str() {
            "config/read" => self.state.config_read.lock().expect("lock").pop_front(),
            "getAuthStatus" => self.state.get_auth_status.lock().expect("lock").pop_front(),
            "account/read" => self.state.account_read.lock().expect("lock").pop_front(),
            "model/list" => self.state.model_list.lock().expect("lock").pop_front(),
            other => panic!("unexpected RPC method {other}"),
        };
        let Some(action) = action else {
            panic!("no scripted action queued for {method}");
        };
        match action {
            ScriptAction::Reply(result) => {
                self.state.push_json(&json!({ "id": id, "result": result }));
            }
            ScriptAction::Error(code, msg) => {
                self.state.push_json(&json!({
                    "id": id,
                    "error": { "code": code, "message": msg }
                }));
            }
            ScriptAction::InterleaveThenReply {
                notifications,
                reply,
            } => {
                for note in notifications {
                    self.state.push_json(&note);
                }
                self.state.push_json(&json!({ "id": id, "result": reply }));
            }
            ScriptAction::RawLineThenReply { raw_line, reply } => {
                self.state.push_raw(raw_line);
                self.state.push_json(&json!({ "id": id, "result": reply }));
            }
            ScriptAction::Hold => {}
        }
    }
}

impl ProcessHandle for ScriptedPreflightHandle {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let mut buffer = self.state.input.lock().expect("input lock");
        buffer.extend_from_slice(chunk.bytes());
        while let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buffer.drain(..=pos).collect();
            let message: Value = serde_json::from_slice(&line).expect("outbound JSON-RPC is valid");
            self.respond(message);
        }
        Box::pin(async { Ok(()) })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.closed.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            loop {
                if let Some(chunk) = state.output.lock().expect("output lock").pop_front() {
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
        self.state.closed.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.forced.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            state.waited.store(true, Ordering::SeqCst);
            Ok(ProcessExit::new(true, Some(0)))
        })
    }
}

struct SharedTrackingWorkingResourceService {
    resolved: Arc<AtomicBool>,
    released: Arc<AtomicBool>,
}

impl SharedTrackingWorkingResourceService {
    fn new() -> (Arc<Self>, Arc<AtomicBool>, Arc<AtomicBool>) {
        let resolved = Arc::new(AtomicBool::new(false));
        let released = Arc::new(AtomicBool::new(false));
        (
            Arc::new(Self {
                resolved: Arc::clone(&resolved),
                released: Arc::clone(&released),
            }),
            resolved,
            released,
        )
    }
}

impl WorkingResourceService for SharedTrackingWorkingResourceService {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        self.resolved.store(true, Ordering::SeqCst);
        assert_eq!(representation, ResourceRepresentation::Filesystem);
        let lease = ResourceLease::operation_scoped(scope, reference, access, representation)
            .with_filesystem(
                MaterializedResourceRef::new("/private/fixture/workspace")
                    .expect("filesystem value"),
            );
        Box::pin(async move { Ok(lease) })
    }

    fn create_temporary(
        &self,
        scope: ScopeId,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        self.resolve(
            scope,
            WorkingResourceRef::new("workspace.temp").expect("temp ref"),
            access,
            representation,
        )
    }

    fn release(&self, _lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        self.released.store(true, Ordering::SeqCst);
        Box::pin(async { CleanupOutcome::Clean })
    }
}

fn config_read_ok(provider: &str) -> Value {
    json!({
        "config": {
            "model": ASTRA_MODEL_ID,
            "model_provider": provider,
            "model_reasoning_effort": "high",
            "chatgpt_base_url": "https://chatgpt.com/backend-api/",
        },
        "origins": {},
    })
}

fn auth_status_ok(auth_method: Option<&str>, requires_openai_auth: Option<bool>) -> Value {
    json!({
        "authMethod": auth_method,
        "authToken": "fixture-discarded-auth-token",
        "requiresOpenaiAuth": requires_openai_auth,
    })
}

fn account_read_chatgpt(
    user_id: Option<&str>,
    email: Option<&str>,
    plan: &str,
    workspace_name: Option<&str>,
    workspace_account_id: Option<&str>,
    requires_openai_auth: bool,
) -> Value {
    let workspace_routing = workspace_account_id.map(|id| {
        json!({
            "chatgptAccountId": id,
            "backendOrigin": "https://chatgpt.com",
            "accountRoutingOverride": "NO_CONSTRAINT",
        })
    });
    json!({
        "account": {
            "type": "chatgpt",
            "email": email,
            "planType": plan,
            "workspaceName": workspace_name,
        },
        "userId": user_id,
        "requiresOpenaiAuth": requires_openai_auth,
        "workspaceRouting": workspace_routing,
    })
}

fn astra_catalog_page(next_cursor: Option<&str>) -> Value {
    json!({
        "data": [
            {
                "id": ASTRA_MODEL_ID,
                "model": ASTRA_MODEL_ID,
                "displayName": "GPT-6.3 Astra",
                "description": "Astra model",
                "isDefault": false,
                "hidden": false,
                "defaultReasoningEffort": "medium",
                "supportedReasoningEfforts": [
                    { "reasoningEffort": "low", "description": "low" },
                    { "reasoningEffort": "medium", "description": "medium" },
                    { "reasoningEffort": "high", "description": "high" },
                    { "reasoningEffort": "persistent", "description": "persistent" }
                ]
            }
        ],
        "nextCursor": next_cursor,
    })
}

fn prepare_app_server_for_version(
    driver: CodexPreparedDriver,
    version: &str,
    include_working_resource: bool,
) -> CodexPreparedIntegration {
    let host_id = ExecutionHostId::new("host.local").expect("host id");
    let (discovery_process, _) = FakeProcessService::completed(&format!("codex-cli {version}\n"));
    let mut discovery_services = HostServices::new(host_id.clone())
        .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
        .with_time(Arc::new(FakeClock::at(10)))
        .with_process(discovery_process);
    if include_working_resource {
        let (ws, _, _) = SharedTrackingWorkingResourceService::new();
        discovery_services = discovery_services.with_working_resource(ws);
    }
    let profile = codex_chatgpt_subscription_access_profile(
        AccessProfileId::new("codex.chatgpt.default").expect("profile id"),
    );
    let status = AccessStatus::new(
        profile.id().clone(),
        CredentialState::Ready,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::ProviderSupported,
    );
    let evidence = PreparedAccessEvidence::caller_asserted(status);
    let input = CodexPreparationInput::new(
        driver,
        ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
        InstanceRevision::new("rev-1").expect("rev"),
        host_id,
        InstalledExecutableTarget::new(
            ExecutableRef::new("codex-cli").expect("exe"),
            InterfaceVersionAxis::new(CODEX_CLI_AXIS).expect("axis"),
        ),
        EnvironmentRef::new("codex.env").expect("env"),
        profile,
        evidence,
    );
    let probe = CodexPreparationProbe::new(
        RequestId::new("preflight-prepare-req").expect("req id"),
        ScopeId::new("preflight-prepare").expect("scope"),
        Deadline::at(MonotonicInstant::from_ticks(1_000)),
        DiscoveryCancellation::new(),
    );
    block_on(prepare_codex(input, probe, discovery_services)).expect("prepare succeeds")
}

fn services_with_server(
    server: Arc<ScriptedPreflightServer>,
    time: Arc<FakeClock>,
    working_resource: Option<Arc<dyn WorkingResourceService>>,
) -> HostServices {
    let mut services = HostServices::new(ExecutionHostId::new("host.local").expect("host id"))
        .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
        .with_time(time)
        .with_process(server);
    if let Some(ws) = working_resource {
        services = services.with_working_resource(ws);
    }
    services
}

#[test]
fn preflight_returns_unverified_mp06_with_redacted_evidence_and_zero_prompt_effects() {
    let prepared = prepare_app_server_for_version(
        CodexPreparedDriver::AppServer,
        EXACT_PREFLIGHT_VERSION,
        true,
    );
    let (server, state) =
        ScriptedPreflightServer::new(ScriptedPreflightState::new_valid_chatgpt_astra());
    let (ws, resolved, released) = SharedTrackingWorkingResourceService::new();
    let services = services_with_server(server, Arc::new(FakeClock::at(10)), Some(ws));
    let request = CodexChatgptPreflightRequest::new(
        RequestId::new("preflight-ok").expect("id"),
        ModelId::new(ASTRA_MODEL_ID).expect("model"),
    )
    .with_reasoning_effort(ReasoningMode::new("high").expect("effort"))
    .with_working_resource(WorkingResourceRef::new("workspace.main").expect("ws"));

    let outcome = block_on(prepared.preflight_chatgpt_model(request, services))
        .expect("preflight returns typed outcome");

    let CodexChatgptPreflightOutcome::Unverified {
        evidence,
        blocker,
        cleanup,
    } = outcome
    else {
        panic!("expected Unverified MP-06 outcome, got {outcome:?}");
    };
    assert_eq!(
        blocker,
        CodexPreflightBlocker::UnverifiedAuthIdentityContinuity
    );
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert!(resolved.load(Ordering::SeqCst));
    assert!(released.load(Ordering::SeqCst));
    assert!(state.waited.load(Ordering::SeqCst));
    assert!(!state.has_prompt_or_thread_effect());
    assert_eq!(evidence.plan(), CodexAccountPlan::Team);
    assert_eq!(evidence.effective_provider(), "openai");
    assert!(evidence.fingerprint().has_workspace_binding());
    assert!(!evidence.catalog().proves_entitlement_or_execution());
    assert_eq!(evidence.catalog().model_id().as_str(), ASTRA_MODEL_ID);

    // Verify no raw PII, raw IDs, or tokens leak into Debug or redacted token.
    let debug = format!("{evidence:?}");
    for secret in [
        "alice.sensitive@example.com",
        "Confidential Workspace",
        "user_01J_STABLE",
        "org_01J_WS",
        "fixture-discarded-auth-token",
    ] {
        assert!(!debug.contains(secret), "debug leaked `{secret}`: {debug}");
    }
    assert!(
        evidence
            .fingerprint()
            .redacted_token()
            .starts_with("sha256:")
    );

    // Verify exact outbound RPC sequence and non-credential params.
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
    let messages = state.messages();
    assert_eq!(
        messages[0]["params"]["capabilities"]["experimentalApi"],
        json!(true)
    );
    assert_eq!(messages[2]["params"]["includeLayers"], json!(false));
    assert_eq!(
        messages[2]["params"]["cwd"],
        json!("/private/fixture/workspace")
    );
    assert_eq!(messages[3]["params"]["includeToken"], json!(false));
    assert_eq!(messages[3]["params"]["refreshToken"], json!(false));
    assert_eq!(messages[4]["params"]["refreshToken"], json!(false));
    assert_eq!(messages[5]["params"]["includeHidden"], json!(false));

    // Pinning the returned fingerprint matches; pinning another fingerprint refuses.
    let pinned: CodexAccountFingerprint = evidence.fingerprint().clone();
    let (server2, state2) =
        ScriptedPreflightServer::new(ScriptedPreflightState::new_valid_chatgpt_astra());
    let services2 = services_with_server(server2, Arc::new(FakeClock::at(10)), None);
    let pinned_outcome = block_on(
        prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("preflight-pinned-ok").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            )
            .with_pinned_account(pinned),
            services2,
        ),
    )
    .expect("pinned preflight completes");
    assert!(pinned_outcome.is_unverified());
    assert!(!state2.has_prompt_or_thread_effect());

    let wrong_account_state = ScriptedPreflightState::new_valid_chatgpt_astra();
    wrong_account_state
        .account_read
        .lock()
        .expect("lock")
        .clear();
    wrong_account_state
        .account_read
        .lock()
        .expect("lock")
        .push_back(ScriptAction::Reply(account_read_chatgpt(
            Some("user_OTHER_ACCOUNT"),
            Some("other.secret@example.com"),
            "team",
            Some("Other Secret Workspace"),
            Some("org_OTHER_WS"),
            true,
        )));
    let (server3, state3) = ScriptedPreflightServer::new(wrong_account_state);
    let services3 = services_with_server(server3, Arc::new(FakeClock::at(10)), None);
    let mismatch = block_on(
        prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("preflight-pinned-mismatch").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            )
            .with_pinned_account(evidence.fingerprint().clone()),
            services3,
        ),
    )
    .expect("mismatch returns typed refusal");
    let CodexChatgptPreflightOutcome::Refused { reason, cleanup } = mismatch else {
        panic!("expected AccountMismatch refusal, got {mismatch:?}");
    };
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert!(matches!(
        reason,
        CodexPreflightRefusal::AccountMismatch { .. }
    ));
    let summary = reason.summary();
    assert!(!summary.contains("other.secret@example.com"));
    assert!(!summary.contains("Other Secret Workspace"));
    assert!(!summary.contains("user_OTHER_ACCOUNT"));
    assert!(!state3.has_prompt_or_thread_effect());
    assert!(!state3.methods().iter().any(|m| m == "model/list"));
}

#[test]
fn preflight_distinguishes_unauthenticated_api_key_external_tokens_and_other_providers() {
    let prepared = prepare_app_server_for_version(
        CodexPreparedDriver::AppServer,
        EXACT_PREFLIGHT_VERSION,
        false,
    );

    let cases: Vec<(&str, Value, Value, Value, CodexPreflightRefusal)> = vec![
        (
            "unauthenticated",
            config_read_ok("openai"),
            auth_status_ok(None, Some(true)),
            json!({ "account": Value::Null, "userId": Value::Null, "requiresOpenaiAuth": true, "workspaceRouting": Value::Null }),
            CodexPreflightRefusal::Unauthenticated,
        ),
        (
            "api_key",
            config_read_ok("openai"),
            auth_status_ok(Some("apikey"), Some(true)),
            json!({ "account": { "type": "apiKey" }, "userId": Value::Null, "requiresOpenaiAuth": true, "workspaceRouting": Value::Null }),
            CodexPreflightRefusal::ApiKeyAuth,
        ),
        (
            "external_chatgptAuthTokens",
            config_read_ok("openai"),
            auth_status_ok(Some("chatgptAuthTokens"), Some(true)),
            account_read_chatgpt(Some("u1"), None, "pro", None, None, true),
            CodexPreflightRefusal::ExternalTokenAuth {
                observed_mode: "chatgptAuthTokens",
            },
        ),
        (
            "external_agentIdentity",
            config_read_ok("openai"),
            auth_status_ok(Some("agentIdentity"), Some(true)),
            account_read_chatgpt(Some("u1"), None, "pro", None, None, true),
            CodexPreflightRefusal::ExternalTokenAuth {
                observed_mode: "agentIdentity",
            },
        ),
        (
            "external_personalAccessToken",
            config_read_ok("openai"),
            auth_status_ok(Some("personalAccessToken"), Some(true)),
            account_read_chatgpt(Some("u1"), None, "pro", None, None, true),
            CodexPreflightRefusal::ExternalTokenAuth {
                observed_mode: "personalAccessToken",
            },
        ),
        (
            "external_headers_real_null_account",
            config_read_ok("openai"),
            auth_status_ok(Some("headers"), Some(true)),
            json!({ "account": Value::Null, "userId": Value::Null, "requiresOpenaiAuth": true, "workspaceRouting": Value::Null }),
            CodexPreflightRefusal::ExternalTokenAuth {
                observed_mode: "headers",
            },
        ),
        (
            "third_party_provider",
            config_read_ok("azure-foundry-proxy"),
            auth_status_ok(Some("chatgpt"), Some(true)),
            account_read_chatgpt(Some("u1"), None, "pro", None, None, true),
            CodexPreflightRefusal::NonOpenAiProvider {
                effective_provider: "azure-foundry-proxy".to_owned(),
                requires_openai_auth: true,
            },
        ),
        (
            "amazon_bedrock_non_openai",
            config_read_ok("amazon-bedrock"),
            auth_status_ok(None, Some(false)),
            json!({ "account": { "type": "amazonBedrock", "usesCodexManagedCredentials": true }, "userId": Value::Null, "requiresOpenaiAuth": false, "workspaceRouting": Value::Null }),
            CodexPreflightRefusal::NonOpenAiProvider {
                effective_provider: "amazon-bedrock".to_owned(),
                requires_openai_auth: false,
            },
        ),
        (
            "gcp",
            config_read_ok("openai"),
            auth_status_ok(None, Some(true)),
            json!({ "account": { "type": "gcp" }, "userId": Value::Null, "requiresOpenaiAuth": true, "workspaceRouting": Value::Null }),
            CodexPreflightRefusal::NonOpenAiProvider {
                effective_provider: "gcp".to_owned(),
                requires_openai_auth: true,
            },
        ),
    ];

    for (label, cfg, auth, acct, expected) in cases {
        let state = ScriptedPreflightState::default();
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(cfg));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(acct));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new(format!("preflight-{label}")).expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("preflight returns typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: expected,
                cleanup: CleanupOutcome::Clean,
            },
            "case {label}"
        );
        assert!(!state_ref.has_prompt_or_thread_effect(), "case {label}");
        assert!(
            !state_ref.methods().iter().any(|m| m == "model/list"),
            "case {label} must stop before model/list"
        );
    }

    // Real 0.179.0 Bedrock under an OpenAI-auth provider: getAuthStatus reports
    // bedrockApiKey and account/read returns an RPC error (UnsupportedBedrockApiKeyAuth).
    {
        let state = ScriptedPreflightState::default();
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("bedrockApiKey"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Error(
                -32600,
                "Bedrock API key authentication is not supported for OpenAI auth",
            ));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("preflight-bedrock-rpc-err").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::NonOpenAiProvider {
                    effective_provider: "bedrockApiKey".to_owned(),
                    requires_openai_auth: true,
                },
                cleanup: CleanupOutcome::Clean,
            }
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Redirected OpenAI / ChatGPT endpoint overrides must refuse without echoing the URL.
    for (label, field, cfg) in [
        (
            "openai_base_url",
            "openai_base_url",
            json!({
                "config": {
                    "model_provider": "openai",
                    "openai_base_url": "https://proxy.example/v1",
                },
                "origins": {},
            }),
        ),
        (
            "chatgpt_base_url",
            "chatgpt_base_url",
            json!({
                "config": {
                    "model_provider": "openai",
                    "chatgpt_base_url": "https://proxy.example/backend-api/",
                },
                "origins": {},
            }),
        ),
        (
            "model_providers_openai_base_url",
            "model_providers.openai.base_url",
            json!({
                "config": {
                    "model_provider": "openai",
                    "model_providers": {
                        "openai": {
                            "base_url": "https://proxy.example/openai"
                        }
                    }
                },
                "origins": {},
            }),
        ),
    ] {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.config_read.lock().expect("lock").clear();
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(cfg));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new(format!("redirect-{label}")).expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        let CodexChatgptPreflightOutcome::Refused { reason, cleanup } = outcome else {
            panic!("expected RedirectedProviderEndpoint for {label}, got {outcome:?}");
        };
        assert_eq!(cleanup, CleanupOutcome::Clean);
        assert_eq!(
            reason,
            CodexPreflightRefusal::RedirectedProviderEndpoint { field },
            "case {label}"
        );
        let summary = reason.summary();
        assert!(
            !summary.contains("proxy.example"),
            "summary must not echo URL: {summary}"
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
        assert!(!state_ref.methods().iter().any(|m| m == "model/list"));
    }

    // First-party default chatgpt_base_url without trailing slash is also accepted.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.config_read.lock().expect("lock").clear();
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(json!({
                "config": {
                    "model_provider": "openai",
                    "chatgpt_base_url": "https://chatgpt.com/backend-api",
                },
                "origins": {},
            })));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("default-chatgpt-url-no-slash").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("default first-party chatgpt_base_url without trailing slash is accepted");
        assert!(outcome.is_unverified());
        assert_eq!(outcome.cleanup(), &CleanupOutcome::Clean);
        assert!(!state_ref.has_prompt_or_thread_effect());
    }
}

#[test]
fn preflight_distinguishes_missing_ambiguous_and_conflicting_evidence() {
    let prepared = prepare_app_server_for_version(
        CodexPreparedDriver::AppServer,
        EXACT_PREFLIGHT_VERSION,
        false,
    );

    // Missing userId
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.account_read.lock().expect("lock").clear();
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(account_read_chatgpt(
                None,
                Some("alice@example.com"),
                "pro",
                None,
                None,
                true,
            )));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("missing-uid").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::MissingAccountIdentity,
                cleanup: CleanupOutcome::Clean,
            }
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Ambiguous workspace or unknown plan without workspaceRouting.chatgptAccountId
    for (raw_plan, expected_plan) in [
        ("team", CodexAccountPlan::Team),
        ("business", CodexAccountPlan::Business),
        ("enterprise", CodexAccountPlan::Enterprise),
        ("edu", CodexAccountPlan::Edu),
        ("sci", CodexAccountPlan::Sci),
        ("sci_plus", CodexAccountPlan::SciPlus),
        ("future_tier_v9", CodexAccountPlan::Unknown),
    ] {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.account_read.lock().expect("lock").clear();
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(account_read_chatgpt(
                Some("user_01J"),
                Some("alice@example.com"),
                raw_plan,
                Some("Workspace"),
                None,
                true,
            )));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new(format!("ambiguous-{raw_plan}")).expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::AmbiguousWorkspaceIdentity {
                    plan: expected_plan,
                },
                cleanup: CleanupOutcome::Clean,
            },
            "raw_plan={raw_plan}"
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Conflicting getAuthStatus vs account/read evidence (null authMethod)
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.get_auth_status.lock().expect("lock").clear();
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(None, Some(true))));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("conflicting-null-auth").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert!(matches!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::ConflictingAuthEvidence { .. },
                cleanup: CleanupOutcome::Clean,
            }
        ));
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // getAuthStatus RPC error is classified as RpcRequestRejected, not MalformedResponse.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.get_auth_status.lock().expect("lock").clear();
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Error(-32601, "method not found"));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("auth-status-rpc-err").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::RpcRequestRejected {
                    stage: "getAuthStatus",
                },
                cleanup: CleanupOutcome::Clean,
            }
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // account/read RPC error under authMethod=chatgpt is RpcRequestRejected, not MalformedResponse.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.account_read.lock().expect("lock").clear();
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Error(-32603, "internal error"));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("account-read-rpc-err").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::RpcRequestRejected {
                    stage: "account/read",
                },
                cleanup: CleanupOutcome::Clean,
            }
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }
}

#[test]
fn preflight_checks_model_list_pagination_and_supported_effort() {
    let prepared = prepare_app_server_for_version(
        CodexPreparedDriver::AppServer,
        EXACT_PREFLIGHT_VERSION,
        false,
    );

    // Multi-page catalog finds gpt-6.3-astra with persistent effort on page 2.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.model_list.lock().expect("lock").clear();
        state
            .model_list
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(json!({
                "data": [{
                    "id": "gpt-5.3-codex",
                    "model": "gpt-5.3-codex",
                    "displayName": "GPT-5.3 Codex",
                    "description": "other",
                    "isDefault": true,
                    "hidden": false,
                    "defaultReasoningEffort": "medium",
                    "supportedReasoningEfforts": [{ "reasoningEffort": "medium", "description": "m" }]
                }],
                "nextCursor": "page-2",
            })));
        state
            .model_list
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(astra_catalog_page(None)));
        let (server, _) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(
            prepared.preflight_chatgpt_model(
                CodexChatgptPreflightRequest::new(
                    RequestId::new("paged-ok").expect("id"),
                    ModelId::new(ASTRA_MODEL_ID).expect("model"),
                )
                .with_reasoning_effort(ReasoningMode::new("persistent").expect("effort")),
                services,
            ),
        )
        .expect("paged outcome");
        assert!(outcome.is_unverified());
    }

    // Effort unsupported
    {
        let (server, state_ref) =
            ScriptedPreflightServer::new(ScriptedPreflightState::new_valid_chatgpt_astra());
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(
            prepared.preflight_chatgpt_model(
                CodexChatgptPreflightRequest::new(
                    RequestId::new("effort-unsupported").expect("id"),
                    ModelId::new(ASTRA_MODEL_ID).expect("model"),
                )
                .with_reasoning_effort(ReasoningMode::new("ultra").expect("effort")),
                services,
            ),
        )
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::EffortUnsupported {
                    requested_model: ModelId::new(ASTRA_MODEL_ID).expect("model"),
                    requested_effort: ReasoningMode::new("ultra").expect("effort"),
                },
                cleanup: CleanupOutcome::Clean,
            }
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Model not listed
    {
        let (server, state_ref) =
            ScriptedPreflightServer::new(ScriptedPreflightState::new_valid_chatgpt_astra());
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("model-missing").expect("id"),
                ModelId::new("gpt-9.9-missing").expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::ModelNotListed {
                    requested_model: ModelId::new("gpt-9.9-missing").expect("model"),
                },
                cleanup: CleanupOutcome::Clean,
            }
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }
}

#[test]
fn preflight_tracks_interleaved_account_updated_and_decode_failures_through_pump() {
    let prepared = prepare_app_server_for_version(
        CodexPreparedDriver::AppServer,
        EXACT_PREFLIGHT_VERSION,
        false,
    );

    // Interleaved account/updated switch between getAuthStatus and account/read.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.account_read.lock().expect("lock").clear();
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::InterleaveThenReply {
                notifications: vec![json!({
                    "method": "account/updated",
                    "params": { "authMode": "chatgptAuthTokens", "planType": "pro", "reason": Value::Null }
                })],
                reply: account_read_chatgpt(
                    Some("user_01J_STABLE"),
                    None,
                    "team",
                    None,
                    Some("org_01J_WS"),
                    true,
                ),
            });
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("interleaved-switch").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert!(matches!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::AccountChanged { .. },
                cleanup: CleanupOutcome::Clean,
            }
        ));
        assert!(!state_ref.has_prompt_or_thread_effect());
        assert!(!state_ref.methods().iter().any(|m| m == "model/list"));
    }

    // Normal startup workspaceRoutingReady notification triggers bounded re-verification
    // on the same connection and returns Unverified when the same owner resolves cleanly.
    {
        let state = ScriptedPreflightState::default();
        // Pass 1: workspaceRoutingReady arrives during account/read while routing is resolving.
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("chatgpt"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::InterleaveThenReply {
                notifications: vec![json!({
                    "method": "account/updated",
                    "params": {
                        "authMode": "chatgpt",
                        "planType": "team",
                        "reason": "workspaceRoutingReady"
                    }
                })],
                reply: account_read_chatgpt(
                    Some("user_01J_STABLE"),
                    None,
                    "team",
                    None,
                    None,
                    true,
                ),
            });
        // Pass 2: clean re-read for the same user now exposes workspaceRouting.chatgptAccountId.
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("chatgpt"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(account_read_chatgpt(
                Some("user_01J_STABLE"),
                None,
                "team",
                None,
                Some("org_01J_WS"),
                true,
            )));
        state
            .model_list
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(astra_catalog_page(None)));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("interleaved-routing-same-owner").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("same-owner workspaceRoutingReady re-verifies cleanly");
        let CodexChatgptPreflightOutcome::Unverified {
            evidence,
            blocker,
            cleanup,
        } = outcome
        else {
            panic!("expected Unverified after same-owner re-read, got {outcome:?}");
        };
        assert_eq!(
            blocker,
            CodexPreflightBlocker::UnverifiedAuthIdentityContinuity
        );
        assert_eq!(cleanup, CleanupOutcome::Clean);
        assert!(evidence.fingerprint().has_workspace_binding());
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Normal startup workspaceRoutingReady arriving during model/list exercises
    // the post-catalog restart branch and returns Unverified when the same owner
    // re-reads cleanly.
    {
        let state = ScriptedPreflightState::default();
        // Pass 1: clean account/read, then workspaceRoutingReady interleaved during model/list.
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("chatgpt"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(account_read_chatgpt(
                Some("user_01J_STABLE"),
                None,
                "team",
                None,
                Some("org_01J_WS"),
                true,
            )));
        state
            .model_list
            .lock()
            .expect("lock")
            .push_back(ScriptAction::InterleaveThenReply {
                notifications: vec![json!({
                    "method": "account/updated",
                    "params": {
                        "authMode": "chatgpt",
                        "planType": "team",
                        "reason": "workspaceRoutingReady"
                    }
                })],
                reply: astra_catalog_page(None),
            });
        // Pass 2: clean re-read for the same user and workspace.
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("chatgpt"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(account_read_chatgpt(
                Some("user_01J_STABLE"),
                None,
                "team",
                None,
                Some("org_01J_WS"),
                true,
            )));
        state
            .model_list
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(astra_catalog_page(None)));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("interleaved-routing-during-model-list").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("workspaceRoutingReady during model/list re-verifies cleanly");
        let CodexChatgptPreflightOutcome::Unverified {
            evidence,
            blocker,
            cleanup,
        } = outcome
        else {
            panic!("expected Unverified after model/list routing re-read, got {outcome:?}");
        };
        assert_eq!(
            blocker,
            CodexPreflightBlocker::UnverifiedAuthIdentityContinuity
        );
        assert_eq!(cleanup, CleanupOutcome::Clean);
        assert!(evidence.fingerprint().has_workspace_binding());
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Identity divergence after workspaceRoutingReady re-read fails closed as AccountChanged.
    {
        let state = ScriptedPreflightState::default();
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("chatgpt"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::InterleaveThenReply {
                notifications: vec![json!({
                    "method": "account/updated",
                    "params": {
                        "authMode": "chatgpt",
                        "planType": "team",
                        "reason": "workspaceRoutingReady"
                    }
                })],
                reply: account_read_chatgpt(
                    Some("user_01J_FIRST"),
                    None,
                    "team",
                    None,
                    Some("org_01J_WS"),
                    true,
                ),
            });
        state
            .config_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(config_read_ok("openai")));
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(auth_status_ok(
                Some("chatgpt"),
                Some(true),
            )));
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Reply(account_read_chatgpt(
                Some("user_01J_SECOND"),
                None,
                "team",
                None,
                Some("org_01J_WS"),
                true,
            )));
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("interleaved-routing-diverged").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("diverged re-read returns typed refusal");
        assert!(matches!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::AccountChanged { .. },
                cleanup: CleanupOutcome::Clean,
            }
        ));
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Exhausting the workspaceRoutingReady re-verification bound fails closed as AccountChanged.
    {
        let state = ScriptedPreflightState::default();
        for _ in 0..3 {
            state
                .config_read
                .lock()
                .expect("lock")
                .push_back(ScriptAction::Reply(config_read_ok("openai")));
            state
                .get_auth_status
                .lock()
                .expect("lock")
                .push_back(ScriptAction::Reply(auth_status_ok(
                    Some("chatgpt"),
                    Some(true),
                )));
            state
                .account_read
                .lock()
                .expect("lock")
                .push_back(ScriptAction::InterleaveThenReply {
                    notifications: vec![json!({
                        "method": "account/updated",
                        "params": {
                            "authMode": "chatgpt",
                            "planType": "team",
                            "reason": "workspaceRoutingReady"
                        }
                    })],
                    reply: account_read_chatgpt(
                        Some("user_01J_STABLE"),
                        None,
                        "team",
                        None,
                        Some("org_01J_WS"),
                        true,
                    ),
                });
        }
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("interleaved-routing-exhausted").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("exhausted bound returns typed refusal");
        assert!(matches!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::AccountChanged { .. },
                cleanup: CleanupOutcome::Clean,
            }
        ));
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Malformed account/updated payload revokes certainty through the pump.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.account_read.lock().expect("lock").clear();
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::InterleaveThenReply {
                notifications: vec![json!({
                    "method": "account/updated",
                    "params": { "authMode": "unsupportedFutureMode" }
                })],
                reply: account_read_chatgpt(
                    Some("user_01J_STABLE"),
                    None,
                    "team",
                    None,
                    Some("org_01J_WS"),
                    true,
                ),
            });
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("malformed-account-updated").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert_eq!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::AccountUpdateDecodeFailed,
                cleanup: CleanupOutcome::Clean,
            }
        );
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Malformed inbound JSON line revokes certainty through the pump.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.account_read.lock().expect("lock").clear();
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::RawLineThenReply {
                raw_line: b"{not-valid-json\n".to_vec(),
                reply: account_read_chatgpt(
                    Some("user_01J_STABLE"),
                    None,
                    "team",
                    None,
                    Some("org_01J_WS"),
                    true,
                ),
            });
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let outcome = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("malformed-inbound").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect("typed refusal");
        assert!(matches!(
            outcome,
            CodexChatgptPreflightOutcome::Refused {
                reason: CodexPreflightRefusal::AccountUpdateDecodeFailed,
                ..
            }
        ));
        assert!(!state_ref.has_prompt_or_thread_effect());
    }
}

#[test]
fn preflight_rejects_non_0_179_0_versions_and_exec_driver_before_spawn() {
    for (driver, version, expected_code) in [
        (
            CodexPreparedDriver::AppServer,
            "0.174.0",
            "swallowtail.codex.app_server.preflight_version_unsupported",
        ),
        (
            CodexPreparedDriver::AppServer,
            "0.178.0",
            "swallowtail.codex.app_server.preflight_version_unsupported",
        ),
        (
            CodexPreparedDriver::AppServer,
            "0.179.1",
            "swallowtail.codex.app_server.preflight_version_unsupported",
        ),
        (
            CodexPreparedDriver::StructuredExec,
            "0.174.0",
            "swallowtail.codex.app_server.preflight_driver_unsupported",
        ),
    ] {
        let prepared = prepare_app_server_for_version(driver, version, false);
        let (server, state_ref) =
            ScriptedPreflightServer::new(ScriptedPreflightState::new_valid_chatgpt_astra());
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), None);
        let err = block_on(prepared.preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("version-gate").expect("id"),
                ModelId::new(ASTRA_MODEL_ID).expect("model"),
            ),
            services,
        ))
        .expect_err("non-0.179.0 app-server or exec driver must fail before spawn");
        assert_eq!(err.diagnostic().code(), expected_code);
        assert!(!state_ref.started.load(Ordering::SeqCst));
    }
}

#[test]
fn preflight_cancellation_and_deadline_join_process_and_release_working_resource() {
    let prepared = prepare_app_server_for_version(
        CodexPreparedDriver::AppServer,
        EXACT_PREFLIGHT_VERSION,
        true,
    );

    // Cancellation while server holds account/read.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.account_read.lock().expect("lock").clear();
        state
            .account_read
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Hold);
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let (ws, resolved, released) = SharedTrackingWorkingResourceService::new();
        let services = services_with_server(server, Arc::new(FakeClock::at(10)), Some(ws));
        let cancellation = CodexPreflightCancellation::new();
        let cancel_trigger = cancellation.clone();
        let waiter_state = Arc::clone(&state_ref);
        let trigger = std::thread::spawn(move || {
            waiter_state.wait_for_method("account/read");
            let _ = block_on(cancel_trigger.request());
        });
        let err = block_on(
            prepared.preflight_chatgpt_model(
                CodexChatgptPreflightRequest::new(
                    RequestId::new("preflight-cancel").expect("id"),
                    ModelId::new(ASTRA_MODEL_ID).expect("model"),
                )
                .with_working_resource(WorkingResourceRef::new("workspace.main").expect("ws"))
                .with_cancellation(cancellation),
                services,
            ),
        )
        .expect_err("cancelled preflight must return error");
        trigger.join().expect("trigger joins");
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.codex.app_server.preflight_cancelled"
        );
        assert_eq!(err.cleanup(), Some(&CleanupOutcome::Clean));
        assert!(resolved.load(Ordering::SeqCst));
        assert!(released.load(Ordering::SeqCst));
        assert!(state_ref.forced.load(Ordering::SeqCst));
        assert!(state_ref.waited.load(Ordering::SeqCst));
        assert!(!state_ref.has_prompt_or_thread_effect());
    }

    // Deadline expiry while server holds getAuthStatus.
    {
        let state = ScriptedPreflightState::new_valid_chatgpt_astra();
        state.get_auth_status.lock().expect("lock").clear();
        state
            .get_auth_status
            .lock()
            .expect("lock")
            .push_back(ScriptAction::Hold);
        let (server, state_ref) = ScriptedPreflightServer::new(state);
        let (ws, resolved, released) = SharedTrackingWorkingResourceService::new();
        let time = Arc::new(FakeClock::at(100));
        let services = services_with_server(server, Arc::clone(&time), Some(ws));
        let waiter_state = Arc::clone(&state_ref);
        let time_trigger = Arc::clone(&time);
        let trigger = std::thread::spawn(move || {
            waiter_state.wait_for_method("getAuthStatus");
            time_trigger.advance(50);
        });
        let err = block_on(
            prepared.preflight_chatgpt_model(
                CodexChatgptPreflightRequest::new(
                    RequestId::new("preflight-timeout").expect("id"),
                    ModelId::new(ASTRA_MODEL_ID).expect("model"),
                )
                .with_working_resource(WorkingResourceRef::new("workspace.main").expect("ws"))
                .with_deadline(Deadline::at(MonotonicInstant::from_ticks(120))),
                services,
            ),
        )
        .expect_err("timed-out preflight must return error");
        trigger.join().expect("trigger joins");
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.codex.app_server.preflight_timed_out"
        );
        assert_eq!(err.cleanup(), Some(&CleanupOutcome::Clean));
        assert!(resolved.load(Ordering::SeqCst));
        assert!(released.load(Ordering::SeqCst));
        assert!(state_ref.forced.load(Ordering::SeqCst));
        assert!(state_ref.waited.load(Ordering::SeqCst));
        assert!(!state_ref.has_prompt_or_thread_effect());
    }
}

#[test]
fn restricted_profile_regression_keeps_existing_defaults_untouched() {
    let prepared = prepare_app_server_for_version(
        CodexPreparedDriver::AppServer,
        EXACT_PREFLIGHT_VERSION,
        true,
    );
    let selection = CodexModelSelection::new(
        ModelRouteId::new("codex.app-server.default").expect("route id"),
        ModelRouteRevision::new("rev-1").expect("rev"),
        ModelId::new("gpt-5.3-codex").expect("model"),
    );

    // Read-only default session: zero preflight RPCs, exact read-only + never shape.
    let read_only = prepared
        .prepare_read_only_session(CodexSessionProfileInput::new(
            RequestId::new("ro-regression").expect("id"),
            selection.clone(),
            WorkingResourceRef::new("workspace.main").expect("ws"),
            None,
            SessionOptions::default(),
        ))
        .expect("read-only session prepares");
    let (server, state) = ScriptedAppServer::new(AppServerMode::CompleteTurn);
    let services = HostServices::new(ExecutionHostId::new("host.local").expect("host id"))
        .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
        .with_time(Arc::new(FakeClock::at(10)))
        .with_process(server);
    let session = block_on(read_only.open_session(services.clone())).expect("read-only opens");
    let cleanup = block_on(session.close(
        SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(500))),
        services,
    ));
    assert_eq!(cleanup, CleanupOutcome::Clean);
    let methods = state.methods();
    assert_eq!(methods, vec!["initialize", "initialized", "thread/start"]);
    let start_msg = state
        .messages()
        .into_iter()
        .find(|m| m.get("method").and_then(Value::as_str) == Some("thread/start"))
        .expect("thread/start sent");
    assert_eq!(start_msg["params"]["approvalPolicy"], json!("never"));
    assert_eq!(start_msg["params"]["sandbox"], json!("read-only"));

    // Bounded-workspace default session: zero preflight RPCs, exact workspace-write + never shape.
    let bounded = prepared
        .prepare_bounded_workspace_session(CodexSessionProfileInput::new(
            RequestId::new("bw-regression").expect("id"),
            selection,
            WorkingResourceRef::new("workspace.main").expect("ws"),
            None,
            SessionOptions::default(),
        ))
        .expect("bounded workspace session prepares");
    let (server2, state2) = ScriptedAppServer::new(AppServerMode::CompleteTurn);
    let (ws, _, released) = SharedTrackingWorkingResourceService::new();
    let services2 = HostServices::new(ExecutionHostId::new("host.local").expect("host id"))
        .with_task(Arc::new(FakeTaskService::threaded().with_join_on_drop()))
        .with_time(Arc::new(FakeClock::at(10)))
        .with_process(server2)
        .with_working_resource(ws);
    let session2 = block_on(bounded.open_session(services2.clone())).expect("bounded opens");
    let cleanup2 = block_on(session2.close(
        SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(500))),
        services2,
    ));
    assert_eq!(cleanup2, CleanupOutcome::Clean);
    assert!(released.load(Ordering::SeqCst));
    assert_eq!(
        state2.methods(),
        vec!["initialize", "initialized", "thread/start"]
    );
    let start_msg2 = state2
        .messages()
        .into_iter()
        .find(|m| m.get("method").and_then(Value::as_str) == Some("thread/start"))
        .expect("thread/start sent");
    assert_eq!(start_msg2["params"]["approvalPolicy"], json!("never"));
    assert_eq!(start_msg2["params"]["sandbox"], json!("workspace-write"));
}
