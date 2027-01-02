//! Private original qualification consumer of the actual prepared/local-host route.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "examples abbreviate error handling"
)]
#[path = "sdk240_trusted_prepared/registered.rs"]
mod registered;

use futures_executor::block_on;
use futures_util::{FutureExt, StreamExt, select_biased};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkMcpServer, ClaudeAgentSdkPackageNativePair, ClaudeAgentSdkPermissionMode,
    ClaudeAgentSdkSessionPreparation, ClaudeAgentSdkSessionProfile, ClaudeAgentSdkTool,
    prepare_claude_agent_sdk_session,
};
use swallowtail_core::{
    AccessProfileId, ConfiguredInstanceId, CredentialRef, EndpointAudience, ExecutionHostId,
    InstanceRevision, InstanceTargetRef, ModelId, ModelRouteId, ModelRouteRevision,
};
use swallowtail_host_local::{LocalExecutableLaunch, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    CallbackPayload, CallbackResponse, CallbackResult, CleanupOutcome, EnvironmentRef,
    ExecutableRef, InteractiveSessionHandle, OperationContent, RequestId, RuntimeEventKind,
    RuntimeTurnId, SessionCleanupRequest, SessionOptions, TerminalStatus, TurnRequest,
    WorkingResourceRef,
};

fn main() {
    let file = PathBuf::from(std::env::args_os().nth(1).expect("owned case config"));
    let config: Value =
        serde_json::from_slice(&fs::read(&file).expect("config bytes")).expect("JSON");
    assert!(
        std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true") || config["ownedFake"] == true,
        "originals require a disposable runner"
    );
    let result = block_on(run(&config, &file));
    println!("{result}");
}

