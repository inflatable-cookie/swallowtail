//! External-consumer proof for the published Codex native command approval
//! namespace and decision vocabulary.
//!
//! This module compiles inside the `integration` test crate, so it can only
//! see the public API of `swallowtail_adapter_codex`. The consumer helper
//! functions match callbacks and construct decisions strictly through the
//! public accessor and constants; only the scripted peer side speaks raw
//! `codex.app-server` 0.179.0 JSON-RPC wire literals.

use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use swallowtail_adapter_codex::{
    CODEX_CLI_AXIS, CODEX_NATIVE_COMMAND_DECISION_ACCEPT, CODEX_NATIVE_COMMAND_DECISION_CANCEL,
    CODEX_NATIVE_COMMAND_DECISION_DECLINE, CodexModelSelection, CodexPreparationInput,
    CodexPreparationProbe, CodexPreparedDriver, CodexPreparedIntegration, CodexSessionProfileInput,
    codex_app_server_descriptor, codex_bounded_workspace_access_policy,
    codex_native_command_approval_extension, codex_provider_request_extensions, prepare_codex,
};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, InstanceRevision, InterfaceVersionAxis, ModelId,
    ModelRouteId, ModelRouteRevision, ProviderApprovalPolicy, ProviderRequestRepresentation,
    RuntimeReadiness, SupportAuthority,
};
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    ActivityLifecyclePhase, CallbackFailureKind, CallbackId, CallbackPayload, CallbackRequest,
    CallbackRequestKind, CallbackResponse, CallbackResult, CancellationAcknowledgement,
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef, HostServices,
    MonotonicInstant, OperationContent, PreparedAccessEvidence, RequestId, RuntimeEventKind,
    RuntimeTurnId, ScopeId, SessionCleanupRequest, SessionOptions, TerminalStatus, TurnHandle,
    TurnRequest, WorkingResourceRef,
};
use swallowtail_testkit::{
    FakeClock, FakeTaskService, ScratchDir, ScriptedProcess, ScriptedProcessService,
};

const MODEL: &str = "fixture-native-model";
const THREAD: &str = "fixture-native-thread";
const CHECK_CMD: &str = "/usr/bin/touch marker";
const UNSUPPORTED_CODE: &str = "swallowtail.codex.app_server.native_command_approval_unsupported";
const DUPLICATE_CODE: &str = "swallowtail.codex.app_server.callback_unknown_or_duplicate";
const TURN_MISMATCH_CODE: &str = "swallowtail.codex.app_server.callback_turn_mismatch";

fn deadline() -> Deadline {
    Deadline::at(MonotonicInstant::from_ticks(u64::MAX))
}

fn granular_policy() -> Value {
    json!({"granular": {
        "sandbox_approval": false,
        "rules": false,
        "skill_approval": false,
        "request_permissions": false,
        "mcp_elicitations": false
    }})
}

struct NativeFixture {
    _scratch: ScratchDir,
    root: PathBuf,
    executable: ExecutableRef,
    environment: EnvironmentRef,
    working_resource: WorkingResourceRef,
    services: HostServices,
    target: swallowtail_runtime::InstalledExecutableTarget,
}

impl NativeFixture {
    fn new() -> Self {
        let scratch = ScratchDir::new("codex-native-approval-vocab");
        let root = scratch
            .path()
            .canonicalize()
            .expect("canonical scratch dir");
        let host_id = ExecutionHostId::new("host.local").expect("host id");
        let executable = ExecutableRef::new("codex.app-server.fixture").expect("executable ref");
        let environment = EnvironmentRef::new("codex.env.fixture").expect("environment ref");
        let working_resource =
            WorkingResourceRef::new("workspace.native-fixture").expect("working resource ref");
        let (builder, target) = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_installed_executable(
                executable.clone(),
                InterfaceVersionAxis::new(CODEX_CLI_AXIS).expect("axis"),
                root.join("codex-fixture"),
            );
        let builder = builder
            .approve_environment(
                environment.clone(),
                std::iter::empty::<(std::ffi::OsString, std::ffi::OsString)>(),
            )
            .approve_working_resource(working_resource.clone(), &root);
        let services = builder
            .build_services(host_id)
            .services()
            .clone()
            .with_time(Arc::new(FakeClock::default()))
            .with_task(Arc::new(FakeTaskService::threaded()));
        Self {
            _scratch: scratch,
            root,
            executable,
            environment,
            working_resource,
            services,
            target,
        }
    }

