use super::{
    DRAFT, Fixture, MODEL, THREAD, close, peer, prepare, profile_input, settle, success,
    turn_request, version_probe,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::sync::Arc;
use swallowtail_core::{
    ExternalNetworkPolicy, HarnessConfigurationPosture, HarnessIsolation, ProviderApprovalPolicy,
    ProviderRequestRepresentation, ResourceAccess,
};
use swallowtail_runtime::{
    CallbackRequestKind, CancellationAcknowledgement, RequestId, TerminalStatus,
};
use swallowtail_testkit::{FakeTaskService, ScriptedProcess, ScriptedProcessService};

const GRANT: ProviderApprovalPolicy = ProviderApprovalPolicy::ConsumerMediated;
const NEVER: ProviderApprovalPolicy = ProviderApprovalPolicy::Never;
const CHECK: &str = "/usr/bin/touch checked";
const FIRST: &str = "# First offline draft\n";
const REVISION: &str = "# Revised offline draft\n";

fn policy() -> Value {
    json!({"granular": {
        "sandbox_approval": false, "rules": false, "skill_approval": false,
        "request_permissions": false, "mcp_elicitations": false
    }})
}

#[test]
fn prepared_native_project_drafts_checks_and_revises_in_one_conversation() {
    let fixture = Fixture::at_cwd(".");
    assert!(
        Command::new("/usr/bin/git")
            .args(["init", "--quiet", "--template="])
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .current_dir(&fixture.root)
            .status()
            .unwrap()
            .success()
    );
    let native = scripted_peer(&fixture, false, None);
    let resumed = scripted_peer(&fixture, true, None);
    let relocated = scripted_peer(&fixture, true, Some("retained-root"));
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        native.clone(),
        relocated.clone(),
        resumed.clone(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));
    let draft = fixture.root.join(DRAFT);
    let checked = fixture.root.join("checked");
    block_on(async {
        let integration = prepare(&services, false).await;
        let prepared = integration
            .prepare_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();
        assert!(
            integration
                .prepare_trusted_project_session(profile_input(&fixture, true), GRANT)
                .is_err()
        );
        let default = integration
            .prepare_trusted_project_session(profile_input(&fixture, false), NEVER)
            .unwrap();
        let access = prepared.request().access_policy();
        assert_eq!(access.resource_access(), Some(ResourceAccess::ReadWrite));
        assert_eq!(
            access.harness_isolation(),
            Some(HarnessIsolation::AmbientHost)
        );
        assert_eq!(access.filesystem_boundary(), None);
        assert_eq!(
            access.external_network(),
            ExternalNetworkPolicy::AmbientHost
        );
        assert_eq!(
            prepared.plan().harness_configuration_posture(),
            Some(HarnessConfigurationPosture::Ambient)
        );
        assert_eq!(default.request().access_policy().approval_policy(), NEVER);
        assert_eq!(
            default
                .request()
                .access_policy()
                .provider_requests()
                .exchanged_extensions()
                .len(),
            0
        );

        let mut session = prepared.open_session(services.clone()).await.unwrap();
        let binding = session.resume_binding().unwrap().clone();
        let mismatch = default
            .resume_session(
                RequestId::new("wrong-posture").unwrap(),
                binding.clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            mismatch.diagnostic().code(),
            "swallowtail.codex.app_server.resume_binding_mismatch"
        );
        assert_eq!(processes.start_count(), 2);
        let first = session
            .start_turn(turn_request("draft"), services.clone())
            .await
            .unwrap();
        assert_eq!(settle(first).await.0.status(), &TerminalStatus::Completed);
        assert_eq!(fs::read_to_string(&draft).unwrap(), FIRST);

        let mut prior = None;
        for (turn_name, decision, representation) in [
            (
                "deny",
                "decline",
                ProviderRequestRepresentation::SignedInteger,
            ),
            ("approve", "accept", ProviderRequestRepresentation::Text),
            ("resolve", "accept", ProviderRequestRepresentation::Text),
            ("cancel", "accept", ProviderRequestRepresentation::Text),
        ] {
            let mut turn = session
                .start_turn(turn_request(turn_name), services.clone())
                .await
                .unwrap();
            let mut callbacks = turn.take_callbacks().unwrap();
            let mut requests = callbacks.take_requests().unwrap();
            let request = requests.next().await.unwrap().unwrap();
            assert_eq!(request.turn_id().unwrap().as_str(), turn_name);
            assert_eq!(
                request.provider_request_ref().unwrap().representation(),
                representation
            );
            let CallbackRequestKind::Extension(body) = request.kind() else {
                panic!("expected command approval extension");
            };
            assert_eq!(
                body.namespace().as_str(),
                "codex.app-server/provider-request/native-command-approval-v1"
            );
            assert_eq!(
                serde_json::from_slice::<Value>(body.payload()).unwrap(),
                json!({
                    "scope": "initialLocalCommand", "command": CHECK,
                    "decisions": ["accept", "decline", "cancel"]
                })
            );
            let responder = callbacks.responder();
            if let Some(old) = prior.take() {
                assert!(responder.respond(old).await.is_err());
            }
            for denied in [
                r#"{"decision":"acceptForSession"}"#,
                r#"{"decision":"accept","grantRoot":"/"}"#,
                r#"{"decision":{"acceptWithExecpolicyAmendment":[]}}"#,
            ] {
                assert!(responder.respond(success(&request, denied)).await.is_err());
            }
            assert_eq!(checked.exists(), matches!(turn_name, "resolve" | "cancel"));
            let answer = success(&request, &json!({"decision":decision}).to_string());
            match turn_name {
                "cancel" => {
                    assert_eq!(
                        turn.cancellation().request().await.unwrap(),
                        CancellationAcknowledgement::Requested
                    );
                    assert!(responder.respond(answer).await.is_err());
                    assert_eq!(settle(turn).await.0.status(), &TerminalStatus::Cancelled);
                }
                "resolve" => {
                    peer::push(
                        &native,
                        json!({"method":"serverRequest/resolved", "params":{
                            "threadId":THREAD, "requestId":"fixture-resolved"
                        }}),
                    );
                    let mut events = turn.take_events().unwrap();
                    loop {
                        let event = events.next().await.unwrap().unwrap();
                        if let swallowtail_runtime::RuntimeEventKind::Activity(activity) =
                            event.kind()
                            && activity.phase()
                                == swallowtail_runtime::ActivityLifecyclePhase::Completed
                        {
                            break;
                        }
                    }
                    assert!(responder.respond(answer).await.is_err());
                    peer::terminal(&native, turn_name, "completed");
                    assert_eq!(
                        turn.take_terminal_outcome().unwrap().await.status(),
                        &TerminalStatus::Completed
                    );
                    turn.close().await;
                }
                _ => {
                    responder.respond(answer.clone()).await.unwrap();
                    assert!(responder.respond(answer.clone()).await.is_err());
                    assert_eq!(settle(turn).await.0.status(), &TerminalStatus::Completed);
                    prior = Some(answer);
                }
            }
            assert_eq!(fs::read_to_string(&draft).unwrap(), FIRST);
        }
        assert!(checked.is_file());
        let revise = session
            .start_turn(turn_request("revise"), services.clone())
            .await
            .unwrap();
        assert_eq!(settle(revise).await.0.status(), &TerminalStatus::Completed);
        assert_eq!(fs::read_to_string(&draft).unwrap(), REVISION);
        native.close_output();
        close(session, &services).await;

        let wrong = prepared
            .resume_session(
                RequestId::new("relocated-native").unwrap(),
                binding.clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            wrong.diagnostic().code(),
            "swallowtail.codex.app_server.trusted_project_retained_root_mismatch"
        );
        assert_eq!(
            wrong.cleanup(),
            Some(&swallowtail_runtime::CleanupOutcome::Clean)
        );
        let session = prepared
            .resume_session(
                RequestId::new("resume-native").unwrap(),
                binding,
                services.clone(),
            )
            .unwrap()
            .await
            .unwrap();
        resumed.close_output();
        close(session, &services).await;
    });
    assert_eq!(
        peer::turns(&native),
        ["draft", "deny", "approve", "resolve", "cancel", "revise"]
    );
    assert_eq!(
        peer::methods(&resumed),
        [
            "initialize",
            "initialized",
            "account/read",
            "getAuthStatus",
            "thread/read",
            "thread/resume"
        ]
    );
    assert_eq!(native.wait_calls(), 1);
    assert_eq!(resumed.wait_calls(), 1);
    assert_eq!(
        peer::methods(&relocated),
        [
            "initialize",
            "initialized",
            "account/read",
            "getAuthStatus",
            "thread/read"
        ]
    );
    assert_eq!(relocated.wait_calls(), 1);
    fixture.release();
}

