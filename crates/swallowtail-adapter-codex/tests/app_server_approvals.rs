use super::app_server_workspace::host_services_with_root;
use crate::exec_suite::prepared_profiles::{model, prepared};
use crate::support::app_server::{
    AppServerState, ApprovalKind, ApprovalScenario, ApprovalTiming, ScriptedAppServer,
};
use crate::support::{close_session, working_resource};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use swallowtail_adapter_codex::{
    CodexPreparedDriver, CodexPreparedSessionKind, CodexSessionProfileInput,
    codex_approval_request_extension,
};
use swallowtail_core::{
    ExternalNetworkPolicy, ExternalSearchPolicy, ProviderApprovalPolicy, ProviderRequestRef,
};
use swallowtail_runtime::{
    CallbackPayload, CallbackRequestKind, CallbackResponse, CallbackResult,
    CancellationAcknowledgement, CleanupOutcome, Deadline, MonotonicInstant, OperationContent,
    RequestId, RuntimeTurnId, SessionOptions, TerminalStatus, TurnHandle, TurnRequest,
};
use swallowtail_testkit::{FakeClock, RecordingHostServices, ScratchDir};

#[test]
fn command_execution_approvals_fail_closed() {
    assert_approval_cases(ApprovalKind::CommandExecution);
}

#[test]
fn file_change_approvals_fail_closed() {
    assert_approval_cases(ApprovalKind::FileChange);
}

fn assert_approval_cases(kind: ApprovalKind) {
    use ApprovalTiming::{ActiveTurn, AfterCompletion, DuringInterrupt, WrongThread, WrongTurn};
    use CodexPreparedSessionKind::{BoundedWorkspace, ReadOnly};

    for (profile, timing, error_code, failure) in [
        (BoundedWorkspace, ActiveTurn, -32001, None),
        (ReadOnly, ActiveTurn, -32601, Some("callback_unsupported")),
        (
            BoundedWorkspace,
            WrongThread,
            -32601,
            Some("session_id_mismatch"),
        ),
        (
            BoundedWorkspace,
            WrongTurn,
            -32601,
            Some("turn_id_mismatch"),
        ),
        (BoundedWorkspace, DuringInterrupt, -32601, None),
        (BoundedWorkspace, AfterCompletion, -32602, None),
    ] {
        let scenario = ApprovalScenario::Request(kind, timing);
        run_fixture(
            profile,
            scenario,
            |turn, state, _| {
                if timing == DuringInterrupt {
                    assert_eq!(
                        block_on(turn.cancellation().request()).expect("cancel fixture turn"),
                        CancellationAcknowledgement::Requested
                    );
                }
                let terminal = block_on(turn.take_terminal_outcome().expect("fixture outcome"));
                if let Some(failure) = failure {
                    let TerminalStatus::RuntimeFailed(diagnostic) = terminal.status() else {
                        panic!("expected rejection of {kind:?} {timing:?}, got {terminal:?}");
                    };
                    assert_eq!(
                        diagnostic.code(),
                        format!("swallowtail.codex.app_server.{failure}")
                    );
                } else {
                    match timing {
                        ActiveTurn => {
                            assert_observed_and_stale_reply_refused(kind, turn, terminal.status())
                        }
                        DuringInterrupt => {
                            assert_eq!(terminal.status(), &TerminalStatus::Cancelled)
                        }
                        AfterCompletion => {
                            assert_eq!(terminal.status(), &TerminalStatus::Completed)
                        }
                        WrongThread | WrongTurn => unreachable!("mismatches fail the turn"),
                    }
                }

                if profile == ReadOnly {
                    assert!(turn.take_callbacks().is_none());
                } else if timing != ActiveTurn {
                    let mut callbacks = turn.take_callbacks().expect("bounded callback stream");
                    let mut requests = callbacks.take_requests().expect("fixture requests");
                    assert!(block_on(requests.next()).is_none());
                }

                // Completion can reach the host before the reader sees a late request.
                state.wait_for_message(|message| message["id"] == kind.request_id());
            },
            |messages| {
                let replies: Vec<_> = messages
                    .iter()
                    .filter(|message| message.get("method").is_none())
                    .collect();
                assert_eq!(replies.len(), 1, "{kind:?} {timing:?} replies: {replies:?}");
                assert_eq!(replies[0]["id"], kind.request_id());
                assert_eq!(replies[0]["error"]["code"], error_code);
                assert!(replies[0].get("result").is_none());
                let interrupts: Vec<_> = messages
                    .iter()
                    .filter(|message| message["method"] == "turn/interrupt")
                    .collect();
                if (profile, timing) == (BoundedWorkspace, ActiveTurn) || timing == DuringInterrupt
                {
                    assert_eq!(interrupts.len(), 1);
                    assert_eq!(
                        interrupts[0]["params"],
                        json!({
                            "threadId": "thread-provider-new",
                            "turnId": "turn-provider-1"
                        })
                    );
                } else {
                    assert!(interrupts.is_empty());
                }
            },
        );
    }
}