    fn profile_input(&self) -> CodexSessionProfileInput {
        CodexSessionProfileInput::new(
            RequestId::new("native-approval-open").expect("request id"),
            CodexModelSelection::new(
                ModelRouteId::new("codex.route").expect("route id"),
                ModelRouteRevision::new("1").expect("route revision"),
                ModelId::new(MODEL).expect("model id"),
            ),
            self.working_resource.clone(),
            None,
            SessionOptions::default(),
        )
    }

    async fn prepare(&self, services: &HostServices) -> CodexPreparedIntegration {
        let profile_id = AccessProfileId::new("codex.local-unauth").expect("profile id");
        let profile = AccessProfile::new(
            profile_id.clone(),
            CredentialMechanism::LocalUnauthenticated,
            EntitlementMetering::LocalCompute,
            EndpointAudience::new("codex-local").expect("audience"),
            SupportAuthority::IntegrationMaintainerSupported,
        );
        let status = AccessStatus::new(
            profile_id,
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            profile.support_authority(),
        );
        let input = CodexPreparationInput::new(
            CodexPreparedDriver::AppServer,
            ConfiguredInstanceId::new("codex.native-fixture").expect("instance id"),
            InstanceRevision::new("1").expect("instance revision"),
            services.execution_host_id().clone(),
            self.target.clone(),
            self.environment.clone(),
            profile,
            PreparedAccessEvidence::caller_asserted(status),
        );
        let probe = CodexPreparationProbe::new(
            RequestId::new("native-approval-probe").expect("request id"),
            ScopeId::new("native-approval-probe").expect("scope id"),
            deadline(),
            DiscoveryCancellation::new(),
        );
        let _ = &self.executable;
        prepare_codex(input, probe, services.clone())
            .await
            .expect("prepare codex 0.179.0")
    }
}

fn version_probe() -> ScriptedProcess {
    ScriptedProcess::new().with_stdout(b"codex-cli 0.179.0\n".to_vec())
}

fn turn_request(id: &str) -> TurnRequest {
    TurnRequest::new(
        RuntimeTurnId::new(id).expect("turn id"),
        OperationContent::new(id).expect("content"),
    )
}

fn match_initial_local_command(request: &CallbackRequest) -> Option<Vec<String>> {
    let CallbackRequestKind::Extension(extension) = request.kind() else {
        return None;
    };
    if extension.namespace() != &codex_native_command_approval_extension() {
        return None;
    }
    let payload: Value = serde_json::from_slice(extension.payload()).expect("valid JSON payload");
    let decisions = payload["decisions"]
        .as_array()
        .expect("decisions array")
        .iter()
        .map(|value| value.as_str().expect("decision string").to_owned())
        .collect();
    Some(decisions)
}

fn decision_response(request: &CallbackRequest, decision: &str) -> CallbackResponse {
    raw_response(request, &json!({ "decision": decision }).to_string())
}

fn raw_response(request: &CallbackRequest, payload: &str) -> CallbackResponse {
    CallbackResponse::for_request(
        request,
        CallbackResult::Success(
            CallbackPayload::new(payload.as_bytes().to_vec(), 256).expect("bounded payload"),
        ),
    )
}

async fn settle(mut turn: Box<dyn TurnHandle>) -> TerminalStatus {
    let status = turn
        .take_terminal_outcome()
        .expect("terminal outcome")
        .await
        .status()
        .clone();
    turn.close().await;
    status
}

fn push(process: &ScriptedProcess, frame: Value) {
    process.push_stdout(format!("{frame}\n").into_bytes());
}

fn reply(process: &ScriptedProcess, request: &Value, result: Value) {
    push(process, json!({"id": request["id"], "result": result}));
}

fn finish_turn(process: &ScriptedProcess, turn: &str, text: &str) {
    push(
        process,
        json!({
            "method": "item/completed",
            "params": {
                "threadId": THREAD,
                "turnId": turn,
                "completedAtMs": 1,
                "item": {"id": "msg", "type": "agentMessage", "text": text}
            }
        }),
    );
    terminal(process, turn, "completed");
}

fn terminal(process: &ScriptedProcess, turn: &str, status: &str) {
    push(
        process,
        json!({
            "method": "turn/completed",
            "params": {
                "threadId": THREAD,
                "turn": {"id": turn, "items": [], "status": status}
            }
        }),
    );
}

