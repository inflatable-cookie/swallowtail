use super::{
    DRAFT, Fixture, GRANT, NEVER, THREAD, assert_redacted, close, first_party_config, peer,
    prepare, profile_input, settle, thread_reply, turn_request, version_probe,
};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::fs;
use std::sync::{Arc, Mutex};
use swallowtail_core::{HarnessIsolation, HostServiceKind, ResourceAccess};
use swallowtail_runtime::{
    BoxFuture, CancellationAcknowledgement, CleanupOutcome, InteractiveSessionHandle,
    MaterializedResourceRef, RequestId, ResourceLease, ResourceRepresentation, RuntimeFailure,
    ScopeId, TerminalStatus, WorkingResourceRef, WorkingResourceService,
};
use swallowtail_testkit::{FakeTaskService, ScriptedProcess, ScriptedProcessService};

#[test]
fn signed_in_read_only_binds_lease_and_wire_policy_through_reuse_and_resume() {
    let fixture = Fixture::at_cwd(".");
    let session_peer = read_only_peer(&fixture, false, None, None);
    let resumed_peer = read_only_peer(&fixture, true, None, None);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        session_peer.clone(),
        resumed_peer.clone(),
    ]));
    let resources = Arc::new(ReadLease {
        root: MaterializedResourceRef::new(fixture.root.to_str().unwrap()).unwrap(),
        issued: ResourceAccess::Read,
    });
    let services = fixture
        .services
        .clone()
        .with_working_resource(resources)
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));
    block_on(async {
        let integration = prepare(&services, true).await;
        let prepared = integration
            .prepare_signed_in_read_only_trusted_project_session(profile_input(&fixture, false))
            .unwrap();
        let access = prepared.request().access_policy();
        assert_eq!(access.resource_access(), Some(ResourceAccess::Read));
        assert_eq!(access.approval_policy(), NEVER);
        assert_eq!(
            access.harness_isolation(),
            Some(HarnessIsolation::AmbientHost)
        );
        assert!(access.filesystem_boundary().is_none());
        assert_eq!(access.provider_requests().exchanged_extensions().len(), 0);
        assert_eq!(
            prepared.plan().requirements().session_access_policy(),
            Some(access)
        );
        assert!(
            prepared
                .plan()
                .requirements()
                .host_services()
                .any(|kind| kind == HostServiceKind::WorkingResource)
        );
        assert!(
            integration
                .prepare_signed_in_read_only_trusted_project_session(profile_input(&fixture, true))
                .is_err()
        );

        let mut session = prepared.open_session(services.clone()).await.unwrap();
        let evidence = session.auth_evidence().clone();
        let binding = session.resume_binding().unwrap().clone();
        assert!(!evidence.account_continuity_verified());

        for approval in [NEVER, GRANT] {
            let writable = integration
                .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), approval)
                .unwrap();
            let refusal = writable
                .resume_session(
                    RequestId::new("wrong-resume-mode").unwrap(),
                    binding.clone(),
                    evidence.fingerprint().clone(),
                    services.clone(),
                )
                .unwrap()
                .await
                .err()
                .unwrap();
            assert_eq!(
                refusal.diagnostic().code(),
                "swallowtail.codex.app_server.resume_binding_mismatch"
            );
        }
        assert_eq!(processes.start_count(), 2);

        let mut read = session
            .start_turn(turn_request("read"), services.clone())
            .await
            .unwrap();
        assert!(read.take_callbacks().is_none());
        let (outcome, _) = settle(read).await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(outcome.output().unwrap().as_str(), "Synthetic guidance.");

        let mut cancel = session
            .start_turn(turn_request("cancel"), services.clone())
            .await
            .unwrap();
        assert!(cancel.take_callbacks().is_none());
        assert_eq!(
            cancel.cancellation().request().await.unwrap(),
            CancellationAcknowledgement::Requested
        );
        assert_eq!(settle(cancel).await.0.status(), &TerminalStatus::Cancelled);

        let read_again = session
            .start_turn(turn_request("read-again"), services.clone())
            .await
            .unwrap();
        assert_eq!(
            settle(read_again).await.0.status(),
            &TerminalStatus::Completed
        );
        session_peer.close_output();
        close(Box::new(session), &services).await;
        let mut resumed = prepared
            .resume_session(
                RequestId::new("read-only-resume").unwrap(),
                binding,
                evidence.fingerprint().clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .unwrap();
        assert_eq!(resumed.auth_evidence(), &evidence);
        let resumed_read = resumed
            .start_turn(turn_request("resumed-read"), services.clone())
            .await
            .unwrap();
        assert_eq!(
            settle(resumed_read).await.0.status(),
            &TerminalStatus::Completed
        );
        resumed_peer.close_output();
        close(Box::new(resumed), &services).await;
    });
    assert_eq!(peer::turns(&session_peer), ["read", "cancel", "read-again"]);
    assert_eq!(peer::turns(&resumed_peer), ["resumed-read"]);
    assert_eq!(session_peer.wait_calls(), 1);
    assert_eq!(resumed_peer.wait_calls(), 1);
    assert_eq!(
        fs::read_to_string(fixture.root.join("AGENTS.md")).unwrap(),
        "Synthetic guidance."
    );
    fixture.release();
}

