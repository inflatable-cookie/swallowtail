//! Executable regressions for the Codex `0.179.0` post-resume dynamic-tool
//! editing boundary (Contract 013).
//!
//! Covers:
//! 1. Smallest supported `0.179.0` continuation on the actual conversation
//!    (`thread/resume` with `excludeTurns: true`, no history replay, no silent
//!    new thread) using existing explicit `with_user_input_exchange()`
//!    callbacks while still refusing dynamic-tool redeclaration, cross-policy
//!    bounded resume, and unsolicited former `item/tool/call` requests.
//! 2. Fail-closed contract verification distinguishing provider session memory,
//!    persisted rollout definitions, and proven host authority across exact
//!    session, thread, root, lease, host, provider, model, policy, and full
//!    tool-definition identity, fresh host authorization with no carryover,
//!    and revocation on drift.

use super::super::{Fixture, deadline, selection};
use super::{
    DRAFT, INITIAL, MODEL, THREAD, TOOL, author, close, peer, prepare, profile_input,
    prove_trusted_refusal, settle, turn_request, version_probe,
};
use crate::rpc::RpcConnection;
use crate::workspace_discovery::WorkspaceDiscovery;
use futures_executor::block_on;
use futures_util::{StreamExt, join};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use swallowtail_core::{ExecutionHostId, SessionAccessPolicy};
use swallowtail_runtime::{
    CallbackRequestKind, CallbackResponse, CallbackResult, CleanupOutcome, HarnessQuestionId,
    HarnessQuestionOptionId, HarnessUserInputAnswer, HarnessUserInputResponse, RequestId,
    ResourceLease, TerminalStatus, WorkingResourceRef,
};
use swallowtail_testkit::{FakeTaskService, ScriptedProcess, ScriptedProcessService};