#[test]
fn prepared_native_project_refuses_wider_and_mismatched_requests() {
    for variant in [
        "retry",
        "network",
        "permissions",
        "amendment",
        "file",
        "cwd",
        "thread",
        "decisions",
        "turn",
        "unknown",
    ] {
        let fixture = Fixture::at_cwd(".");
        let native = scripted_peer(&fixture, false, Some(variant));
        let services = fixture
            .services
            .clone()
            .with_process(Arc::new(ScriptedProcessService::with_processes([
                version_probe(),
                native.clone(),
            ])))
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let integration = prepare(&services, false).await;
            let prepared = integration
                .prepare_trusted_project_session(profile_input(&fixture, false), GRANT)
                .unwrap();
            let mut session = prepared.open_session(services.clone()).await.unwrap();
            let mut turn = session
                .start_turn(turn_request("refuse"), services.clone())
                .await
                .unwrap();
            let mut callbacks = turn.take_callbacks().unwrap();
            assert!(callbacks.take_requests().unwrap().next().await.is_none());
            assert!(matches!(
                turn.take_terminal_outcome().unwrap().await.status(),
                TerminalStatus::RuntimeFailed(_)
            ));
            turn.close().await;
            session
                .close(
                    swallowtail_runtime::SessionCleanupRequest::new(super::deadline()),
                    services.clone(),
                )
                .await;
        });
        assert!(!fixture.root.join("checked").exists());
        fixture.release();
    }
}

