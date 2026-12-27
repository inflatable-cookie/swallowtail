use super::{DRAFT, Fixture, INITIAL, MODEL, THREAD, TOOL};
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};
use swallowtail_testkit::ScriptedProcess;

pub(super) const ACCOUNT_DETAILS: [&str; 4] = [
    "authoring-fixture@example.invalid",
    "authoring-fixture-person",
    "authoring-fixture-workspace",
    "Authoring Fixture Workspace",
];

pub(super) fn chatgpt_account() -> Value {
    let [email, person, workspace, name] = ACCOUNT_DETAILS;
    json!({
        "account": {"type": "chatgpt", "email": email, "planType": "team", "workspaceName": name},
        "userId": person,
        "requiresOpenaiAuth": true,
        "workspaceRouting": {
            "chatgptAccountId": workspace,
            "backendOrigin": "https://chatgpt.com",
            "accountRoutingOverride": "NO_CONSTRAINT"
        }
    })
}

pub(super) fn auth_status(method: Option<&str>) -> Value {
    json!({"authMethod": method, "authToken": null, "requiresOpenaiAuth": true})
}

pub(super) fn unauthenticated_account() -> Value {
    json!({"account": null, "userId": null, "workspaceRouting": null, "requiresOpenaiAuth": true})
}

pub(super) fn preflight() -> ScriptedProcess {
    scripted(|request, process| {
        let params = &request["params"];
        let result = match request["method"].as_str().unwrap() {
            "initialize" => {
                assert_eq!(params["capabilities"]["experimentalApi"], true);
                json!({"userAgent": "codex-app-server/0.179.0"})
            }
            "initialized" => return,
            "config/read" => {
                assert_eq!(params["includeLayers"], false);
                json!({"config": {
                    "model_provider": "openai",
                    "chatgpt_base_url": "https://chatgpt.com/backend-api/",
                }, "origins": {}})
            }
            "getAuthStatus" => {
                assert_eq!(
                    params,
                    &json!({"includeToken": false, "refreshToken": false})
                );
                auth_status(Some("chatgpt"))
            }
            "account/read" => {
                assert_eq!(params, &json!({"refreshToken": false}));
                chatgpt_account()
            }
            "model/list" => json!({"data": [{
                "id": MODEL, "model": MODEL, "displayName": "Fixture model", "description": "",
                "isDefault": true, "hidden": false, "defaultReasoningEffort": "medium",
                "supportedReasoningEfforts": [{"reasoningEffort": "medium", "description": ""}]
            }], "nextCursor": null}),
            unexpected => panic!("unexpected trusted preflight RPC {unexpected}"),
        };
        reply(process, request, result);
    })
}

fn thread_evidence(fixture: &Fixture) -> Value {
    json!({
        "cwd": fixture.root,
        "runtimeWorkspaceRoots": [fixture.root],
        "instructionSources": [fixture.root.join("AGENTS.md")],
        "approvalPolicy": "never",
        "model": MODEL,
        "modelProvider": "openai",
        "thread": {"id": THREAD}
    })
}

