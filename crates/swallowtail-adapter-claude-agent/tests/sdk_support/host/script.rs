use super::super::host::{FIXTURE_CWD, FIXTURE_MODEL, ProcessState, SdkScenario};
use serde_json::{Value, json};
use swallowtail_runtime::{ProcessOutputChunk, ProcessOutputStream, RuntimeFailure};

pub(super) fn push(state: &mut ProcessState, record: Value) {
    let mut bytes = serde_json::to_vec(&record).expect("fixture record serializes");
    bytes.push(b'\n');
    state
        .output
        .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
}

fn push_raw(state: &mut ProcessState, bytes: &[u8]) {
    state.output.push_back(ProcessOutputChunk::new(
        ProcessOutputStream::Stdout,
        bytes.to_vec(),
    ));
}

fn push_stderr(state: &mut ProcessState, bytes: &[u8]) {
    state.output.push_back(ProcessOutputChunk::new(
        ProcessOutputStream::Stderr,
        bytes.to_vec(),
    ));
}

fn mcp_status_echo(params: &Value, status: &str, failure_code: Option<&str>) -> Value {
    let Some(servers) = params.get("mcpServers").and_then(Value::as_array) else {
        return json!([]);
    };
    Value::Array(
        servers
            .iter()
            .map(|server| {
                let mut row = serde_json::Map::new();
                row.insert("name".to_owned(), server["name"].clone());
                row.insert("status".to_owned(), json!(status));
                if let Some(code) = failure_code {
                    row.insert("failureCode".to_owned(), json!(code));
                }
                Value::Object(row)
            })
            .collect(),
    )
}

fn fixture_usage(query_number: u64) -> Value {
    json!({
        "inputTokens": query_number * 10,
        "outputTokens": query_number * 4,
        "cacheReadInputTokens": query_number * 2,
        "cacheWriteInputTokens": query_number * 3
    })
}

pub(super) fn turn_ended_record(failed: bool, query_number: u64) -> Value {
    let mut result_field_presence = serde_json::Map::new();
    for field in super::super::capture::SDK_RESULT_FIELD_NAMES {
        result_field_presence.insert(
            (*field).to_owned(),
            json!(matches!(
                *field,
                "type"
                    | "subtype"
                    | "duration_ms"
                    | "is_error"
                    | "num_turns"
                    | "usage"
                    | "modelUsage"
            )),
        );
    }
    if failed {
        result_field_presence.insert("error".to_owned(), json!(true));
    }
    json!({
        "type": "event",
        "event": "turn_ended",
        "subtype": if failed { "error_during_execution" } else { "success" },
        "stopReason": if failed { "error_during_execution" } else { "success" },
        "isError": failed,
        "numTurns": 1,
        "durationMs": 7,
        "errorTextPresent": failed,
        "errorTextType": if failed { "string" } else { "absent" },
        "usage": fixture_usage(query_number),
        "resultFieldPresence": result_field_presence,
        "apiErrorStatus": null,
        "terminalReason": null,
        "rateLimitStatus": null,
    })
}

/// A failed `turn_ended` carrying validated structured provider-failure
/// facts. Values are already wire-shaped: the strict decoder still owns
/// malformed rejection, which the malformed scenarios below exercise with
/// raw records.
fn structured_turn_ended_record(
    api_error_status: Value,
    terminal_reason: Value,
    rate_limit_status: Value,
    query_number: u64,
) -> Value {
    let mut result_field_presence = serde_json::Map::new();
    for field in super::super::capture::SDK_RESULT_FIELD_NAMES {
        result_field_presence.insert(
            (*field).to_owned(),
            json!(matches!(
                *field,
                "type"
                    | "subtype"
                    | "duration_ms"
                    | "is_error"
                    | "num_turns"
                    | "usage"
                    | "modelUsage"
                    | "api_error_status"
                    | "terminal_reason"
            )),
        );
    }
    result_field_presence.insert("error".to_owned(), json!(true));
    json!({
        "type": "event",
        "event": "turn_ended",
        "subtype": "error_during_execution",
        "stopReason": "error_during_execution",
        "isError": true,
        "numTurns": 1,
        "durationMs": 7,
        "errorTextPresent": true,
        "errorTextType": "array",
        "usage": fixture_usage(query_number),
        "resultFieldPresence": result_field_presence,
        "apiErrorStatus": api_error_status,
        "terminalReason": terminal_reason,
        "rateLimitStatus": rate_limit_status,
    })
}