#[test]
fn signed_in_read_only_refuses_writable_lease_and_observable_policy_drift() {
    for (issued, config_drift, thread_drift) in [
        (ResourceAccess::ReadWrite, None, None),
        (
            ResourceAccess::Read,
            Some(("default_permissions", json!("custom"))),
            None,
        ),
        (
            ResourceAccess::Read,
            Some(("mcp_servers", json!({"writer": {"enabled": true}}))),
            None,
        ),
        (
            ResourceAccess::Read,
            None,
            Some(("sandbox", json!({"type": "workspaceWrite"}))),
        ),
        (
            ResourceAccess::Read,
            None,
            Some((
                "sandbox",
                json!({"type": "readOnly", "networkAccess": true}),
            )),
        ),
        (
            ResourceAccess::Read,
            None,
            Some(("activePermissionProfile", json!({"id": ":workspace"}))),
        ),
        (
            ResourceAccess::Read,
            None,
            Some(("approvalPolicy", json!("on-request"))),
        ),
    ] {
        let fixture = Fixture::at_cwd(".");
        let session_peer =
            read_only_peer(&fixture, false, config_drift.clone(), thread_drift.clone());
        let processes = Arc::new(ScriptedProcessService::with_processes([
            version_probe(),
            session_peer.clone(),
        ]));
        let services = fixture
            .services
            .clone()
            .with_working_resource(Arc::new(ReadLease {
                root: MaterializedResourceRef::new(fixture.root.to_str().unwrap()).unwrap(),
                issued,
            }))
            .with_process(processes.clone())
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let prepared = prepare(&services, true)
                .await
                .prepare_signed_in_read_only_trusted_project_session(profile_input(&fixture, false))
                .unwrap();
            let refusal = prepared.open_session(services.clone()).await.err().unwrap();
            assert_redacted(&format!("{refusal:?}"), &fixture.root);
            if issued == ResourceAccess::ReadWrite {
                assert_eq!(processes.start_count(), 1);
                assert_eq!(
                    refusal.diagnostic().code(),
                    "swallowtail.session_access.resource_access_mismatch"
                );
            } else {
                assert_eq!(session_peer.wait_calls(), 1);
                assert_eq!(refusal.cleanup(), Some(&CleanupOutcome::Clean));
            }
        });
        assert_eq!(
            peer::methods(&session_peer).contains(&"thread/start".to_owned()),
            thread_drift.is_some()
        );
        assert!(peer::turns(&session_peer).is_empty());
        fixture.release();
    }
}

#[test]
fn signed_in_read_only_refuses_top_level_and_feature_config_drift_before_dispatch() {
    let fixture = Fixture::at_cwd(".");
    let override_setting = Arc::new(Mutex::new(None::<(&str, Value)>));
    let session_peer = read_only_peer_with_config(&fixture, false, None, {
        let override_setting = override_setting.clone();
        move || {
            let mut reply = read_only_config();
            if let Some((pointer, value)) = &*override_setting.lock().unwrap() {
                *reply.pointer_mut(pointer).unwrap() = value.clone();
            }
            reply
        }
    });
    let services = fixture
        .services
        .clone()
        .with_process(Arc::new(ScriptedProcessService::with_processes([
            version_probe(),
            session_peer.clone(),
        ])))
        .with_task(Arc::new(FakeTaskService::threaded()));
    block_on(async {
        let prepared = prepare(&services, true)
            .await
            .prepare_signed_in_read_only_trusted_project_session(profile_input(&fixture, false))
            .unwrap();
        let mut session = prepared.open_session(services.clone()).await.unwrap();
        for (pointer, value) in [
            ("/config/features/hooks", json!(true)),
            ("/config/code_mode", json!({"enabled": true})),
            ("/config/experimental_use_unified_exec_tool", json!(true)),
            ("/config/allow_login_shell", json!(true)),
            ("/config/approvals_reviewer", json!("auto_review")),
            ("/config/auto_review", json!({"enabled": true})),
            ("/config/hooks", json!({"SessionStart": []})),
            ("/config/apps", json!({"fixture": {"enabled": true}})),
            ("/config/orchestrator", json!({"enabled": true})),
            ("/config/browser_use", json!({"enabled": true})),
            ("/config/computer_use", json!({"enabled": true})),
            ("/config/desktop", json!({"enabled": true})),
        ] {
            *override_setting.lock().unwrap() = Some((pointer, value));
            let refusal = session
                .start_turn(turn_request("drift"), services.clone())
                .await
                .err()
                .unwrap_or_else(|| panic!("configuration drift at {pointer} allowed dispatch"));
            assert_eq!(
                refusal.diagnostic().code(),
                "swallowtail.codex.app_server.trusted_project_config_unsafe",
                "{pointer}"
            );
        }
        assert!(peer::turns(&session_peer).is_empty());
        session_peer.close_output();
        close(Box::new(session), &services).await;
    });
    fixture.release();
}