fn scripted_peer(root: PathBuf, send_retry_approval: bool) -> ScriptedProcess {
    let marker = root.join("marker");
    ScriptedProcess::new()
        .with_open_output()
        .with_close_output_on_stop()
        .with_on_write_stdin(move |bytes, process| {
            let request: Value = serde_json::from_slice(bytes).expect("valid JSON-RPC frame");
            let params = &request["params"];
            match request["method"].as_str() {
                Some("initialize") => reply(
                    process,
                    &request,
                    json!({"userAgent": "codex-app-server/0.179.0"}),
                ),
                Some("initialized") => {}
                Some("account/read") => reply(
                    process,
                    &request,
                    json!({
                        "account": null,
                        "userId": null,
                        "workspaceRouting": null,
                        "requiresOpenaiAuth": true
                    }),
                ),
                Some("getAuthStatus") => reply(
                    process,
                    &request,
                    json!({
                        "authMethod": null,
                        "authToken": null,
                        "requiresOpenaiAuth": true
                    }),
                ),
                Some("thread/start") => reply(
                    process,
                    &request,
                    json!({
                        "thread": {"id": THREAD},
                        "cwd": root,
                        "runtimeWorkspaceRoots": [root],
                        "instructionSources": [],
                        "model": MODEL,
                        "approvalPolicy": granular_policy(),
                        "approvalsReviewer": "user",
                        "sandbox": {
                            "type": "workspaceWrite",
                            "writableRoots": [],
                            "networkAccess": false,
                            "excludeSlashTmp": true,
                            "excludeTmpdirEnvVar": true
                        }
                    }),
                ),
                Some("turn/start") => {
                    let turn = params["input"][0]["text"].as_str().expect("turn text");
                    reply(process, &request, json!({"turn": {"id": turn}}));
                    let (id, available) = match turn {
                        "deny" => (
                            json!(17),
                            json!(["accept", "acceptForSession", "decline", "cancel"]),
                        ),
                        "cancel-decision" => (json!("17"), json!(["decline", "cancel"])),
                        "accept" => (json!(23), json!(["accept", "decline", "cancel"])),
                        "resolved" => (json!("resolve-id"), json!(["accept", "decline", "cancel"])),
                        "interrupt" => (
                            json!("interrupt-id"),
                            json!(["accept", "decline", "cancel"]),
                        ),
                        "retry" => (json!("retry-id"), json!(["accept", "decline", "cancel"])),
                        other => panic!("unexpected turn {other}"),
                    };
                    let mut approval = json!({
                        "threadId": THREAD,
                        "turnId": turn,
                        "itemId": format!("item-{turn}"),
                        "startedAtMs": 1,
                        "kind": "command",
                        "command": CHECK_CMD,
                        "cwd": root,
                        "environmentId": "local",
                        "availableDecisions": available
                    });
                    if send_retry_approval {
                        approval["approvalId"] = json!("retry-attempt-1");
                    }
                    push(
                        process,
                        json!({
                            "id": id,
                            "method": "item/commandExecution/requestApproval",
                            "params": approval
                        }),
                    );
                }
                Some("turn/interrupt") => {
                    reply(process, &request, json!({}));
                    terminal(process, "interrupt", "interrupted");
                }
                None => match &request["id"] {
                    id if *id == json!(17) => {
                        assert!(id.is_i64(), "expected signed integer JSON-RPC ID");
                        assert_eq!(request["result"], json!({"decision": "decline"}));
                        assert!(!marker.exists());
                        finish_turn(process, "deny", "declined");
                    }
                    id if *id == json!("17") => {
                        assert!(id.is_string(), "expected text JSON-RPC ID");
                        assert_eq!(request["result"], json!({"decision": "cancel"}));
                        assert!(!marker.exists());
                        finish_turn(process, "cancel-decision", "cancelled");
                    }
                    id if *id == json!(23) => {
                        assert!(id.is_i64(), "expected signed integer JSON-RPC ID");
                        assert_eq!(request["result"], json!({"decision": "accept"}));
                        fs::write(&marker, b"accepted").expect("write marker");
                        finish_turn(process, "accept", "accepted");
                    }
                    id if *id == json!("interrupt-id") || *id == json!("retry-id") => {
                        assert!(request.get("error").is_some());
                        assert!(request.get("result").is_none());
                    }
                    other => panic!("unexpected peer response {other}"),
                },
                other => panic!("unexpected RPC {other:?}"),
            }
            Ok(())
        })
}