fn terminal_code(scenario: SdkScenario) -> Option<&'static str> {
    Some(match scenario {
        SdkScenario::TerminalRecord | SdkScenario::TerminalUnknownMessage => "unknown_message",
        SdkScenario::TerminalInvalidCommand => "invalid_command",
        SdkScenario::TerminalCommandIdReused => "command_id_reused",
        SdkScenario::TerminalTooManyPending => "too_many_pending",
        SdkScenario::TerminalCallbackUnknown => "callback_unknown",
        SdkScenario::TerminalCallbackInvalid => "callback_invalid",
        SdkScenario::TerminalRecordTooLarge => "record_too_large",
        SdkScenario::TerminalEmptyRecord => "empty_record",
        SdkScenario::TerminalMalformedJson => "malformed_json",
        SdkScenario::TerminalMissingType => "missing_type",
        SdkScenario::TerminalUnknownRecord => "unknown_record",
        SdkScenario::TerminalInternalError => "internal_error",
        _ => return None,
    })
}

pub(super) fn respond(
    scenario: SdkScenario,
    command: &Value,
    state: &mut ProcessState,
) -> Result<(), RuntimeFailure> {
    let Some(kind) = command.get("type").and_then(Value::as_str) else {
        return Err(super::super::host::fixture_failure());
    };
    if kind == "callback_response" {
        // The host answered the pending canUseTool. The fake SDK ends the turn
        // that raised it, whatever the decision: the decision itself is checked
        // on the wire by the caller, not interpreted here.
        if scenario == SdkScenario::RegisteredToolAdmission {
            let query_number = u64::try_from(
                state
                    .input
                    .iter()
                    .filter(|input| input["command"] == "query")
                    .count(),
            )
            .expect("fixture query count fits u64");
            push(state, turn_ended_record(false, query_number));
        }
        return Ok(());
    }
    let id = command["id"].as_str().unwrap_or_default().to_owned();
    match command["command"].as_str().unwrap_or_default() {
        "open" => open(scenario, state, &id, &command["params"]),
        "query" => query(scenario, state, &id),
        "interrupt" => interrupt(scenario, state, &id),
        "set_permission_mode" => set_permission_mode(scenario, state, &id, &command["params"]),
        "set_model" => set_model(scenario, state, &id, &command["params"]),
        "list_sessions" => list_sessions(scenario, state, &id, &command["params"]),
        "close" => close(scenario, state, &id),
        _ => return Err(super::super::host::fixture_failure()),
    }
    Ok(())
}

fn list_sessions(scenario: SdkScenario, state: &mut ProcessState, id: &str, params: &Value) {
    if scenario != SdkScenario::SessionListing {
        push(
            state,
            json!({"type": "response", "id": id, "command": "list_sessions", "success": false,
                   "failure": {"code": "listing_failed",
                               "message": "sidecar command failed: listing_failed"}}),
        );
        return;
    }
    push(
        state,
        json!({"type": "response", "id": id, "command": "list_sessions", "success": true,
        "data": {"cwd": params["cwd"], "sessions": [
            {"sessionId": "session-1", "cwd": params["cwd"], "createdAt": 100,
             "lastModified": 200, "title": "Fixture session"}
        ]}}),
    );
}