async fn run(config: &Value, config_file: &std::path::Path) -> Value {
    let text = |key: &str| config[key].as_str().expect("case string");
    let host = ExecutionHostId::new("sdk240.trusted.local").expect("host");
    let target = InstanceTargetRef::new("sdk240.trusted.sidecar").expect("target");
    let environment = EnvironmentRef::new("sdk240.trusted.environment").expect("environment");
    let resource = WorkingResourceRef::new("sdk240.trusted.workspace").expect("resource");
    let credential = CredentialRef::new("sdk240.trusted.delegated").expect("credential");
    let mut env: Vec<(OsString, OsString)> = config["environment"]
        .as_object()
        .expect("env")
        .iter()
        .map(|(k, v)| (k.into(), v.as_str().expect("env string").into()))
        .collect();
    env.extend([
        (
            "CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE".into(),
            text("sdk").into(),
        ),
        (
            "CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY".into(),
            text("native").into(),
        ),
        (
            "CLAUDE_AGENT_SDK_SIDECAR_MANIFEST".into(),
            text("manifest").into(),
        ),
    ]);
    let registered_probe = config["registeredDraft"] == true;
    let dispatcher = registered_probe.then(|| {
        Arc::new(registered::Dispatcher {
            workspace: PathBuf::from(text("workspace")),
            edit_approval: false.into(),
            projected: config["registeredProjection"].is_object(),
            dispatches: 0.into(),
        })
    });
    let local = LocalProcessHost::builder(LocalProcessLimits::new(
        128, 262144, 1048576, 1048576, 1048576,
    ))
    .approve_executable_launch(
        ExecutableRef::from_instance_target(&target),
        LocalExecutableLaunch::new(text("node")).with_prefix_arguments([
            OsString::from(text("observer")),
            config_file.as_os_str().to_owned(),
            "--prepared".into(),
        ]),
    )
    .approve_environment(environment.clone(), env)
    .approve_working_resource(
        resource.clone(),
        config["preparedWorkspace"]
            .as_str()
            .unwrap_or_else(|| text("workspace")),
    )
    .approve_delegated_credential(
        credential.clone(),
        EndpointAudience::new("claude-agent-sdk").expect("audience"),
    );
    let local = if let Some(dispatcher) = &dispatcher {
        local
            .approve_executable(registered::executable(), text("courier"))
            .approve_environment(
                registered::environment(),
                [("PATH".into(), "/usr/bin:/bin".into())],
            )
            .with_registered_tool_dispatcher(dispatcher.clone())
    } else {
        local
    }
    .build_services(host.clone());
    let services = local.services().clone();
    let pair =
        ClaudeAgentSdkPackageNativePair::from_versions(text("sdkVersion"), text("nativeVersion"))
            .expect("exact maintained pair");
    let case = text("case");
    let trusted_draft = case == "trusted-draft";
    let draft_proof = trusted_draft || case == "restricted-draft";
    let resume_control = case == "resume-control";
    let profile = if trusted_draft {
        ClaudeAgentSdkSessionProfile::new(
            [
                ClaudeAgentSdkTool::Read,
                ClaudeAgentSdkTool::Glob,
                ClaudeAgentSdkTool::Grep,
                ClaudeAgentSdkTool::Edit,
                ClaudeAgentSdkTool::Write,
                ClaudeAgentSdkTool::MultiEdit,
                ClaudeAgentSdkTool::Bash,
            ],
            ClaudeAgentSdkPermissionMode::AcceptEdits,
        )
        .expect("trusted editing with explicit Bash selection")
    } else if draft_proof {
        ClaudeAgentSdkSessionProfile::read_write(ClaudeAgentSdkPermissionMode::AcceptEdits)
    } else {
        ClaudeAgentSdkSessionProfile::new(
            [ClaudeAgentSdkTool::Write],
            ClaudeAgentSdkPermissionMode::Default,
        )
        .expect("profile")
        .with_persist_session(resume_control)
    };
    let prepare_input = || {
        ClaudeAgentSdkSessionPreparation::new(
            ConfiguredInstanceId::new("sdk240.trusted").expect("instance"),
            InstanceRevision::new("1").expect("revision"),
            host.clone(),
            target.clone(),
            environment.clone(),
            credential.clone(),
            AccessProfileId::new("sdk240.trusted").expect("access"),
            ModelRouteId::new("sdk240.trusted").expect("route"),
            ModelRouteRevision::new("1").expect("route revision"),
            ModelId::new("claude-sonnet-5-20250929").expect("model"),
            resource.clone(),
            RequestId::new("open").expect("request"),
            local.deadline_after(Duration::from_secs(25)),
        )
        .with_package_native_pair(pair)
        .with_session_profile(profile)
    };
    let preparation = prepare_input();
    let preparation = if registered_probe {
        let bound = registered::bind(prepare_input(), &host, local.clone());
        // Exercise production admission before opening the restricted plan.
        let refused = registered::bind(preparation.with_trusted_project(), &host, local.clone());
        let refusal = prepare_claude_agent_sdk_session(refused, SessionOptions::default())
            .err()
            .expect("combined production profile must remain refused");
        assert_eq!(
            refusal.diagnostic().safe().code(),
            "swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict"
        );
        if let Some(bundle) = config["selectedBundle"].as_array() {
            bound.with_selected_skill_bundle(registered::selected_bundle(
                bundle[0].as_str().expect("selected skill").as_bytes(),
                bundle[1].as_str().expect("selected reference").as_bytes(),
            ))
        } else {
            bound
        }
    } else if trusted_draft {
        preparation.with_trusted_project()
    } else if case.starts_with("mcp-") {
        let server = ClaudeAgentSdkMcpServer::stdio(
            "fixture",
            text("node"),
            [text("mcpPeer"), text("effect")],
            [] as [&str; 0],
            ["echo"],
        )
        .expect("owned stdio MCP peer");
        preparation.with_mcp_binding(profile.with_mcp_servers([server]).expect("binding"))
    } else {
        preparation
    };
    let prepared =
        prepare_claude_agent_sdk_session(preparation, SessionOptions::default()).expect("prepare");
    let mut session = prepared
        .open_route_session(services.clone())
        .await
        .expect("actual prepared open");
    let deadline = local.deadline_after(Duration::from_millis(if case == "deadline" {
        1000
    } else {
        35000
    }));
    let turn = session
        .start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("turn").expect("turn"),
                OperationContent::new(if draft_proof || registered_probe {
                    config["prompts"][0].as_str().expect("draft prompt")
                } else if resume_control {
                    "Retain the owned seed transcript marker."
                } else {
                    "Use the owned fixture tool then report continued."
                })
                .expect("prompt"),
            )
            .with_deadline(deadline),
            services.clone(),
        )
        .await;
    let mut result = match turn {
        Ok(turn) => {
            observe_turn(
                turn,
                config,
                case,
                deadline,
                local.deadline_after(Duration::from_secs(1)),
                &services,
                dispatcher.as_deref(),
            )
            .await
        }
        Err(error)
            if matches!(
                case,
                "registered-project" | "registered-admin" | "projection-cwd-refused"
            ) =>
        {
            json!({
                "terminalStatus": "QueryRejected",
                "queryFailure": error.diagnostic().code(),
                "callbacks": [],
            })
        }
        Err(error) => panic!("actual prepared turn: {error:?}"),
    };
    if trusted_draft || config["lifecycle"] == true {
        if !trusted_draft {
            fs::write(text("nextTurnMarker"), b"owned next turn").expect("owned marker");
        }
        let reuse_deadline = local.deadline_after(Duration::from_secs(5));
        let mut refusals = Vec::new();
        loop {
            let next_deadline = local.deadline_after(Duration::from_secs(20));
            match session
                .start_turn(
                    TurnRequest::new(
                        RuntimeTurnId::new("next").expect("next id"),
                        OperationContent::new(if trusted_draft {
                            config["prompts"][1].as_str().expect("revision prompt")
                        } else {
                            "Report continued for the owned next turn."
                        })
                        .expect("next prompt"),
                    )
                    .with_deadline(next_deadline),
                    services.clone(),
                )
                .await
            {
                Ok(next) => {
                    result["nextTurn"] = observe_turn(
                        next,
                        config,
                        if trusted_draft {
                            "revise-draft"
                        } else {
                            "next"
                        },
                        next_deadline,
                        local.deadline_after(Duration::from_secs(1)),
                        &services,
                        None,
                    )
                    .await;
                    break;
                }
                Err(error) => {
                    assert_eq!(
                        error.diagnostic().code(),
                        "swallowtail.claude-agent.sdk.turn_active",
                        "only typed busy can be retried"
                    );
                    refusals.push(error.diagnostic().code().to_owned());
                    if config["expectReuseRefusal"] == true {
                        result["reuseBlocked"] = json!(true);
                        break;
                    }
                    assert!(
                        services.time().expect("clock").now() < reuse_deadline.instant(),
                        "terminal drain did not settle"
                    );
                    services
                        .time()
                        .expect("clock")
                        .wait_until(local.deadline_after(Duration::from_millis(20)))
                        .await;
                }
            }
        }
        result["reuseRefusals"] = json!(refusals);
    }
    let binding = session.resume_binding().cloned();
    let session_cleanup = Box::new(session)
        .close(
            SessionCleanupRequest::new(local.deadline_after(Duration::from_secs(5))),
            services.clone(),
        )
        .await;
    if resume_control {
        fs::copy(text("observation"), text("seedObservation")).expect("seed observer receipt");
        fs::write(text("resumePhase"), b"open").expect("resume-open marker");
        let mut resumed = prepared
            .resume_session(
                RequestId::new("resume").expect("request"),
                binding.expect("native seed transcript binding"),
                services.clone(),
            )
            .expect("prepared resume request")
            .await
            .expect("actual prepared resume");
        fs::write(text("resumePhase"), b"turn").expect("resume-turn marker");
        let deadline = local.deadline_after(Duration::from_secs(15));
        let turn = resumed
            .start_turn(
                TurnRequest::new(
                    RuntimeTurnId::new("resume-turn").expect("turn"),
                    OperationContent::new("Report the owned resumed turn.").expect("prompt"),
                )
                .with_deadline(deadline),
                services.clone(),
            )
            .await;
        let mut resumed_turn = match turn {
            Ok(turn) => {
                observe_turn(
                    turn,
                    config,
                    case,
                    deadline,
                    local.deadline_after(Duration::from_secs(1)),
                    &services,
                    None,
                )
                .await
            }
            Err(error) => json!({"refusal":error.diagnostic().code()}),
        };
        let cleanup = Box::new(resumed)
            .close(
                SessionCleanupRequest::new(local.deadline_after(Duration::from_secs(5))),
                services,
            )
            .await;
        record_cleanup(&mut resumed_turn, &cleanup);
        result["resumedTurn"] = resumed_turn;
    }
    local.shutdown_task_reapers().expect("actual task joins");
    record_cleanup(&mut result, &session_cleanup);
    if let Some(dispatcher) = dispatcher {
        result["registeredDispatches"] = json!(dispatcher.dispatches.load(Ordering::SeqCst));
        result["productionConflict"] =
            json!("swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict");
    }
    result
}