fn assert_observed_and_stale_reply_refused(
    kind: ApprovalKind,
    turn: &mut dyn TurnHandle,
    status: &TerminalStatus,
) {
    let TerminalStatus::ProviderRequestObserved(observation) = status else {
        panic!("expected {kind:?} observation, got {status:?}");
    };
    let mut callbacks = turn.take_callbacks().expect("observation stream");
    let mut requests = callbacks.take_requests().expect("fixture requests");
    let request = block_on(requests.next())
        .expect("observed request")
        .expect("valid request");
    let CallbackRequestKind::Extension(extension) = request.kind() else {
        panic!("approval must be an extension observation");
    };
    assert_eq!(extension.namespace(), &codex_approval_request_extension());
    let params: Value =
        serde_json::from_slice(extension.payload()).expect("fixture request params");
    assert_eq!(params["itemId"], kind.item_id());
    assert_eq!(params["threadId"], "thread-provider-new");
    assert_eq!(params["turnId"], "turn-provider-1");
    assert_eq!(observation.callback_id(), request.callback_id());
    assert_eq!(observation.namespace(), extension.namespace());
    assert_eq!(
        Some(observation.provider_request_ref()),
        request.provider_request_ref()
    );
    let expected_ref = match kind {
        ApprovalKind::CommandExecution => {
            ProviderRequestRef::new("command-approval-request").unwrap()
        }
        ApprovalKind::FileChange => ProviderRequestRef::from_signed_integer(900),
    };
    assert_eq!(observation.provider_request_ref(), &expected_ref);
    assert!(!format!("{request:?}").contains("private fixture approval body"));
    assert!(block_on(requests.next()).is_none());

    let stale = CallbackResponse::new(
        request.callback_id().clone(),
        request.turn_id().expect("observed request turn").clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"decision":"accept"}"#.to_vec(), 32).unwrap(),
        ),
    );
    let error = block_on(callbacks.responder().respond(stale)).expect_err("stale accept must fail");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.app_server.callback_closed"
    );
}

#[cfg(unix)]
#[test]
fn simulated_workspace_command_and_edit_complete_without_approval() {
    run_fixture(
        CodexPreparedSessionKind::BoundedWorkspace,
        ApprovalScenario::OrdinaryWorkspaceWork,
        |turn, _, root| {
            let terminal = block_on(turn.take_terminal_outcome().expect("fixture outcome"));
            assert_eq!(terminal.status(), &TerminalStatus::Completed);
            let mut callbacks = turn.take_callbacks().expect("bounded callback stream");
            let mut requests = callbacks.take_requests().expect("fixture requests");
            assert!(block_on(requests.next()).is_none());
            assert_eq!(
                fs::read_to_string(root.join("cli.marker")).unwrap(),
                "ran\n"
            );
            assert_eq!(
                fs::read_to_string(root.join("edit.marker")).unwrap(),
                "after\n"
            );
        },
        |messages| {
            let methods = messages
                .iter()
                .map(|message| message["method"].as_str().expect("no callback reply"))
                .collect::<Vec<_>>();
            assert_eq!(
                methods,
                ["initialize", "initialized", "thread/start", "turn/start"]
            );
        },
    );
}