fn open(scenario: SdkScenario, state: &mut ProcessState, id: &str, params: &Value) {
    state.opened = true;
    if matches!(scenario, SdkScenario::OpenHold) {
        // No response and no exit: only the host deadline can end this.
        return;
    }
    if matches!(
        scenario,
        SdkScenario::OpenRejected
            | SdkScenario::OpenInitializationRejected
            | SdkScenario::OpenAccountRejected
    ) {
        let code = match scenario {
            SdkScenario::OpenRejected => "construction_failed",
            SdkScenario::OpenInitializationRejected => "initialization_failed",
            SdkScenario::OpenAccountRejected => "account_unavailable",
            _ => unreachable!("scenario filtered above"),
        };
        push(
            state,
            json!({"type": "response", "id": id, "command": "open", "success": false,
                   "failure": {"code": code,
                               "message": format!("sidecar command failed: {code}")}}),
        );
        return;
    }
    let mut data = json!({
        "wire": "swallowtail-claude-agent-sdk-jsonl-v1",
        "behavior": "claude-agent.sdk-v1",
        "sdkPackage": "@anthropic-ai/claude-agent-sdk",
        "sdkVersion": params["expectedSdkVersion"].clone(),
        "nativeVersion": params["expectedNativeVersion"].clone(),
        "nodeVersion": "22.23.3",
        "cwd": params["cwd"].clone(),
        "requestedModel": FIXTURE_MODEL,
        "supportedModels": [FIXTURE_MODEL],
        "readiness": "requested-with-supported-list",
        "persistSession": params
            .get("persistSession")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        "resuming": params.get("resume").is_some_and(|value| !value.is_null()),
        "capabilities": [],
        "account": {
            "apiProvider": "firstParty",
            "subscriptionTypePresent": true,
            "tokenSourcePresent": false,
            "apiKeySourcePresent": false
        },
        // The fixture sidecar echoes exactly what the driver admitted, so a
        // widened or reordered echo is a deliberate scenario rather than an
        // accident of the fixture.
        "tools": params["tools"].clone(),
        "permissionMode": params["permissionMode"].clone(),
        "selectedSkillBundle": params.get("selectedSkillBundle").cloned().unwrap_or(Value::Null)
    });
    if params.get("selectedSkillBundle").is_none() {
        data.as_object_mut()
            .expect("open fixture data object")
            .remove("selectedSkillBundle");
    }
    match scenario {
        SdkScenario::AccountNotSubscription => {
            data["account"]
                .as_object_mut()
                .expect("account object")
                .insert("subscriptionTypePresent".to_owned(), json!(false));
        }
        SdkScenario::AccountNotFirstParty | SdkScenario::ResumeAccountMismatch => {
            data["account"]["apiProvider"] = json!("bedrock");
            if params.get("mcpServers").is_some() {
                data["mcpServerStatus"] = mcp_status_echo(params, "connected", None);
            }
        }
        SdkScenario::AccountIdentityLeak => {
            data["account"]["email"] = json!("person@example.test");
        }
        SdkScenario::IdentityMismatch => data["sdkVersion"] = json!("0.3.258"),
        SdkScenario::CwdMismatch => data["cwd"] = json!("/fixture/elsewhere"),
        SdkScenario::CanonicalModel | SdkScenario::BothIds => {
            data["supportedModels"] = json!([FIXTURE_MODEL, "claude-sonnet-5-20250929"]);
        }
        SdkScenario::AliasOnly => data["supportedModels"] = json!([FIXTURE_MODEL]),
        SdkScenario::CanonicalOnly => {
            data["supportedModels"] = json!(["claude-sonnet-5-20250929"]);
        }
        SdkScenario::NeitherIds => data["supportedModels"] = json!(["claude-opus-5"]),
        SdkScenario::EmptySupportedModels => data["supportedModels"] = json!([]),
        SdkScenario::NewerNode => data["nodeVersion"] = json!("26.7.0"),
        SdkScenario::ToolsWidened => data["tools"] = json!(["Read", "Glob", "Grep", "Bash"]),
        SdkScenario::PermissionModeDrift => data["permissionMode"] = json!("plan"),
        SdkScenario::ModelChangeConfirmed
        | SdkScenario::ModelChangeUnconfirmed
        | SdkScenario::ModelChangeRejected => {
            data["supportedModels"] = json!([FIXTURE_MODEL, "claude-opus-5"]);
        }
        SdkScenario::UnadvertisedInterruptReceipt => data["capabilities"] = json!([]),
        SdkScenario::McpRequiredFail => {
            push(
                state,
                json!({"type": "response", "id": id, "command": "open", "success": false,
                       "failure": {"code": "mcp_server_failed",
                                   "message": "sidecar command failed: mcp_server_failed"}}),
            );
            return;
        }
        SdkScenario::McpConnected
        | SdkScenario::McpAdmission
        | SdkScenario::RegisteredToolAdmission
        | SdkScenario::RegisteredToolInterrupt
        | SdkScenario::RegisteredToolStaged => {
            data["mcpServerStatus"] = mcp_status_echo(params, "connected", None);
        }
        SdkScenario::McpOptionalFail => {
            data["mcpServerStatus"] = mcp_status_echo(params, "failed", Some("mcp_server_failed"));
        }
        // Missing and unsupported models leave the fixture unchanged.
        _ => {}
    }
    state.open_effort = params
        .get("effort")
        .and_then(Value::as_str)
        .map(str::to_owned);
    state.open_cwd = params["cwd"].as_str().map(str::to_owned);
    state.open_resuming = params.get("resume").is_some();
    state.open_resume_id = params
        .get("resume")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(effort) = state.open_effort.as_deref() {
        data["requestedEffort"] = json!(effort);
    }
    push(
        state,
        json!({"type": "response", "id": id, "command": "open", "success": true, "data": data}),
    );
}