#[test]
fn signed_in_read_only_refuses_all_grants() {
    for callback in [
        "item/fileChange/requestApproval",
        "item/permissions/requestApproval",
        "item/commandExecution/requestApproval",
        "item/tool/call",
    ] {
        let fixture = Fixture::at_cwd(".");
        let session_peer = read_only_peer(&fixture, false, None, None);
        let services = fixture
            .services
            .clone()
            .with_process(Arc::new(ScriptedProcessService::with_processes([
                version_probe(),
                session_peer.clone(),
            ])))
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let prepared = prepare(&services, true)
                .await
                .prepare_signed_in_read_only_trusted_project_session(profile_input(&fixture, false))
                .unwrap();
            let mut session = prepared.open_session(services.clone()).await.unwrap();
            let mut turn = session
                .start_turn(turn_request(callback), services.clone())
                .await
                .unwrap();
            assert!(turn.take_callbacks().is_none());
            assert!(matches!(
                turn.take_terminal_outcome().unwrap().await.status(),
                TerminalStatus::RuntimeFailed(_)
            ));
            turn.close().await;
            Box::new(session).close(
                swallowtail_runtime::SessionCleanupRequest::new(super::super::super::deadline()),
                services.clone(),
            ).await;
        });
        let rejection = peer::frames(&session_peer).find(|frame| frame["id"] == "forbidden");
        let rejection = rejection.expect("peer received a refusal");
        assert!(rejection.get("error").is_some());
        assert!(rejection.get("result").is_none());
        assert_eq!(session_peer.wait_calls(), 1);
        assert!(!fixture.root.join(DRAFT).exists());
        fixture.release();
    }
}

struct ReadLease {
    root: MaterializedResourceRef,
    issued: ResourceAccess,
}

impl WorkingResourceService for ReadLease {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        assert_eq!(access, ResourceAccess::Read);
        assert_eq!(representation, ResourceRepresentation::Filesystem);
        let lease = ResourceLease::consumer_owned(scope, reference, self.issued, representation)
            .with_filesystem(self.root.clone());
        Box::pin(async move { Ok(lease) })
    }

    fn create_temporary(
        &self,
        _scope: ScopeId,
        _access: ResourceAccess,
        _representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        panic!("read-only session must not create a writable resource")
    }

    fn release(&self, lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        assert_eq!(lease.access(), self.issued);
        Box::pin(async { CleanupOutcome::NotApplicable })
    }
}

fn read_only_config() -> Value {
    let mut response = first_party_config();
    response["config"] = serde_json::from_str(include_str!("config-0.179.0.json")).unwrap();
    response["config"]["model_provider"] = json!("openai");
    response["config"]["sandbox_mode"] = json!("read-only");
    response
}