#[test]
fn post_resume_continuation_uses_explicit_user_input_and_rejects_unsolicited_tool_calls() {
    let fixture = Fixture::at_cwd(".");
    let draft = fixture.root.join(DRAFT);
    fs::write(&draft, INITIAL).unwrap();

    let trusted_probe = peer::preflight();
    let trusted_open = peer::preflight();
    let initial = continuation_peer(&fixture, false);
    let resumed = continuation_peer(&fixture, true);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        trusted_probe.clone(),
        trusted_open.clone(),
        version_probe(),
        initial.clone(),
        resumed.clone(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));

    block_on(async {
        // MP-06 Unverified refusal remains intact alongside continuation tests.
        prove_trusted_refusal(&fixture, &services, &trusted_probe, &trusted_open).await;

        let integration = prepare(&services, false).await;
        let prepared_with_tools = integration
            .prepare_read_only_session(profile_input(&fixture, true).with_user_input_exchange())
            .unwrap();
        let mut session = prepared_with_tools
            .open_session(services.clone())
            .await
            .unwrap();
        let binding = session.resume_binding().unwrap().clone();
        assert_eq!(binding.provider_session_ref().as_provider_value(), THREAD);

        let edited = "# Draft\n\nSame-session edit.\n";
        author(&fixture, &mut *session, &services, "draft", edited, None).await;
        assert_eq!(fs::read_to_string(&draft).unwrap(), edited);
        initial.close_output();
        close(session, &services).await;
        assert_eq!(peer::turns(&initial), ["draft"]);

        let launches_before_resume = processes.start_count();
        // Redeclaring tools on resume fails before launch.
        let tool_refusal = prepared_with_tools
            .resume_session(
                RequestId::new("resume-redeclare-tools").unwrap(),
                binding.clone(),
                services.clone(),
            )
            .err()
            .unwrap();
        assert_eq!(
            tool_refusal.diagnostic().safe().code(),
            "swallowtail.codex.preparation.resume_tools_unsupported"
        );
        assert_eq!(processes.start_count(), launches_before_resume);

        // Cross-policy bounded resume of a read-only binding fails before launch.
        let bounded = integration
            .prepare_bounded_workspace_session(
                profile_input(&fixture, false).with_user_input_exchange(),
            )
            .unwrap();
        let policy_refusal = bounded
            .resume_session(
                RequestId::new("resume-bounded-mismatch").unwrap(),
                binding.clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            policy_refusal.diagnostic().code(),
            "swallowtail.codex.app_server.resume_binding_mismatch"
        );
        assert_eq!(processes.start_count(), launches_before_resume);

        // Smallest supported continuation: tool-free read-only resume on the
        // same conversation with explicit typed user-input exchange.
        let tool_free_exchange = integration
            .prepare_read_only_session(profile_input(&fixture, false).with_user_input_exchange())
            .unwrap();
        let mut attached = tool_free_exchange
            .resume_session(
                RequestId::new("resume-user-input-continuation").unwrap(),
                binding,
                services.clone(),
            )
            .unwrap()
            .await
            .unwrap();
        assert_eq!(
            attached.provider_session_ref().unwrap().as_provider_value(),
            THREAD
        );

        // Turn 1 after resume: explicit typed user-input callback succeeds on
        // the resumed conversation without granting file-editing authority.
        let mut clarify = attached
            .start_turn(turn_request("clarify-after-resume"), services.clone())
            .await
            .unwrap();
        let mut callbacks = clarify.take_callbacks().unwrap();
        let mut requests = callbacks.take_requests().unwrap();
        let responder = callbacks.responder();
        let answer_question = async {
            let request = requests.next().await.unwrap().unwrap();
            let CallbackRequestKind::HarnessUserInput(question) = request.kind() else {
                panic!("expected typed user input, got {:?}", request.kind());
            };
            assert_eq!(question.questions().len(), 1);
            let answer = HarnessUserInputResponse::new(
                [HarnessUserInputAnswer::selected(
                    HarnessQuestionId::new("next_step").unwrap(),
                    [HarnessQuestionOptionId::new("Keep reviewed draft").unwrap()],
                    None,
                )],
                16,
                64 * 1024,
            )
            .unwrap();
            responder
                .respond(CallbackResponse::for_request(
                    &request,
                    CallbackResult::UserInput(answer),
                ))
                .await
                .unwrap();
            assert!(requests.next().await.is_none());
        };
        let ((outcome, _), ()) = join!(settle(clarify), answer_question);
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(
            outcome.output().unwrap().as_str(),
            "Continuation recorded without editing."
        );
        assert_eq!(fs::read_to_string(&draft).unwrap(), edited);

        // Turn 2 after resume: an unsolicited call to the former dynamic tool
        // (modeling Codex 0.179.0 restoring SessionMeta.dynamic_tools into
        // live session memory) is refused and preserves the file.
        let mut unsolicited = attached
            .start_turn(turn_request("edit-after-resume"), services.clone())
            .await
            .unwrap();
        let mut callbacks = unsolicited.take_callbacks().unwrap();
        let mut requests = callbacks.take_requests().unwrap();
        let ((end, _), received) = join!(settle(unsolicited), requests.next());
        assert!(received.is_none());
        assert!(
            matches!(
                end.status(),
                TerminalStatus::RuntimeFailed(diagnostic)
                if diagnostic.code() == "swallowtail.codex.app_server.callback_tool_undeclared"
            ),
            "{:?}",
            end.status()
        );
        assert!(end.output().is_none());
        assert_eq!(fs::read_to_string(&draft).unwrap(), edited);

        resumed.close_output();
        close(attached, &services).await;
    });

    assert_eq!(
        peer::methods(&resumed),
        [
            "initialize",
            "initialized",
            "thread/resume",
            "turn/start",
            "turn/start"
        ]
    );
    assert_eq!(
        peer::turns(&resumed),
        ["clarify-after-resume", "edit-after-resume"]
    );
    assert_eq!(initial.wait_calls(), 1);
    assert_eq!(resumed.wait_calls(), 1);
    fixture.release();
}