#[test]
fn descriptor_and_bounded_policy_keep_native_command_approval_separate() {
    let namespace = codex_native_command_approval_extension();
    assert!(codex_app_server_descriptor().supports_extension(&namespace));
    assert!(!codex_provider_request_extensions().contains(&namespace));

    let bounded = codex_bounded_workspace_access_policy();
    assert!(
        !bounded
            .provider_requests()
            .exchanged_extensions()
            .any(|value| value == &namespace)
    );
    assert!(
        !bounded
            .provider_requests()
            .observed_extensions()
            .any(|value| value == &namespace)
    );

    let decisions = [
        CODEX_NATIVE_COMMAND_DECISION_ACCEPT,
        CODEX_NATIVE_COMMAND_DECISION_DECLINE,
        CODEX_NATIVE_COMMAND_DECISION_CANCEL,
    ];
    for (index, left) in decisions.iter().enumerate() {
        assert!(!left.is_empty());
        for right in &decisions[index + 1..] {
            assert_ne!(left, right);
        }
    }

    let fixture = NativeFixture::new();
    let processes = Arc::new(ScriptedProcessService::with_processes([version_probe()]));
    let services = fixture.services.clone().with_process(processes);
    block_on(async {
        let integration = fixture.prepare(&services).await;
        let never = integration
            .prepare_trusted_project_session(fixture.profile_input(), ProviderApprovalPolicy::Never)
            .expect("never policy");
        assert!(
            never
                .request()
                .access_policy()
                .provider_requests()
                .exchanged_extensions()
                .next()
                .is_none()
        );
        let mediated = integration
            .prepare_trusted_project_session(
                fixture.profile_input(),
                ProviderApprovalPolicy::ConsumerMediated,
            )
            .expect("mediated policy");
        let exchanged: Vec<_> = mediated
            .request()
            .access_policy()
            .provider_requests()
            .exchanged_extensions()
            .collect();
        assert_eq!(exchanged, vec![&namespace]);
    });
}