fn run_fixture(
    profile: CodexPreparedSessionKind,
    scenario: ApprovalScenario,
    check_turn: impl FnOnce(&mut dyn TurnHandle, &AppServerState, &Path),
    check_messages: impl FnOnce(&[Value]),
) {
    let scratch = ScratchDir::new("codex-approval");
    let root = scratch.path().join("workspace");
    let grant_marker = scratch.path().join("approval-grant.marker");
    fs::create_dir(&root).expect("create fixture workspace");
    fs::write(root.join("edit.marker"), "before\n").expect("seed fixture edit");

    let recording = RecordingHostServices::default();
    let prepared = prepared(CodexPreparedDriver::AppServer, "0.174.0", &recording, true);
    let input = CodexSessionProfileInput::new(
        RequestId::new("approval-fixture").unwrap(),
        model(),
        working_resource(),
        None,
        SessionOptions::default(),
    );
    let session = match profile {
        CodexPreparedSessionKind::ReadOnly => prepared.prepare_read_only_session(input),
        CodexPreparedSessionKind::BoundedWorkspace => {
            prepared.prepare_bounded_workspace_session(input)
        }
    }
    .expect("prepare fixture route");
    let policy = session.request().access_policy();
    assert_eq!(policy.approval_policy(), ProviderApprovalPolicy::Never);
    assert_eq!(policy.external_network(), ExternalNetworkPolicy::Denied);
    assert_eq!(policy.external_search(), ExternalSearchPolicy::Disabled);

    let (process, state) = ScriptedAppServer::approval_fixture(&root, &grant_marker, scenario);
    let root_text = root.to_str().expect("fixture path uses UTF-8");
    let services =
        host_services_with_root(process, root_text).with_time(Arc::new(FakeClock::default()));
    let mut session =
        block_on(session.open_session(services.clone())).expect("open fixture session");
    let mut turn = block_on(
        session.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("fixture-turn").unwrap(),
                OperationContent::new("Run fixture scenario").unwrap(),
            )
            .with_deadline(Deadline::at(MonotonicInstant::from_ticks(200))),
            services.clone(),
        ),
    )
    .expect("start fixture turn");

    check_turn(turn.as_mut(), &state, &root);
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert!(state.waited());
    assert!(!fs::exists(grant_marker).expect("check isolated grant marker"));

    let messages = state.messages();
    let thread = params_for(&messages, "thread/start");
    let turn = params_for(&messages, "turn/start");
    assert_eq!(thread["approvalPolicy"], "never");
    assert!(turn.get("approvalPolicy").is_none());
    match profile {
        CodexPreparedSessionKind::ReadOnly => {
            assert_eq!(thread["sandbox"], "read-only");
            assert!(thread.get("cwd").is_none());
            assert!(thread.get("runtimeWorkspaceRoots").is_none());
            assert!(turn.get("sandboxPolicy").is_none());
        }
        CodexPreparedSessionKind::BoundedWorkspace => {
            assert_eq!(thread["sandbox"], "workspace-write");
            assert_eq!(thread["cwd"], root_text);
            assert_eq!(thread["runtimeWorkspaceRoots"], json!([root_text]));
            assert_eq!(
                turn["sandboxPolicy"],
                json!({
                    "type": "workspaceWrite",
                    "writableRoots": [root_text],
                    "networkAccess": false,
                    "excludeSlashTmp": true,
                    "excludeTmpdirEnvVar": true,
                })
            );
        }
    }
    check_messages(&messages);
}

fn params_for<'a>(messages: &'a [Value], method: &str) -> &'a Value {
    &messages
        .iter()
        .find(|message| message["method"] == method)
        .expect("fixture method sent")["params"]
}