#[test]
fn post_resume_dynamic_tool_rebinding_contract_enforces_exact_identity_fresh_auth_and_drift_revocation()
 {
    let fixture = Fixture::at_cwd(".");
    let other_fixture = Fixture::at_cwd(".");
    let services = fixture
        .services
        .clone()
        .with_task(Arc::new(FakeTaskService::threaded()));
    let discovery_peer = Arc::new(fixture.peer(fixture.config_reply(), fixture.list_reply(), None));
    let discovery_rpc = RpcConnection::new(discovery_peer.clone(), services);

    block_on(async {
        let pump = discovery_rpc.clone();
        let verify = async {
            discovery_rpc.initialize(true).await.unwrap();
            let skills = selection(&[]);
            let discovery =
                WorkspaceDiscovery::discover(&discovery_rpc, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();

            let expected_tool = canonical_author_tool();
            let expected = RebindExpectation {
                session_id: "session-resumed-2".to_owned(),
                thread_id: THREAD.to_owned(),
                root: fixture.root.clone(),
                resource: fixture.resource.clone(),
                host_id: fixture.services.execution_host_id().clone(),
                driver_id: "swallowtail.codex.app-server".to_owned(),
                model_provider: "openai".to_owned(),
                model: MODEL.to_owned(),
                policy: SessionAccessPolicy::read_only(),
                tools: vec![expected_tool.clone()],
                expected_generation: 1,
            };

            // 1. Real 0.179.0 ThreadResumeResponse omits `dynamicTools`. Even
            //    with persisted rollout metadata and host session memory, this
            //    MUST fail closed because provider attestation is absent.
            let real_0_179_0_response = base_resume_response(&fixture.root);
            let persisted_rollout_tools = vec![expected_tool.clone()];
            let host_session_memory_tools = vec![expected_tool.clone()];
            let host_id = fixture.services.execution_host_id();
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &real_0_179_0_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut BTreeSet::new(),
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::OmittedDefinition
            );

            let attested = |tools: Value| {
                let mut response = base_resume_response(&fixture.root);
                response["dynamicTools"] = tools;
                response
            };
            let valid_response = attested(json!([expected_tool]));
            let mut consumed_grants = BTreeSet::new();

            // 2. Exact identity mismatches across every required dimension.
            // Session mismatch (old session id).
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &valid_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-initial-1", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::SessionMismatch
            );

            // Thread mismatch.
            let mut wrong_thread = valid_response.clone();
            wrong_thread["thread"]["id"] = json!("other-thread");
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &wrong_thread,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::ThreadMismatch
            );

            // Root mismatch.
            let mut wrong_root = valid_response.clone();
            wrong_root["cwd"] = json!(fixture.root.parent().unwrap());
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &wrong_root,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::RootMismatch
            );

            // Lease mismatch (different working resource).
            let mut wrong_lease_expected = expected.clone();
            wrong_lease_expected.resource = WorkingResourceRef::new("other.workspace").unwrap();
            assert_eq!(
                ReboundDynamicTools::validate(
                    &wrong_lease_expected,
                    &valid_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::LeaseMismatch
            );

            // Host mismatch.
            let mut wrong_host_expected = expected.clone();
            wrong_host_expected.host_id = ExecutionHostId::new("host.other").unwrap();
            assert_eq!(
                ReboundDynamicTools::validate(
                    &wrong_host_expected,
                    &valid_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::HostMismatch
            );

            // Provider mismatch.
            let mut wrong_provider = valid_response.clone();
            wrong_provider["modelProvider"] = json!("third-party");
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &wrong_provider,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::ProviderMismatch
            );

            // Model mismatch.
            let mut wrong_model = valid_response.clone();
            wrong_model["model"] = json!("substitute-model");
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &wrong_model,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::ModelMismatch
            );

            // Policy mismatch (bounded workspace or non-never approval policy).
            let mut wrong_sandbox = valid_response.clone();
            wrong_sandbox["sandbox"] = json!({"type": "workspaceWrite"});
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &wrong_sandbox,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::PolicyMismatch
            );
            let mut wrong_approval = valid_response.clone();
            wrong_approval["approvalPolicy"] = json!("on-request");
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &wrong_approval,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::PolicyMismatch
            );

            // 3. Tool-definition defects: altered, omitted, unknown, stale, ambiguous.
            let mut altered_schema = expected_tool.clone();
            altered_schema["inputSchema"]["additionalProperties"] = json!(true);
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &attested(json!([altered_schema])),
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::AlteredDefinition
            );

            let mut altered_description = expected_tool.clone();
            altered_description["description"] = json!("Widened description");
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &attested(json!([altered_description])),
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::AlteredDefinition
            );

            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &attested(json!([])),
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::OmittedDefinition
            );

            let extra_tool = json!({
                "type": "function",
                "name": "unexpected_tool",
                "description": "",
                "inputSchema": {"type": "object"}
            });
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &attested(json!([expected_tool, extra_tool])),
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::UnknownDefinition
            );

            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &attested(json!([expected_tool, expected_tool])),
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::AmbiguousDefinition
            );

            // Stale authorization / definition generation.
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &valid_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh("session-resumed-2", THREAD, 0),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::StaleDefinition
            );

            // Approval carryover from an earlier session or turn is rejected.
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &valid_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::carried_over("session-resumed-2", THREAD, 1),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::ApprovalCarryover
            );

            // 4. Positive attested rebinding (hypothetical future provider),
            //    single-use fresh authorization, and revocation on drift.
            let grant = FreshHostAuthorization::fresh("session-resumed-2", THREAD, 1);
            let mut rebound = ReboundDynamicTools::validate(
                &expected,
                &valid_response,
                &fixture.lease,
                host_id,
                &discovery,
                grant.clone(),
                &mut consumed_grants,
                &persisted_rollout_tools,
                &host_session_memory_tools,
            )
            .await
            .unwrap();
            assert!(rebound.is_active());
            rebound
                .revalidate(
                    "session-resumed-2",
                    &discovery,
                    &fixture.lease,
                    host_id,
                    &valid_response,
                )
                .await
                .unwrap();
            assert!(rebound.is_active());

            // Reusing the same authorization grant is rejected (no carryover).
            assert_eq!(
                ReboundDynamicTools::validate(
                    &expected,
                    &valid_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    grant,
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap_err(),
                RebindRefusal::ApprovalCarryover
            );

            // 5. Post-binding drift revocation: every identity or definition
            //    drift revokes an active binding permanently (even if valid
            //    evidence is supplied afterward).
            let other_host = ExecutionHostId::new("host.other").unwrap();
            let drift_cases: [(&str, &str, &ExecutionHostId, Value); 13] = [
                ("session", "session-other", host_id, valid_response.clone()),
                ("thread", "session-resumed-2", host_id, wrong_thread),
                ("root", "session-resumed-2", host_id, wrong_root),
                (
                    "host",
                    "session-resumed-2",
                    &other_host,
                    valid_response.clone(),
                ),
                ("provider", "session-resumed-2", host_id, wrong_provider),
                ("model", "session-resumed-2", host_id, wrong_model),
                ("sandbox", "session-resumed-2", host_id, wrong_sandbox),
                ("approval", "session-resumed-2", host_id, wrong_approval),
                (
                    "altered-schema",
                    "session-resumed-2",
                    host_id,
                    attested(json!([altered_schema])),
                ),
                (
                    "omitted-field",
                    "session-resumed-2",
                    host_id,
                    real_0_179_0_response,
                ),
                (
                    "omitted-empty",
                    "session-resumed-2",
                    host_id,
                    attested(json!([])),
                ),
                (
                    "unknown-tool",
                    "session-resumed-2",
                    host_id,
                    attested(json!([expected_tool, extra_tool])),
                ),
                (
                    "ambiguous-tool",
                    "session-resumed-2",
                    host_id,
                    attested(json!([expected_tool, expected_tool])),
                ),
            ];
            for (case_name, drift_session, drift_host, drifted_evidence) in drift_cases {
                let mut fresh_binding = ReboundDynamicTools::validate(
                    &expected,
                    &valid_response,
                    &fixture.lease,
                    host_id,
                    &discovery,
                    FreshHostAuthorization::fresh_with_id(
                        &format!("drift-{case_name}"),
                        "session-resumed-2",
                        THREAD,
                        1,
                    ),
                    &mut consumed_grants,
                    &persisted_rollout_tools,
                    &host_session_memory_tools,
                )
                .await
                .unwrap();
                assert!(fresh_binding.is_active(), "{case_name}");
                assert_eq!(
                    fresh_binding
                        .revalidate(
                            drift_session,
                            &discovery,
                            &fixture.lease,
                            drift_host,
                            &drifted_evidence,
                        )
                        .await
                        .unwrap_err(),
                    RebindRefusal::RevokedOnDrift,
                    "{case_name}"
                );
                assert!(!fresh_binding.is_active(), "{case_name}");
                // Once revoked, valid evidence cannot reactivate the binding.
                assert_eq!(
                    fresh_binding
                        .revalidate(
                            "session-resumed-2",
                            &discovery,
                            &fixture.lease,
                            host_id,
                            &valid_response,
                        )
                        .await
                        .unwrap_err(),
                    RebindRefusal::RevokedOnDrift,
                    "{case_name} must stay revoked"
                );
            }

            // Lease drift after binding also revokes permanently.
            let mut lease_binding = ReboundDynamicTools::validate(
                &expected,
                &valid_response,
                &fixture.lease,
                host_id,
                &discovery,
                FreshHostAuthorization::fresh_with_id(
                    "drift-lease",
                    "session-resumed-2",
                    THREAD,
                    1,
                ),
                &mut consumed_grants,
                &persisted_rollout_tools,
                &host_session_memory_tools,
            )
            .await
            .unwrap();
            assert_eq!(
                lease_binding
                    .revalidate(
                        "session-resumed-2",
                        &discovery,
                        &other_fixture.lease,
                        host_id,
                        &valid_response,
                    )
                    .await
                    .unwrap_err(),
                RebindRefusal::RevokedOnDrift,
                "lease"
            );
            assert!(!lease_binding.is_active());
            // Once revoked, valid lease cannot reactivate the binding.
            assert_eq!(
                lease_binding
                    .revalidate(
                        "session-resumed-2",
                        &discovery,
                        &fixture.lease,
                        host_id,
                        &valid_response,
                    )
                    .await
                    .unwrap_err(),
                RebindRefusal::RevokedOnDrift,
                "lease must stay revoked"
            );

            // Discovery invalidation (`skills/changed`) revokes rebinding on drift.
            discovery_peer.push_stdout(b"{\"method\":\"skills/changed\",\"params\":{}}\n".to_vec());
            discovery_rpc
                .request("config/read", json!({"cwd": fixture.root}))
                .await
                .unwrap();
            assert_eq!(
                rebound
                    .revalidate(
                        "session-resumed-2",
                        &discovery,
                        &fixture.lease,
                        host_id,
                        &valid_response,
                    )
                    .await
                    .unwrap_err(),
                RebindRefusal::RevokedOnDrift
            );
            assert!(!rebound.is_active());

            discovery_peer.close_output();
        };
        join!(verify, pump.pump());
    });

    assert_eq!(discovery_rpc.cleanup_outcome(), CleanupOutcome::Clean);
    other_fixture.release();
    fixture.release();
}