pub(super) fn authoring(
    fixture: &Fixture,
    resume: bool,
) -> (ScriptedProcess, Arc<OnceLock<Value>>) {
    let thread = thread_evidence(fixture);
    // The public handle does not expose raw provenance. Retain the exact
    // result this peer emits so the internal discovery check can consume it.
    let observed = Arc::new(OnceLock::new());
    let sent = Arc::clone(&observed);
    let process = scripted(move |request, process| {
        let params = &request["params"];
        match request["method"].as_str() {
            Some("initialize") => {
                assert_eq!(params["capabilities"]["experimentalApi"], true);
                reply(
                    process,
                    request,
                    json!({"userAgent": "codex-app-server/0.179.0"}),
                );
            }
            Some("initialized") => {}
            Some("thread/start" | "thread/resume") => {
                assert_eq!(params["model"], MODEL);
                assert_eq!(params["approvalPolicy"], "never");
                assert_eq!(params["sandbox"], "read-only");
                for key in [
                    "cwd",
                    "runtimeWorkspaceRoots",
                    "config",
                    "permissions",
                    "selectedSkillBundle",
                    "allowProviderModelFallback",
                ] {
                    assert!(
                        params.get(key).is_none(),
                        "unexpected thread parameter {key}"
                    );
                }
                if resume {
                    assert_eq!(request["method"], "thread/resume");
                    assert_eq!(params["threadId"], THREAD);
                    assert_eq!(params["excludeTurns"], true);
                    assert!(params.get("dynamicTools").is_none());
                } else {
                    assert_eq!(request["method"], "thread/start");
                    assert_eq!(params["dynamicTools"].as_array().unwrap().len(), 1);
                    assert_eq!(params["dynamicTools"][0]["name"], TOOL);
                }
                sent.set(thread.clone()).unwrap();
                reply(process, request, thread.clone());
            }
            Some("turn/start") => {
                assert_eq!(params["threadId"], THREAD);
                assert!(params.get("sandboxPolicy").is_none());
                let turn = params["input"][0]["text"].as_str().unwrap();
                assert_eq!(resume, turn == "revise-after-resume");
                reply(process, request, json!({"turn": {"id": turn}}));
                push(
                    process,
                    json!({
                        "method": "turn/plan/updated",
                        "params": {"threadId": THREAD, "turnId": turn,
                            "plan": [{"step": "Review the local draft", "status": "inProgress"}]}
                    }),
                );
                delta(process, turn, "Working draft");
                match turn {
                    "draft" => callback(process, turn, "inspect"),
                    "revise" | "deny" | "interrupt" | "revise-after-resume" => {
                        callback(process, turn, "edit")
                    }
                    "reroute" => {
                        push(
                            process,
                            json!({
                                "method": "model/rerouted",
                                "params": {"threadId": THREAD, "turnId": turn, "fromModel": MODEL,
                                    "toModel": "fixture-substitute", "reason": "highRiskCyberActivity"}
                            }),
                        );
                        delta(process, turn, "Substitute delta");
                        finish(process, turn, "Substitute output");
                    }
                    "account" => {
                        push(
                            process,
                            json!({"method": "account/updated", "params": {
                                "authMode": "apikey", "planType": null, "reason": "authModeChanged"
                            }}),
                        );
                        delta(process, turn, "Substitute account output");
                        finish(process, turn, "Substitute output");
                    }
                    unexpected => panic!("unexpected fixture turn {unexpected}"),
                }
            }
            Some("turn/interrupt") => {
                assert_eq!(params, &json!({"threadId": THREAD, "turnId": "interrupt"}));
                reply(process, request, json!({}));
                terminal(process, "interrupt", "interrupted");
            }
            None => match request["id"].as_str().unwrap() {
                "draft:inspect" => {
                    assert_eq!(request["result"]["success"], true);
                    let text = request["result"]["contentItems"][0]["text"]
                        .as_str()
                        .unwrap();
                    let expected = INITIAL.len().to_string();
                    assert_eq!(
                        text.split_whitespace().collect::<Vec<_>>(),
                        [expected.as_str(), DRAFT]
                    );
                    callback(process, "draft", "edit");
                }
                "draft:edit" | "revise:edit" => {
                    assert_eq!(request["result"]["success"], true);
                    assert_eq!(
                        request["result"]["contentItems"][0]["text"],
                        "draft written"
                    );
                    let (turn, _) = request["id"].as_str().unwrap().split_once(':').unwrap();
                    finish(process, turn, "Draft ready for review.");
                }
                "deny:edit" => {
                    assert_eq!(request["result"]["success"], false);
                    finish(process, "deny", "Edit declined.");
                }
                "interrupt:edit" | "revise-after-resume:edit" => {
                    assert!(request.get("error").is_some(), "unexpected reply {request}");
                }
                unexpected => panic!("unexpected callback reply {unexpected}"),
            },
            unexpected => panic!("unexpected authoring RPC {unexpected:?}"),
        }
    });
    (process, observed)
}

pub(super) fn scripted(
    respond: impl Fn(&Value, &ScriptedProcess) + Send + Sync + 'static,
) -> ScriptedProcess {
    ScriptedProcess::new()
        .with_open_output()
        .with_close_output_on_stop()
        .with_on_write_stdin(move |bytes, process| {
            respond(&serde_json::from_slice(bytes).unwrap(), process);
            Ok(())
        })
}

pub(super) fn push(process: &ScriptedProcess, frame: Value) {
    process.push_stdout(format!("{frame}\n").into_bytes());
}

pub(super) fn reply(process: &ScriptedProcess, request: &Value, result: Value) {
    push(process, json!({"id": request["id"], "result": result}));
}

fn callback(process: &ScriptedProcess, turn: &str, operation: &str) {
    let id = format!("{turn}:{operation}");
    push(
        process,
        json!({
            "id": id, "method": "item/tool/call",
            "params": {"threadId": THREAD, "turnId": turn, "callId": id, "tool": TOOL,
                "arguments": {"operation": operation}}
        }),
    );
}

fn delta(process: &ScriptedProcess, turn: &str, text: &str) {
    push(
        process,
        json!({
            "method": "item/agentMessage/delta",
            "params": {"threadId": THREAD, "turnId": turn, "itemId": "message", "delta": text}
        }),
    );
}

pub(super) fn finish(process: &ScriptedProcess, turn: &str, text: &str) {
    push(
        process,
        json!({
            "method": "item/completed",
            "params": {"threadId": THREAD, "turnId": turn, "completedAtMs": 1,
                "item": {"id": "message", "type": "agentMessage", "text": text}}
        }),
    );
    terminal(process, turn, "completed");
}

pub(super) fn terminal(process: &ScriptedProcess, turn: &str, status: &str) {
    push(
        process,
        json!({
            "method": "turn/completed",
            "params": {"threadId": THREAD, "turn": {"id": turn, "items": [], "status": status}}
        }),
    );
}

pub(super) fn frames(process: &ScriptedProcess) -> impl Iterator<Item = Value> {
    process
        .written_stdin()
        .into_iter()
        .map(|bytes| serde_json::from_slice(&bytes).unwrap())
}

pub(super) fn methods(process: &ScriptedProcess) -> Vec<String> {
    frames(process)
        .filter_map(|frame| frame["method"].as_str().map(str::to_owned))
        .collect()
}

pub(super) fn turns(process: &ScriptedProcess) -> Vec<String> {
    frames(process)
        .filter(|frame| frame["method"] == "turn/start")
        .map(|frame| {
            frame["params"]["input"][0]["text"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}