#[test]
fn prepared_native_project_refuses_headers_and_unproven_auth_before_thread_start() {
    for auth in [
        json!({"authMethod":"headers","authToken":null,"requiresOpenaiAuth":true}),
        json!({"authToken":null,"requiresOpenaiAuth":true}),
        json!({"authMethod":null,"authToken":null,"requiresOpenaiAuth":false}),
        json!({"authMethod":null,"authToken":null}),
    ] {
        let fixture = Fixture::at_cwd(".");
        let native = peer::scripted(move |request, process| {
            match request["method"].as_str() {
                Some("initialize") => peer::reply(
                    process,
                    request,
                    json!({"userAgent":"codex-app-server/0.179.0"}),
                ),
                Some("initialized") => {}
                Some("account/read") => {
                    assert_eq!(request["params"], json!({"refreshToken":false}));
                    // The pinned account/read shape for externally supplied headers.
                    peer::reply(
                        process,
                        request,
                        json!({
                            "account":null,"userId":null,"workspaceRouting":null,"requiresOpenaiAuth":true
                        }),
                    );
                }
                Some("getAuthStatus") => {
                    assert_eq!(
                        request["params"],
                        json!({"includeToken":false,"refreshToken":false})
                    );
                    peer::reply(process, request, auth.clone());
                }
                _ => panic!("native launch sent an RPC beyond the account gate"),
            }
        });
        let services = fixture
            .services
            .clone()
            .with_process(Arc::new(ScriptedProcessService::with_processes([
                version_probe(),
                native.clone(),
            ])))
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let integration = prepare(&services, false).await;
            let prepared = integration
                .prepare_trusted_project_session(profile_input(&fixture, false), GRANT)
                .unwrap();
            let failure = prepared
                .open_session(services)
                .await
                .err()
                .expect("must refuse before thread/start");
            assert_eq!(
                failure.diagnostic().code(),
                "swallowtail.codex.app_server.trusted_project_account_unverified"
            );
            assert_eq!(
                failure.cleanup(),
                Some(&swallowtail_runtime::CleanupOutcome::Clean)
            );
        });
        assert_eq!(
            peer::methods(&native),
            ["initialize", "initialized", "account/read", "getAuthStatus"]
        );
        assert_eq!(native.wait_calls(), 1);
        fixture.release();
    }
}