fn canonical_author_tool() -> Value {
    json!({
        "type": "function",
        "name": TOOL,
        "description": "",
        "inputSchema": {
            "type": "object",
            "properties": {"operation": {"enum": ["inspect", "edit"]}},
            "required": ["operation"],
            "additionalProperties": false
        }
    })
}

fn base_resume_response(root: &Path) -> Value {
    json!({
        "cwd": root,
        "runtimeWorkspaceRoots": [root],
        "instructionSources": [root.join("AGENTS.md")],
        "approvalPolicy": "never",
        "sandbox": {"type": "readOnly"},
        "model": MODEL,
        "modelProvider": "openai",
        "thread": {"id": THREAD}
    })
}

fn continuation_peer(fixture: &Fixture, resume: bool) -> ScriptedProcess {
    let thread = base_resume_response(&fixture.root);
    ScriptedProcess::new()
        .with_open_output()
        .with_close_output_on_stop()
        .with_on_write_stdin(move |bytes, process| {
            let request: Value = serde_json::from_slice(bytes).unwrap();
            let params = &request["params"];
            let send = |frame: Value| {
                process.push_stdout(format!("{frame}\n").into_bytes());
            };
            match request["method"].as_str() {
                Some("initialize") => {
                    assert_eq!(params["capabilities"]["experimentalApi"], true);
                    send(json!({
                        "id": request["id"],
                        "result": {"userAgent": "codex-app-server/0.179.0"}
                    }));
                }
                Some("initialized") => {}
                Some("thread/start") => {
                    assert!(!resume, "resume must not silently start a new thread");
                    assert_eq!(params["dynamicTools"].as_array().unwrap().len(), 1);
                    assert_eq!(params["dynamicTools"][0]["name"], TOOL);
                    send(json!({"id": request["id"], "result": thread}));
                }
                Some("thread/resume") => {
                    assert!(resume);
                    assert_eq!(params["threadId"], THREAD);
                    assert_eq!(params["excludeTurns"], true);
                    assert!(params.get("history").is_none());
                    assert!(params.get("dynamicTools").is_none());
                    send(json!({"id": request["id"], "result": thread}));
                }
                Some("turn/start") => {
                    assert_eq!(params["threadId"], THREAD);
                    let turn = params["input"][0]["text"].as_str().unwrap();
                    send(json!({"id": request["id"], "result": {"turn": {"id": turn}}}));
                    match turn {
                        "draft" => {
                            send(json!({
                                "method": "turn/plan/updated",
                                "params": {"threadId": THREAD, "turnId": turn,
                                    "plan": [{"step": "Draft", "status": "inProgress"}]}
                            }));
                            send(json!({
                                "method": "item/agentMessage/delta",
                                "params": {"threadId": THREAD, "turnId": turn,
                                    "itemId": "message", "delta": "Working draft"}
                            }));
                            send(json!({
                                "id": "draft:inspect",
                                "method": "item/tool/call",
                                "params": {"threadId": THREAD, "turnId": turn,
                                    "callId": "draft:inspect", "tool": TOOL,
                                    "arguments": {"operation": "inspect"}}
                            }));
                        }
                        "clarify-after-resume" => {
                            send(json!({
                                "id": "clarify:question",
                                "method": "item/tool/requestUserInput",
                                "params": {
                                    "threadId": THREAD,
                                    "turnId": turn,
                                    "itemId": "input-1",
                                    "questions": [{
                                        "id": "next_step",
                                        "header": "Next step",
                                        "question": "Choose how to continue on the resumed thread",
                                        "isOther": false,
                                        "isSecret": false,
                                        "options": [{
                                            "label": "Keep reviewed draft",
                                            "description": "Preserve draft.md without editing"
                                        }]
                                    }]
                                }
                            }));
                        }
                        "edit-after-resume" => {
                            send(json!({
                                "id": "edit-after-resume:edit",
                                "method": "item/tool/call",
                                "params": {"threadId": THREAD, "turnId": turn,
                                    "callId": "edit-after-resume:edit", "tool": TOOL,
                                    "arguments": {"operation": "edit"}}
                            }));
                        }
                        unexpected => panic!("unexpected continuation turn {unexpected}"),
                    }
                }
                None => match request["id"].as_str().unwrap() {
                    "draft:inspect" => {
                        assert_eq!(request["result"]["success"], true);
                        send(json!({
                            "id": "draft:edit",
                            "method": "item/tool/call",
                            "params": {"threadId": THREAD, "turnId": "draft",
                                "callId": "draft:edit", "tool": TOOL,
                                "arguments": {"operation": "edit"}}
                        }));
                    }
                    "draft:edit" => {
                        assert_eq!(request["result"]["success"], true);
                        send(json!({
                            "method": "item/completed",
                            "params": {"threadId": THREAD, "turnId": "draft",
                                "completedAtMs": 1,
                                "item": {"id": "message", "type": "agentMessage",
                                    "text": "Draft ready for review."}}
                        }));
                        send(json!({
                            "method": "turn/completed",
                            "params": {"threadId": THREAD,
                                "turn": {"id": "draft", "items": [], "status": "completed"}}
                        }));
                    }
                    "clarify:question" => {
                        assert_eq!(
                            request["result"]["answers"]["next_step"]["answers"],
                            json!(["Keep reviewed draft"])
                        );
                        send(json!({
                            "method": "item/completed",
                            "params": {"threadId": THREAD, "turnId": "clarify-after-resume",
                                "completedAtMs": 2,
                                "item": {"id": "message", "type": "agentMessage",
                                    "text": "Continuation recorded without editing."}}
                        }));
                        send(json!({
                            "method": "turn/completed",
                            "params": {"threadId": THREAD,
                                "turn": {"id": "clarify-after-resume", "items": [], "status": "completed"}}
                        }));
                    }
                    "edit-after-resume:edit" => {
                        assert!(
                            request.get("error").is_some(),
                            "unsolicited tool call after resume must be rejected: {request}"
                        );
                    }
                    unexpected => panic!("unexpected continuation reply {unexpected}"),
                },
                unexpected => panic!("unexpected continuation RPC {unexpected:?}"),
            }
            Ok(())
        })
}