fn read_only_peer(
    fixture: &Fixture,
    resume: bool,
    config_drift: Option<(&'static str, Value)>,
    thread_drift: Option<(&'static str, Value)>,
) -> ScriptedProcess {
    read_only_peer_with_config(fixture, resume, thread_drift, move || {
        let mut reply = read_only_config();
        if let Some((key, value)) = &config_drift {
            reply["config"][key] = value.clone();
        }
        reply
    })
}

fn read_only_peer_with_config(
    fixture: &Fixture,
    resume: bool,
    thread_drift: Option<(&'static str, Value)>,
    config: impl Fn() -> Value + Send + Sync + 'static,
) -> ScriptedProcess {
    let root = fixture.root.clone();
    peer::scripted(move |request, process| {
        let params = &request["params"];
        match request["method"].as_str() {
            Some("initialize") => {
                assert_eq!(params["capabilities"]["experimentalApi"], true);
                peer::reply(
                    process,
                    request,
                    json!({"userAgent": "codex-app-server/0.179.0"}),
                );
            }
            Some("initialized") => {}
            Some("config/read") => {
                assert_eq!(params, &json!({"includeLayers": false, "cwd": root}));
                peer::reply(process, request, config());
            }
            Some("getAuthStatus") => {
                assert_eq!(
                    params,
                    &json!({"includeToken": false, "refreshToken": false})
                );
                peer::reply(process, request, peer::auth_status(Some("chatgpt")));
            }
            Some("account/read") => {
                assert_eq!(params, &json!({"refreshToken": false}));
                peer::reply(process, request, peer::chatgpt_account());
            }
            Some("thread/read") => {
                assert!(resume);
                assert_eq!(params, &json!({"threadId": THREAD, "includeTurns": false}));
                peer::reply(
                    process,
                    request,
                    json!({"thread": {"id": THREAD, "cwd": root}}),
                );
            }
            Some("thread/start" | "thread/resume") => {
                assert_eq!(
                    request["method"],
                    if resume {
                        "thread/resume"
                    } else {
                        "thread/start"
                    }
                );
                assert_eq!(params["sandbox"], "read-only");
                assert_eq!(params["approvalPolicy"], "never");
                assert_eq!(params["approvalsReviewer"], "user");
                assert_eq!(params["config"], json!({"web_search": "disabled"}));
                assert_eq!(params["cwd"], json!(root));
                assert_eq!(params["runtimeWorkspaceRoots"], json!([root]));
                assert!(params.get("permissions").is_none());
                assert!(params.get("dynamicTools").is_none());
                if resume {
                    assert_eq!(params["threadId"], THREAD);
                    assert_eq!(params["excludeTurns"], true);
                    assert!(params.get("environments").is_none());
                } else {
                    assert_eq!(
                        params["environments"],
                        json!([{"environmentId": "local", "cwd": root, "runtimeWorkspaceRoots": [root]}])
                    );
                }
                let mut reply = thread_reply(&root);
                reply["thread"]["cwd"] = json!(root);
                reply["approvalPolicy"] = json!("never");
                reply["sandbox"] = json!({"type": "readOnly"});
                reply["activePermissionProfile"] = json!({"id": ":read-only"});
                if let Some((key, value)) = &thread_drift {
                    reply[key] = value.clone();
                }
                peer::reply(process, request, reply);
            }
            Some("turn/start") => {
                assert_eq!(params["threadId"], THREAD);
                assert_eq!(params["approvalPolicy"], "never");
                assert_eq!(params["approvalsReviewer"], "user");
                assert_eq!(
                    params["sandboxPolicy"],
                    json!({"type": "readOnly", "networkAccess": false})
                );
                assert_eq!(
                    params["environments"],
                    json!([{"environmentId": "local", "cwd": root, "runtimeWorkspaceRoots": [root]}])
                );
                assert!(params.get("permissions").is_none());
                let turn = params["input"][0]["text"].as_str().unwrap();
                peer::reply(process, request, json!({"turn": {"id": turn}}));
                if turn.starts_with("item/") {
                    let mut callback =
                        json!({"threadId": THREAD, "turnId": turn, "itemId": "item"});
                    match turn {
                        "item/commandExecution/requestApproval" => {
                            callback["cwd"] = json!(root);
                            callback["environmentId"] = json!("local");
                            callback["kind"] = json!("command");
                            callback["command"] = json!("touch fixture-marker");
                            callback["availableDecisions"] = json!(["accept", "decline"]);
                        }
                        "item/fileChange/requestApproval" => callback["grantRoot"] = json!(root),
                        "item/permissions/requestApproval" => {
                            callback["permissions"] = json!({"fileSystem": {"write": [root]}});
                        }
                        "item/tool/call" => {
                            callback["callId"] = json!("attempted-write");
                            callback["tool"] = json!("mutate");
                            callback["arguments"] = json!({});
                        }
                        _ => panic!("unexpected read-only callback {turn}"),
                    }
                    peer::push(
                        process,
                        json!({
                            "id": "forbidden", "method": turn, "params": callback
                        }),
                    );
                } else if turn != "cancel" {
                    let text = fs::read_to_string(root.join("AGENTS.md")).unwrap();
                    peer::finish(process, turn, &text);
                }
            }
            Some("turn/interrupt") => {
                assert_eq!(params["turnId"], "cancel");
                peer::reply(process, request, json!({}));
                peer::terminal(process, "cancel", "interrupted");
            }
            None if request["id"] == "forbidden" => {
                assert!(request.get("error").is_some());
            }
            other => panic!("unexpected read-only request {other:?}"),
        }
    })
}