fn query(scenario: SdkScenario, state: &mut ProcessState, id: &str) {
    let query_count = state
        .input
        .iter()
        .filter(|input| input["command"] == "query")
        .count();
    let query_number = u64::try_from(query_count).expect("fixture query count fits u64");
    if matches!(scenario, SdkScenario::QueryHold) {
        // No response and no exit: only the caller's turn deadline ends this.
        return;
    }
    if matches!(scenario, SdkScenario::QueryRejected) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "turn_active",
                               "message": "sidecar command failed: turn_active"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::PostInitRejected)
        && state
            .input
            .iter()
            .filter(|input| input["command"] == "query")
            .count()
            == 2
    {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "prompt_too_large",
                               "message": "sidecar command failed: prompt_too_large"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::InitMissing) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "init_missing",
                               "message": "sidecar command failed: init_missing"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::InitializationFailed) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "initialization_failed",
                               "message": "sidecar command failed: initialization_failed"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::ResumeCwdMismatch) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "resume_cwd_mismatch",
                               "message": "sidecar command failed: resume_cwd_mismatch"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::ResumeSessionUnknown)
        || (state.open_resuming && state.missing_resume_state)
    {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "resume_session_unknown",
                               "message": "sidecar command failed: resume_session_unknown"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::ResumeBoundaryRejected) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "resume_boundary_invalid",
                               "message": "sidecar command failed: resume_boundary_invalid"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::MissingModel) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "model_missing",
                               "message": "sidecar command failed: model_missing"}}),
        );
        return;
    }
    if matches!(scenario, SdkScenario::UnsupportedModel) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "query", "success": false,
                   "failure": {"code": "supported_model_rejected",
                               "message": "sidecar command failed: supported_model_rejected"}}),
        );
        return;
    }
    let effective_model = if matches!(
        scenario,
        SdkScenario::CanonicalModel
            | SdkScenario::AliasOnly
            | SdkScenario::CanonicalOnly
            | SdkScenario::BothIds
            | SdkScenario::NeitherIds
    ) {
        "claude-sonnet-5-20250929"
    } else {
        FIXTURE_MODEL
    };
    let capabilities = if scenario == SdkScenario::UnadvertisedInterruptReceipt {
        json!([])
    } else {
        json!(["interrupt_receipt_v1"])
    };
    let effort = state.open_effort.as_deref().map(|effort| json!(effort));
    let session_id = state
        .custom_session_id
        .as_deref()
        .or(if state.open_resuming {
            state.open_resume_id.as_deref()
        } else {
            None
        })
        .unwrap_or("session-1");
    let mut init = json!({"accepted": true,
        "readiness": "confirmed",
        "cwd": state.open_cwd.as_deref().unwrap_or(FIXTURE_CWD),
        "requestedModel": FIXTURE_MODEL,
        "model": effective_model,
        "sessionId": session_id,
        "capabilities": capabilities});
    if state.open_resuming
        || matches!(
            scenario,
            SdkScenario::ResumeComplete
                | SdkScenario::ResumeCwdMismatch
                | SdkScenario::ResumeSessionUnknown
                | SdkScenario::ResumeBoundaryRejected
        )
    {
        init["account"] = json!({"apiProvider": "firstParty"});
        init["accountVerified"] = json!(true);
    }
    if scenario == SdkScenario::EffortConfirmed {
        init["effort"] = effort.unwrap_or(Value::Null);
    }
    let model_rejection = model_qualification_diagnostic(scenario);
    let model_rejection_present = model_rejection.is_some();
    if let Some(diagnostic) = model_rejection {
        push(state, diagnostic);
    }
    push(
        state,
        json!({"type": "response", "id": id, "command": "query", "success": true,
               "data": init}),
    );
    if model_rejection_present {
        return;
    }
    push(state, json!({"type": "event", "event": "turn_started"}));
    if let Some(code) = terminal_code(scenario) {
        let stderr = format!(
            "\u{1b}[31mnative /private/fixture token=fixture-secret user@example.test {}",
            "detail ".repeat(80)
        );
        push_stderr(state, stderr.as_bytes());
        push(
            state,
            json!({"type": "terminal",
                   "failure": {"code": code,
                               "message": format!("sidecar terminated: {code}")}}),
        );
        return;
    }
    match scenario {
        SdkScenario::ToolAdmission => {
            push(
                state,
                json!({"type": "callback", "id": "cb-1", "callback": "can_use_tool",
                       "toolName": "Read"}),
            );
        }
        SdkScenario::BashAdmission | SdkScenario::UnadmittedToolAdmission => {
            push(
                state,
                json!({"type": "callback", "id": "cb-1", "callback": "can_use_tool",
                       "toolName": "Bash", "command": "git status --porcelain",
                       "commandByteLength": 22,
                       "description": "inspect the working tree", "truncated": false}),
            );
        }
        SdkScenario::McpAdmission => {
            push(
                state,
                json!({"type": "callback", "id": "cb-1", "callback": "can_use_tool",
                       "toolName": "mcp__fixture__search"}),
            );
        }
        SdkScenario::RegisteredToolAdmission | SdkScenario::RegisteredToolInterrupt => {
            push(
                state,
                json!({"type": "callback", "id": format!("cb-{query_number}"),
                       "callback": "can_use_tool",
                       "toolName": "mcp__swallowtail-registered-tools__desktop_reconcile"}),
            );
        }
        SdkScenario::ToolAdmissionOverflow => {
            for index in 1..=9 {
                push(
                    state,
                    json!({"type": "callback", "id": format!("cb-{index}"),
                           "callback": "can_use_tool", "toolName": "Read"}),
                );
            }
        }
        SdkScenario::InterruptRejected
        | SdkScenario::UnadvertisedInterruptReceipt
        | SdkScenario::RegisteredToolStaged => {}
        SdkScenario::UnknownEvent => {
            push(state, json!({"type": "event", "event": "usage_report"}));
        }
        SdkScenario::Malformed => push_raw(state, b"{\"type\":\"event\",\n"),
        SdkScenario::Disconnect => {
            push_raw(state, b"{\"type\":\"event\",\"event\":\"output_");
            state.stopped = true;
        }
        SdkScenario::TurnEndedError => {
            push_stderr(state, b"fixture failed result stderr");
            push(state, turn_ended_record(true, query_number));
        }
        SdkScenario::TurnErrorThenComplete if query_number == 1 => {
            push_stderr(state, b"fixture failed result stderr");
            push(state, turn_ended_record(true, query_number));
        }
        SdkScenario::TurnErrorThenComplete => {
            push(state, turn_ended_record(false, query_number));
        }
        SdkScenario::DuplicateTurnEnd => {
            let result = turn_ended_record(false, query_number);
            push(state, result.clone());
            push(state, result);
        }
        SdkScenario::TurnEndedBilling402 => {
            push_stderr(state, b"fixture billing failure stderr");
            push(
                state,
                structured_turn_ended_record(
                    json!(402),
                    json!("api_error"),
                    json!("rejected"),
                    query_number,
                ),
            );
        }
        SdkScenario::TurnEndedMixed400 => {
            push(
                state,
                structured_turn_ended_record(
                    json!(400),
                    json!("api_error"),
                    Value::Null,
                    query_number,
                ),
            );
        }
        SdkScenario::TurnEndedMixed429 => {
            push(
                state,
                structured_turn_ended_record(
                    json!(429),
                    json!("api_error"),
                    json!("allowed_warning"),
                    query_number,
                ),
            );
        }
        SdkScenario::TurnEndedUnknownStatus => {
            push(
                state,
                structured_turn_ended_record(json!(503), Value::Null, Value::Null, query_number),
            );
        }
        SdkScenario::TurnEndedMalformedStatus => {
            let mut record = structured_turn_ended_record(
                json!(402),
                json!("api_error"),
                Value::Null,
                query_number,
            );
            record["apiErrorStatus"] = json!("402");
            push(state, record);
        }
        SdkScenario::TurnEndedMalformedReason => {
            let mut record = structured_turn_ended_record(
                json!(402),
                json!("api_error"),
                Value::Null,
                query_number,
            );
            record["terminalReason"] = json!("API Error: overloaded");
            push(state, record);
        }
        // The turn ends first, then an admission request the sidecar had
        // already written arrives. The wire order is what a real interrupt or
        // deadline race produces.
        SdkScenario::AdmissionAfterResult => {
            push(state, turn_ended_record(false, query_number));
            push(
                state,
                json!({"type": "callback", "id": "cb-late", "callback": "can_use_tool",
                       "toolName": "Read"}),
            );
        }
        SdkScenario::ToolOrderingDrift => {
            push(
                state,
                json!({"type": "event", "event": "tool_ended", "toolCallId": "t-9",
                       "isError": false}),
            );
        }
        SdkScenario::SemanticOverflowOnOutputAvailable => {
            // EVENT_CAPACITY = 256:
            // Started (1) + TurnStarted->Progress (1) + 126 * (Activity + OutputDelta) (252)
            // + TurnEnded Usage (1) + TurnEnded Activity Completed (1) = 256 exact capacity.
            // OutputAvailable in finish is event 257 and overflows.
            for index in 0..126 {
                push(
                    state,
                    json!({"type": "event", "event": "output_delta", "delta": format!("d{index}")}),
                );
            }
            push(state, turn_ended_record(false, query_number));
        }
        SdkScenario::SemanticOverflowOnDelta => {
            // EVENT_CAPACITY = 256:
            // Started (1) + TurnStarted->Progress (1) + 127 * (Activity + OutputDelta) (254) = 256.
            // The 128th output_delta overflows.
            for index in 0..128 {
                push(
                    state,
                    json!({"type": "event", "event": "output_delta", "delta": format!("d{index}")}),
                );
            }
        }
        _ => {
            push(
                state,
                json!({"type": "event", "event": "output_delta", "delta": "answer"}),
            );
            push(
                state,
                json!({"type": "event", "event": "tool_started", "toolCallId": "t-1",
                       "toolName": "Read"}),
            );
            push(
                state,
                json!({"type": "event", "event": "tool_ended", "toolCallId": "t-1",
                       "isError": false}),
            );
            push_stderr(state, b"fixture native stderr tail\n");
            push(state, turn_ended_record(false, query_number));
        }
    }
}