fn scripted_peer(
    fixture: &Fixture,
    resume: bool,
    refused: Option<&'static str>,
) -> ScriptedProcess {
    let root = fixture.root.clone();
    peer::scripted(move |request, process| {
        let params = &request["params"];
        match request["method"].as_str() {
            Some("initialize") => peer::reply(
                process,
                request,
                json!({"userAgent":"codex-app-server/0.179.0"}),
            ),
            Some("initialized") => {}
            Some("account/read") => {
                assert_eq!(params, &json!({"refreshToken":false}));
                peer::reply(
                    process,
                    request,
                    json!({"account":null,"requiresOpenaiAuth":true}),
                );
            }

            Some("getAuthStatus") => {
                assert_eq!(params, &json!({"includeToken":false,"refreshToken":false}));
                peer::reply(
                    process,
                    request,
                    json!({"authMethod":null,"authToken":null,"requiresOpenaiAuth":true}),
                );
            }

            Some("thread/read") => {
                assert!(resume);
                assert_eq!(params, &json!({"threadId":THREAD, "includeTurns":false}));
                let cwd = if refused == Some("retained-root") {
                    root.join("other")
                } else {
                    root.clone()
                };
                peer::reply(process, request, json!({"thread":{"id":THREAD,"cwd":cwd}}));
            }
            Some("thread/start" | "thread/resume") => {
                assert_eq!(params["approvalPolicy"], policy());
                assert_eq!(params["approvalsReviewer"], "user");
                assert_eq!(params["sandbox"], "workspace-write");
                assert_eq!(params["cwd"], json!(root));
                assert_eq!(params["runtimeWorkspaceRoots"], json!([root]));
                assert!(params.get("dynamicTools").is_none());
                assert!(params.get("developerInstructions").is_none());
                assert!(params.get("selectedSkillBundle").is_none());
                assert!(params.get("permissions").is_none());
                assert_eq!(params["config"]["web_search"], "disabled");
                if resume {
                    assert_eq!(request["method"], "thread/resume");
                    assert_eq!(params["threadId"], THREAD);
                    assert_eq!(params["excludeTurns"], true);
                }
                peer::reply(
                    process,
                    request,
                    json!({
                        "thread":{"id":THREAD}, "cwd":root, "runtimeWorkspaceRoots":[root],
                        "instructionSources":[root.join("AGENTS.md")],
                        "model": MODEL, "approvalPolicy":policy(), "approvalsReviewer":"user",
                        "sandbox": {"type":"workspaceWrite","writableRoots":[], "networkAccess":false,
                            "excludeSlashTmp":true,"excludeTmpdirEnvVar":true}
                    }),
                );
            }
            Some("turn/start") => {
                assert_eq!(params["threadId"], THREAD);
                assert_eq!(
                    params["environments"],
                    json!([{"environmentId":"local","cwd":root,"runtimeWorkspaceRoots":[root]}])
                );
                assert_eq!(params["sandboxPolicy"]["writableRoots"], json!([root]));
                let turn = params["input"][0]["text"].as_str().unwrap();
                peer::reply(process, request, json!({"turn":{"id":turn}}));
                match turn {
                    "draft" | "revise" => {
                        assert!(root.join("AGENTS.md").is_file());
                        assert!(
                            root.join(".agents/skills/fixture-authoring/SKILL.md")
                                .is_file()
                        );
                        let text = if turn == "draft" { FIRST } else { REVISION };
                        fs::write(root.join(DRAFT), text).unwrap();
                        peer::finish(process, turn, text);
                    }
                    _ => {
                        let id = match turn {
                            "deny" => json!(17),
                            "approve" => json!("17"),
                            "resolve" => json!("fixture-resolved"),
                            "cancel" => json!("fixture-cancelled"),
                            "refuse" => json!("fixture-refused"),
                            _ => panic!("unexpected scripted turn"),
                        };
                        let mut method = "item/commandExecution/requestApproval";
                        let mut approval = json!({
                            "threadId": THREAD, "turnId":turn, "itemId":"native-check",
                            "startedAtMs":1, "kind":"command", "command":CHECK, "cwd":root,
                            "environmentId":"local",
                            "availableDecisions":["accept","acceptForSession","decline","cancel"]
                        });
                        match refused {
                            Some("retry") => approval["approvalId"] = json!("retry-pinned"),
                            Some("network") => {
                                approval["networkApprovalContext"] =
                                    json!({"host":"fixture.invalid"})
                            }
                            Some("permissions") => approval["additionalPermissions"] = json!({}),
                            Some("amendment") => {
                                approval["proposedExecpolicyAmendment"] = json!([])
                            }
                            Some("decisions") => {
                                approval
                                    .as_object_mut()
                                    .unwrap()
                                    .remove("availableDecisions");
                            }
                            Some("file") => method = "item/fileChange/requestApproval",
                            Some("cwd") => approval["cwd"] = json!(root.join("another")),
                            Some("thread") => approval["threadId"] = json!("other"),
                            Some("turn") => approval["turnId"] = json!("other"),
                            Some("unknown") => approval["futureScope"] = json!("other"),
                            None => {}
                            Some(other) => panic!("unexpected refusal {other}"),
                        }
                        peer::push(process, json!({"id":id,"method":method,"params":approval}));
                    }
                }
            }
            Some("turn/interrupt") => {
                assert_eq!(params["turnId"], "cancel");
                peer::reply(process, request, json!({}));
                peer::terminal(process, "cancel", "interrupted");
            }
            None => match &request["id"] {
                id if *id == 17 => {
                    assert_eq!(request["result"], json!({"decision":"decline"}));
                    assert!(!root.join("checked").exists());
                    peer::finish(process, "deny", "Check declined.");
                }
                id if *id == "17" => {
                    assert_eq!(request["result"], json!({"decision":"accept"}));
                    assert!(
                        Command::new("/usr/bin/touch")
                            .arg("checked")
                            .env_clear()
                            .current_dir(&root)
                            .status()
                            .unwrap()
                            .success()
                    );
                    peer::finish(process, "approve", "Check performed.");
                }
                id if *id == "fixture-cancelled" || *id == "fixture-refused" => {
                    assert!(request.get("error").is_some());
                }
                other => panic!("unexpected approval response {other}"),
            },
            other => panic!("unexpected native authoring RPC {other:?}"),
        }
    })
}