#[test]
fn external_consumer_matches_and_answers_native_command_approval_without_protocol_literals() {
    let fixture = NativeFixture::new();
    let marker = fixture.root.join("marker");
    let peer = scripted_peer(fixture.root.clone(), false);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        peer.clone(),
    ]));
    let services = fixture.services.clone().with_process(processes);

    block_on(async {
        let integration = fixture.prepare(&services).await;
        let prepared = integration
            .prepare_trusted_project_session(
                fixture.profile_input(),
                ProviderApprovalPolicy::ConsumerMediated,
            )
            .expect("prepare trusted project session");
        let mut session = prepared
            .open_session(services.clone())
            .await
            .expect("open session");

        // 1. Denial with signed integer typed ID; duplicate reply fails.
        let mut deny_turn = session
            .start_turn(turn_request("deny"), services.clone())
            .await
            .expect("start deny turn");
        let mut deny_callbacks = deny_turn.take_callbacks().expect("callbacks");
        let mut deny_requests = deny_callbacks.take_requests().expect("requests");
        let deny_request = deny_requests.next().await.expect("item").expect("ok");
        assert_eq!(
            deny_request
                .provider_request_ref()
                .expect("provider ref")
                .representation(),
            ProviderRequestRepresentation::SignedInteger
        );
        let offered = match_initial_local_command(&deny_request).expect("matched namespace");
        assert_eq!(
            offered,
            vec![
                CODEX_NATIVE_COMMAND_DECISION_ACCEPT,
                CODEX_NATIVE_COMMAND_DECISION_DECLINE,
                CODEX_NATIVE_COMMAND_DECISION_CANCEL,
            ]
        );
        let deny_responder = deny_callbacks.responder();
        let stale_prior = decision_response(&deny_request, CODEX_NATIVE_COMMAND_DECISION_DECLINE);
        deny_responder
            .respond(stale_prior.clone())
            .await
            .expect("decline accepted");
        let duplicate = deny_responder
            .respond(stale_prior.clone())
            .await
            .expect_err("duplicate rejected");
        assert_eq!(duplicate.diagnostic().code(), DUPLICATE_CODE);
        assert_eq!(settle(deny_turn).await, TerminalStatus::Completed);
        assert!(!marker.exists());

        // 2. Text typed ID with accept omitted: reject unoffered, malformed,
        //    stale, and foreign responses; accept offered cancel decision.
        let mut cancel_turn = session
            .start_turn(turn_request("cancel-decision"), services.clone())
            .await
            .expect("start cancel-decision turn");
        let mut cancel_callbacks = cancel_turn.take_callbacks().expect("callbacks");
        let mut cancel_requests = cancel_callbacks.take_requests().expect("requests");
        let cancel_request = cancel_requests.next().await.expect("item").expect("ok");
        assert_eq!(
            cancel_request
                .provider_request_ref()
                .expect("provider ref")
                .representation(),
            ProviderRequestRepresentation::Text
        );
        let offered = match_initial_local_command(&cancel_request).expect("matched namespace");
        assert_eq!(
            offered,
            vec![
                CODEX_NATIVE_COMMAND_DECISION_DECLINE,
                CODEX_NATIVE_COMMAND_DECISION_CANCEL,
            ]
        );
        let responder = cancel_callbacks.responder();

        // Unoffered decision.
        let unoffered = responder
            .respond(decision_response(
                &cancel_request,
                CODEX_NATIVE_COMMAND_DECISION_ACCEPT,
            ))
            .await
            .expect_err("unoffered accept rejected");
        assert_eq!(unoffered.diagnostic().code(), UNSUPPORTED_CODE);

        // Malformed and wider decisions.
        for bad in [
            "not-json",
            "{}",
            r#"{"decision": 123}"#,
            r#"{"decision": "acceptForSession"}"#,
            r#"{"decision": "decline", "grantRoot": "/"}"#,
            r#"{"decision": {"acceptWithExecpolicyAmendment": []}}"#,
        ] {
            let err = responder
                .respond(raw_response(&cancel_request, bad))
                .await
                .expect_err("malformed decision rejected");
            assert_eq!(err.diagnostic().code(), UNSUPPORTED_CODE, "payload: {bad}");
        }
        let non_success = responder
            .respond(CallbackResponse::for_request(
                &cancel_request,
                CallbackResult::Failure {
                    kind: CallbackFailureKind::ConsumerFailed,
                    detail: None,
                },
            ))
            .await
            .expect_err("non-success callback result rejected");
        assert_eq!(non_success.diagnostic().code(), UNSUPPORTED_CODE);

        // Stale prior response.
        let stale = responder
            .respond(stale_prior)
            .await
            .expect_err("stale response rejected");
        assert_eq!(stale.diagnostic().code(), DUPLICATE_CODE);

        // Foreign turn ID with live callback ID.
        let foreign_turn = responder
            .respond(CallbackResponse::new(
                cancel_request.callback_id().clone(),
                RuntimeTurnId::new("foreign-turn").expect("foreign turn id"),
                CallbackResult::Success(
                    CallbackPayload::new(
                        json!({ "decision": CODEX_NATIVE_COMMAND_DECISION_CANCEL })
                            .to_string()
                            .into_bytes(),
                        256,
                    )
                    .expect("bounded payload"),
                ),
            ))
            .await
            .expect_err("foreign turn rejected");
        assert_eq!(foreign_turn.diagnostic().code(), TURN_MISMATCH_CODE);

        // Foreign callback ID with live turn ID.
        let foreign_callback = responder
            .respond(CallbackResponse::new(
                CallbackId::new("foreign-callback").expect("foreign callback id"),
                cancel_request.turn_id().expect("turn id").clone(),
                CallbackResult::Success(
                    CallbackPayload::new(
                        json!({ "decision": CODEX_NATIVE_COMMAND_DECISION_CANCEL })
                            .to_string()
                            .into_bytes(),
                        256,
                    )
                    .expect("bounded payload"),
                ),
            ))
            .await
            .expect_err("foreign callback rejected");
        assert_eq!(foreign_callback.diagnostic().code(), DUPLICATE_CODE);

        // Offered cancel decision succeeds.
        responder
            .respond(decision_response(
                &cancel_request,
                CODEX_NATIVE_COMMAND_DECISION_CANCEL,
            ))
            .await
            .expect("offered cancel accepted");
        assert_eq!(settle(cancel_turn).await, TerminalStatus::Completed);
        assert!(!marker.exists());

        // 3. Accept decision with signed integer typed ID creates marker.
        let mut accept_turn = session
            .start_turn(turn_request("accept"), services.clone())
            .await
            .expect("start accept turn");
        let mut accept_callbacks = accept_turn.take_callbacks().expect("callbacks");
        let mut accept_requests = accept_callbacks.take_requests().expect("requests");
        let accept_request = accept_requests.next().await.expect("item").expect("ok");
        assert_eq!(
            accept_request
                .provider_request_ref()
                .expect("provider ref")
                .representation(),
            ProviderRequestRepresentation::SignedInteger
        );
        assert!(match_initial_local_command(&accept_request).is_some());
        accept_callbacks
            .responder()
            .respond(decision_response(
                &accept_request,
                CODEX_NATIVE_COMMAND_DECISION_ACCEPT,
            ))
            .await
            .expect("accept succeeds");
        assert_eq!(settle(accept_turn).await, TerminalStatus::Completed);
        assert!(marker.is_file());

        // 4. serverRequest/resolved invalidates pending callback.
        let mut resolved_turn = session
            .start_turn(turn_request("resolved"), services.clone())
            .await
            .expect("start resolved turn");
        let mut resolved_callbacks = resolved_turn.take_callbacks().expect("callbacks");
        let mut resolved_requests = resolved_callbacks.take_requests().expect("requests");
        let resolved_request = resolved_requests.next().await.expect("item").expect("ok");
        assert!(match_initial_local_command(&resolved_request).is_some());
        push(
            &peer,
            json!({
                "method": "serverRequest/resolved",
                "params": {"threadId": THREAD, "requestId": "resolve-id"}
            }),
        );
        let mut events = resolved_turn.take_events().expect("events");
        loop {
            let event = events.next().await.expect("event").expect("ok");
            if let RuntimeEventKind::Activity(activity) = event.kind()
                && activity.phase() == ActivityLifecyclePhase::Completed
            {
                break;
            }
        }
        let resolved_err = resolved_callbacks
            .responder()
            .respond(decision_response(
                &resolved_request,
                CODEX_NATIVE_COMMAND_DECISION_ACCEPT,
            ))
            .await
            .expect_err("resolved request rejected");
        assert_eq!(resolved_err.diagnostic().code(), DUPLICATE_CODE);
        terminal(&peer, "resolved", "completed");
        assert_eq!(settle(resolved_turn).await, TerminalStatus::Completed);

        // 5. Turn interruption expires pending callback.
        let mut interrupt_turn = session
            .start_turn(turn_request("interrupt"), services.clone())
            .await
            .expect("start interrupt turn");
        let mut interrupt_callbacks = interrupt_turn.take_callbacks().expect("callbacks");
        let mut interrupt_requests = interrupt_callbacks.take_requests().expect("requests");
        let interrupt_request = interrupt_requests.next().await.expect("item").expect("ok");
        assert!(match_initial_local_command(&interrupt_request).is_some());
        assert_eq!(
            interrupt_turn
                .cancellation()
                .request()
                .await
                .expect("cancel"),
            CancellationAcknowledgement::Requested
        );
        let interrupt_err = interrupt_callbacks
            .responder()
            .respond(decision_response(
                &interrupt_request,
                CODEX_NATIVE_COMMAND_DECISION_ACCEPT,
            ))
            .await
            .expect_err("cancelled turn rejects answer");
        assert_eq!(
            interrupt_err.diagnostic().code(),
            "swallowtail.codex.app_server.callback_closed"
        );
        assert_eq!(settle(interrupt_turn).await, TerminalStatus::Cancelled);

        peer.close_output();
        assert_eq!(
            session
                .close(SessionCleanupRequest::new(deadline()), services.clone())
                .await,
            CleanupOutcome::Clean
        );
    });
}