fn model_qualification_diagnostic(scenario: SdkScenario) -> Option<Value> {
    let (catalogue_size, catalogue_digest, requested_membership, effective_membership) =
        match scenario {
            SdkScenario::AliasOnly => (1, "sha256:4b07d9a517e35f5852d8385b4a192070", true, false),
            SdkScenario::NeitherIds => (1, "sha256:f9ef6eedd766691f041bc3387784d8dd", false, false),
            _ => return None,
        };
    Some(json!({
        "type": "diagnostic",
        "level": "error",
        "code": "supported_model_rejected",
        "message": "sidecar diagnostic: supported_model_rejected",
        "evidence": {
            "requestedModel": FIXTURE_MODEL,
            "effectiveModel": "claude-sonnet-5-20250929",
            "catalogueSize": catalogue_size,
            "catalogueDigest": catalogue_digest,
            "requestedMembership": requested_membership,
            "effectiveMembership": effective_membership,
            "querySource": "sdk.query",
            "phase": "first-turn-model-qualification",
            "declaredSdkVersion": "0.3.293",
            "loadedSdkVersion": "0.3.293",
            "nativeVersion": "2.1.293"
        }
    }))
}

fn set_permission_mode(scenario: SdkScenario, state: &mut ProcessState, id: &str, params: &Value) {
    match scenario {
        SdkScenario::PermissionModeRejected => push(
            state,
            json!({"type": "response", "id": id, "command": "set_permission_mode",
                   "success": false,
                   "failure": {"code": "permission_mode_failed",
                               "message": "sidecar command failed: permission_mode_failed"}}),
        ),
        // A confirmation that names a different mode is not a confirmation.
        SdkScenario::PermissionModeUnconfirmed => push(
            state,
            json!({"type": "response", "id": id, "command": "set_permission_mode",
                   "success": true, "data": {"permissionMode": "default"}}),
        ),
        _ => push(
            state,
            json!({"type": "response", "id": id, "command": "set_permission_mode",
                   "success": true, "data": {"permissionMode": params["mode"].clone()}}),
        ),
    }
}