fn record_cleanup(result: &mut Value, session_cleanup: &CleanupOutcome) {
    // Preserve the product's existing root-only degraded posture. This is a
    // positive host root wait, not attested descendant-tree emptiness.
    let session_class = match session_cleanup {
        CleanupOutcome::Clean => "Clean",
        CleanupOutcome::Degraded(d)
            if d.code() == "swallowtail.claude-agent.sdk.close_root_only_degraded" =>
        {
            "RootCompleted"
        }
        CleanupOutcome::Degraded(_) => "Degraded",
        CleanupOutcome::Failed(_) => "Failed",
        CleanupOutcome::NotApplicable => "NotApplicable",
    };
    result["sessionCleanup"] = json!(session_class);
    result["sessionCleanupDiagnostic"] = json!(session_cleanup.diagnostic().map(|d| d.code()));
    result["sessionCleanupDetail"] = json!(format!("{session_cleanup:?}"));
    result["driverWaitObserved"] = json!(matches!(session_class, "Clean" | "RootCompleted"));
}

async fn observe_turn(
    mut turn: Box<dyn swallowtail_runtime::TurnHandle>,
    config: &Value,
    case: &str,
    deadline: swallowtail_runtime::Deadline,
    cancel_at: swallowtail_runtime::Deadline,
    services: &swallowtail_runtime::HostServices,
    dispatcher: Option<&registered::Dispatcher>,
) -> Value {
    let text = |key: &str| config[key].as_str().expect("case string");
    let mut events = turn.take_events().expect("events").fuse();
    let mut exchange = turn.take_callbacks().expect("callbacks");
    let responder = exchange.responder();
    let mut requests = exchange.take_requests().expect("request stream").fuse();
    let mut terminal = turn.take_terminal_outcome().expect("terminal").fuse();
    let clock = services.time().expect("host time");
    let mut cancel_timer = clock.wait_until(cancel_at).fuse();
    let mut recorded = Vec::new();
    let mut callbacks = Vec::new();
    let mut verifier_approved = false;
    let mut registered_attempts = 0;
    let mut cancellation = None;
    let outcome = loop {
        select_biased! {
            request = requests.select_next_some() => {
                let request = request.expect("healthy callback");
                let swallowtail_runtime::CallbackRequestKind::Extension(extension) = request.kind() else { panic!("typed tool extension") };
                assert_eq!(extension.namespace().as_str(), "claude-agent-sdk/can-use-tool");
                let payload: Value = serde_json::from_slice(extension.payload()).expect("callback JSON");
                let allow = if let Some(dispatcher) = dispatcher {
                    let tool = payload["toolName"].as_str().expect("carrier callback");
                    let read = tool == registered::route_tool("read");
                    let edit = tool == registered::route_tool("edit");
                    assert!(read || edit, "unselected callback {tool}");
                    let path = dispatcher.workspace.join("draft.txt");
                    let before = path.exists();
                    let dispatches = dispatcher.dispatches.load(Ordering::SeqCst);
                    clock.wait_until(swallowtail_runtime::Deadline::at(
                        clock.now().saturating_add_duration(Duration::from_millis(20)),
                    )).await;
                    let pending = path.exists();
                    let cancel = edit && case == "projection-cancel";
                    let allow = read || (edit && case != "registered-rule" && registered_attempts == 1 && !before && !pending);
                    if edit {
                        registered_attempts += 1;
                        if allow {
                            dispatcher.edit_approval.store(true, Ordering::SeqCst);
                        }
                    }
                    callbacks.push(json!({
                        "id": request.callback_id().as_str(),
                        "tool": tool, "before": before, "pending": pending,
                        "dispatchesBefore": dispatches,
                        "dispatchesPending": dispatcher.dispatches.load(Ordering::SeqCst),
                        "decision": if cancel { "cancel" } else if allow { "allow" } else { "deny" },
                    }));
                    if cancel {
                        assert!(!dispatcher.edit_approval.load(Ordering::SeqCst));
                        cancellation = Some(format!("{:?}", turn.cancellation().request().await.expect("cancel pending registered approval")));
                        continue;
                    }
                    allow
                } else if matches!(case, "trusted-draft" | "revise-draft" | "restricted-draft") {
                    let phase = if case == "revise-draft" { "revised" } else { "draft" };
                    let workspace = std::path::Path::new(text("workspace"));
                    let before = draft_bytes(workspace);
                    clock.wait_until(swallowtail_runtime::Deadline::at(
                        clock.now().saturating_add_duration(Duration::from_millis(20)),
                    )).await;
                    let pending = draft_bytes(workspace);
                    let command = format!("./verify.sh {phase}");
                    let allow = case != "restricted-draft"
                        && !verifier_approved
                        && payload["toolName"] == "Bash"
                        && payload["command"] == command
                        && payload["commandByteLength"] == command.len()
                        && payload["truncated"] == false
                        && before == pending
                        && pending["draft.txt"] == format!("status: {phase}\n")
                        && pending[format!("verified-{phase}")] == Value::Null
                        && pending["verified-denied"] == Value::Null;
                    verifier_approved |= allow;
                    callbacks.push(json!({
                        "id": request.callback_id().as_str(),
                        "turn": request.turn_id().expect("turn callback").as_str(),
                        "payload": payload, "before": before, "pending": pending,
                        "decision": if allow { "allow" } else { "deny" },
                    }));
                    allow
                } else {
                    let before = std::path::Path::new(text("effect")).exists();
                    assert!(!before, "permission before effect");
                    let tool = if case.starts_with("mcp-") { "mcp__fixture__echo" } else { "Write" };
                    assert_eq!(payload["toolName"], tool);
                    callbacks.push(json!({"event":"callback", "toolName":tool, "effectBeforePermission":before}));
                    matches!(case, "allow" | "mcp-allow")
                };
                let payload = if allow { br#"{"decision":"allow"}"#.to_vec() } else { br#"{"decision":"deny"}"#.to_vec() };
                responder.respond(CallbackResponse::for_request(&request,
                    CallbackResult::Success(CallbackPayload::new(payload,4096).expect("bounded callback"))))
                    .await.expect("real permission response");
            },
            event = events.select_next_some() => {
                let event = event.expect("healthy projection");
                let kind = match event.kind() {
                    RuntimeEventKind::Activity(activity) => format!("Activity:{:?}:{:?}:{:?}", activity.kind(), activity.phase(), activity.status()),
                    other => format!("{other:?}"),
                };
                recorded.push(json!({"kind":kind,"sequence":event.sequence(),"content":event.content().map(OperationContent::as_str)}));
            },
            result = terminal => break result,
            _ = cancel_timer => if case == "cancel" {
                cancellation = Some(format!("{:?}",turn.cancellation().request().await.expect("real cancellation")));
            },
        }
    };
    let terminal_status = match outcome.status() {
        TerminalStatus::Completed => "Completed",
        TerminalStatus::Cancelled => "Cancelled",
        TerminalStatus::TimedOut => "TimedOut",
        TerminalStatus::ProviderFailed(_) => "ProviderFailed",
        other => panic!("unexpected original outcome: {other:?}"),
    };
    let output = outcome
        .output()
        .map(OperationContent::as_str)
        .map(str::to_owned);
    let turn_cleanup = turn.close().await;
    json!({"terminalStatus":terminal_status,"output":output,"runtimeEvents":recorded,"callbacks":callbacks,
        "cancellation":cancellation,"deadlineTicks":deadline.instant().ticks(),
        "turnCleanup":format!("{turn_cleanup:?}")})
}

fn draft_bytes(workspace: &std::path::Path) -> Value {
    let mut files = serde_json::Map::new();
    for name in [
        "draft.txt",
        "verified-draft",
        "verified-revised",
        "verified-denied",
    ] {
        let bytes = match fs::read_to_string(workspace.join(name)) {
            Ok(bytes) => json!(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Null,
            Err(error) => panic!("fixture file {name}: {error}"),
        };
        files.insert(name.to_owned(), bytes);
    }
    Value::Object(files)
}