#[test]
fn provider_retry_with_approval_id_is_refused_without_callback() {
    let fixture = NativeFixture::new();
    let marker = fixture.root.join("marker");
    let peer = scripted_peer(fixture.root.clone(), true);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        peer.clone(),
    ]));
    let services = fixture.services.clone().with_process(processes);

    block_on(async {
        let integration = fixture.prepare(&services).await;
        let prepared = integration
            .prepare_trusted_project_session(
                fixture.profile_input(),
                ProviderApprovalPolicy::ConsumerMediated,
            )
            .expect("prepare trusted project session");
        let mut session = prepared
            .open_session(services.clone())
            .await
            .expect("open session");
        let mut turn = session
            .start_turn(turn_request("retry"), services.clone())
            .await
            .expect("start retry turn");
        let mut callbacks = turn.take_callbacks().expect("callbacks");
        assert!(
            callbacks
                .take_requests()
                .expect("requests")
                .next()
                .await
                .is_none()
        );
        let TerminalStatus::RuntimeFailed(diagnostic) = settle(turn).await else {
            panic!("expected retry approval refusal");
        };
        assert_eq!(diagnostic.code(), UNSUPPORTED_CODE);
        assert!(!marker.exists());
        peer.close_output();
        assert_eq!(
            session
                .close(SessionCleanupRequest::new(deadline()), services.clone())
                .await,
            CleanupOutcome::Clean
        );
    });
}