fn set_model(scenario: SdkScenario, state: &mut ProcessState, id: &str, params: &Value) {
    match scenario {
        SdkScenario::ModelChangeRejected => push(
            state,
            json!({"type": "response", "id": id, "command": "set_model",
                   "success": false,
                   "failure": {"code": "model_change_failed",
                               "message": "sidecar command failed: model_change_failed"}}),
        ),
        SdkScenario::ModelChangeUnconfirmed => push(
            state,
            json!({"type": "response", "id": id, "command": "set_model",
                   "success": false,
                   "failure": {"code": "model_change_unconfirmed",
                               "message": "sidecar command failed: model_change_unconfirmed"}}),
        ),
        SdkScenario::ModelChangeConfirmed => push(
            state,
            json!({"type": "response", "id": id, "command": "set_model",
                   "success": true, "data": {"model": params["model"].clone()}}),
        ),
        _ => push(
            state,
            json!({"type": "response", "id": id, "command": "set_model",
                   "success": false,
                   "failure": {"code": "model_change_unsupported",
                               "message": "sidecar command failed: model_change_unsupported"}}),
        ),
    }
}

fn interrupt(scenario: SdkScenario, state: &mut ProcessState, id: &str) {
    if matches!(scenario, SdkScenario::InterruptRejected) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "interrupt", "success": false,
                   "failure": {"code": "interrupt_failed",
                               "message": "sidecar command failed: interrupt_failed"}}),
        );
        return;
    }
    let receipt = !matches!(scenario, SdkScenario::NativeChildSurvives);
    push(
        state,
        json!({"type": "response", "id": id, "command": "interrupt", "success": true,
               "data": {"interrupted": true, "receipt": receipt}}),
    );
}