#[derive(Clone, Debug)]
struct RebindExpectation {
    session_id: String,
    thread_id: String,
    root: PathBuf,
    resource: WorkingResourceRef,
    host_id: ExecutionHostId,
    driver_id: String,
    model_provider: String,
    model: String,
    policy: SessionAccessPolicy,
    tools: Vec<Value>,
    expected_generation: u64,
}

#[derive(Clone, Debug)]
struct FreshHostAuthorization {
    grant_id: String,
    session_id: String,
    thread_id: String,
    generation: u64,
    carried_over: bool,
}

impl FreshHostAuthorization {
    fn fresh(session_id: &str, thread_id: &str, generation: u64) -> Self {
        Self::fresh_with_id(
            &format!("auth:{session_id}:{thread_id}:{generation}"),
            session_id,
            thread_id,
            generation,
        )
    }

    fn fresh_with_id(grant_id: &str, session_id: &str, thread_id: &str, generation: u64) -> Self {
        Self {
            grant_id: grant_id.to_owned(),
            session_id: session_id.to_owned(),
            thread_id: thread_id.to_owned(),
            generation,
            carried_over: false,
        }
    }

    fn carried_over(session_id: &str, thread_id: &str, generation: u64) -> Self {
        Self {
            carried_over: true,
            ..Self::fresh(session_id, thread_id, generation)
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
enum RebindRefusal {
    SessionMismatch,
    ThreadMismatch,
    RootMismatch,
    LeaseMismatch,
    HostMismatch,
    ProviderMismatch,
    ModelMismatch,
    PolicyMismatch,
    AlteredDefinition,
    OmittedDefinition,
    UnknownDefinition,
    StaleDefinition,
    AmbiguousDefinition,
    ApprovalCarryover,
    RevokedOnDrift,
}

#[derive(Debug)]
struct ReboundDynamicTools {
    active: bool,
    expected: RebindExpectation,
}

impl ReboundDynamicTools {
    #[expect(
        clippy::too_many_arguments,
        reason = "contract verifier takes distinct session, persisted, and host authority inputs"
    )]
    async fn validate(
        expected: &RebindExpectation,
        resume_response: &Value,
        lease: &ResourceLease,
        host_id: &ExecutionHostId,
        discovery: &WorkspaceDiscovery<'_>,
        auth: FreshHostAuthorization,
        consumed_grants: &mut BTreeSet<String>,
        _persisted_rollout_tools: &[Value],
        _host_session_memory_tools: &[Value],
    ) -> Result<Self, RebindRefusal> {
        if auth.carried_over || consumed_grants.contains(&auth.grant_id) {
            return Err(RebindRefusal::ApprovalCarryover);
        }
        if auth.session_id != expected.session_id {
            return Err(RebindRefusal::SessionMismatch);
        }
        if auth.thread_id != expected.thread_id {
            return Err(RebindRefusal::ThreadMismatch);
        }
        if auth.generation != expected.expected_generation {
            return Err(RebindRefusal::StaleDefinition);
        }
        verify_identity_and_definitions(expected, resume_response, lease, host_id)?;
        discovery
            .revalidate(deadline(), Some(resume_response))
            .await
            .map_err(|_| RebindRefusal::StaleDefinition)?;
        consumed_grants.insert(auth.grant_id);
        Ok(Self {
            active: true,
            expected: expected.clone(),
        })
    }

    fn is_active(&self) -> bool {
        self.active
    }

    async fn revalidate(
        &mut self,
        session_id: &str,
        discovery: &WorkspaceDiscovery<'_>,
        lease: &ResourceLease,
        host_id: &ExecutionHostId,
        thread_evidence: &Value,
    ) -> Result<(), RebindRefusal> {
        if !self.active || session_id != self.expected.session_id {
            self.active = false;
            return Err(RebindRefusal::RevokedOnDrift);
        }
        if verify_identity_and_definitions(&self.expected, thread_evidence, lease, host_id).is_err()
        {
            self.active = false;
            return Err(RebindRefusal::RevokedOnDrift);
        }
        if discovery
            .revalidate(deadline(), Some(thread_evidence))
            .await
            .is_err()
        {
            self.active = false;
            return Err(RebindRefusal::RevokedOnDrift);
        }
        Ok(())
    }
}

fn verify_identity_and_definitions(
    expected: &RebindExpectation,
    resume_response: &Value,
    lease: &ResourceLease,
    host_id: &ExecutionHostId,
) -> Result<(), RebindRefusal> {
    if resume_response
        .get("thread")
        .and_then(|thread| thread.get("id"))
        .and_then(Value::as_str)
        != Some(expected.thread_id.as_str())
    {
        return Err(RebindRefusal::ThreadMismatch);
    }
    let expected_root = expected.root.to_string_lossy();
    let response_cwd = resume_response.get("cwd").and_then(Value::as_str);
    let response_roots = resume_response
        .get("runtimeWorkspaceRoots")
        .and_then(Value::as_array);
    if response_cwd != Some(expected_root.as_ref())
        || response_roots.is_none_or(|roots| {
            roots.len() != 1 || roots[0].as_str() != Some(expected_root.as_ref())
        })
    {
        return Err(RebindRefusal::RootMismatch);
    }
    if lease.reference() != &expected.resource
        || lease.filesystem().map(|root| root.as_driver_value()) != Some(expected_root.as_ref())
    {
        return Err(RebindRefusal::LeaseMismatch);
    }
    if host_id != &expected.host_id {
        return Err(RebindRefusal::HostMismatch);
    }
    if expected.driver_id != "swallowtail.codex.app-server"
        || resume_response.get("modelProvider").and_then(Value::as_str)
            != Some(expected.model_provider.as_str())
    {
        return Err(RebindRefusal::ProviderMismatch);
    }
    if resume_response.get("model").and_then(Value::as_str) != Some(expected.model.as_str()) {
        return Err(RebindRefusal::ModelMismatch);
    }
    let expected_sandbox = match expected.policy.resource_access() {
        Some(swallowtail_core::ResourceAccess::Read) => "readOnly",
        _ => return Err(RebindRefusal::PolicyMismatch),
    };
    if resume_response
        .get("approvalPolicy")
        .and_then(Value::as_str)
        != Some("never")
        || resume_response
            .get("sandbox")
            .and_then(|sandbox| sandbox.get("type"))
            .and_then(Value::as_str)
            != Some(expected_sandbox)
    {
        return Err(RebindRefusal::PolicyMismatch);
    }
    // Only provider-attested active definitions on `thread/resume` satisfy
    // the contract; persisted rollout definitions and host session memory
    // are intentionally ignored here.
    let Some(attested) = resume_response
        .get("dynamicTools")
        .and_then(Value::as_array)
    else {
        return Err(RebindRefusal::OmittedDefinition);
    };
    validate_full_tool_definitions(&expected.tools, attested)
}

fn validate_full_tool_definitions(
    expected: &[Value],
    attested: &[Value],
) -> Result<(), RebindRefusal> {
    if attested.is_empty() && !expected.is_empty() {
        return Err(RebindRefusal::OmittedDefinition);
    }
    let mut expected_by_name = BTreeMap::new();
    for tool in expected {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .ok_or(RebindRefusal::AmbiguousDefinition)?;
        if expected_by_name.insert(name, tool).is_some() {
            return Err(RebindRefusal::AmbiguousDefinition);
        }
    }
    let mut seen = BTreeSet::new();
    for tool in attested {
        let name = tool
            .get("name")
            .and_then(Value::as_str)
            .ok_or(RebindRefusal::AmbiguousDefinition)?;
        if !seen.insert(name) {
            return Err(RebindRefusal::AmbiguousDefinition);
        }
        let Some(expected_tool) = expected_by_name.get(name) else {
            return Err(RebindRefusal::UnknownDefinition);
        };
        if tool != *expected_tool {
            return Err(RebindRefusal::AlteredDefinition);
        }
    }
    if seen.len() != expected_by_name.len() {
        return Err(RebindRefusal::OmittedDefinition);
    }
    Ok(())
}