fn close(scenario: SdkScenario, state: &mut ProcessState, id: &str) {
    if matches!(scenario, SdkScenario::CloseRejected) {
        push(
            state,
            json!({"type": "response", "id": id, "command": "close", "success": false,
                   "failure": {"code": "invalid_command",
                               "message": "sidecar command failed: invalid_command"}}),
        );
        state.stopped = true;
        return;
    }
    let (native_join, observed) = match scenario {
        // The retained handle still shows a live child: a positive survivor
        // observation, not an absence of news.
        SdkScenario::NativeChildSurvives => ("survivor", false),
        // A claimed exit with no observation behind it is inadmissible.
        SdkScenario::NativeJoinWithoutObservation => ("exited", false),
        _ => ("exited", true),
    };
    push(
        state,
        json!({"type": "response", "id": id, "command": "close", "success": true,
               "data": {"nativeJoin": native_join, "joinBoundMs": 2000,
                        "nativeExitObserved": observed,
                        "nativeExitEvent": "exit", "nativeExitCode": 0,
                        "nativeExitSignal": null,
                        "sdkTransportCloseRan": true,
                        "closeTimeline": ["close_requested", "session_input_closed",
                                           "sdk_transport_close_ran", "native_join_exited"]}}),
    );
    state.stopped = true;
}
