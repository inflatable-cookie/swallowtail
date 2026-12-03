use super::{ProcessState, Scenario, fixture_failure};
use serde_json::{Value, json};
use swallowtail_runtime::{ProcessOutputChunk, ProcessOutputStream, RuntimeFailure};

pub(super) fn respond(
    scenario: Scenario,
    command: &Value,
    state: &mut ProcessState,
) -> Result<(), RuntimeFailure> {
    let kind = command
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(fixture_failure)?;
    let id = command.get("id").and_then(Value::as_str);
    match kind {
        "get_available_models" => {
            if matches!(scenario, Scenario::Hold) {
                return Ok(());
            }
            if matches!(scenario, Scenario::Disconnect) {
                state.stopped = true;
                return Ok(());
            }
            let response_command = if matches!(scenario, Scenario::ResponseMismatch) {
                "get_state"
            } else {
                "get_available_models"
            };
            let (success, data) = match scenario {
                Scenario::ProviderFailure => (
                    false,
                    json!({"error": "fixture private provider catalogue error"}),
                ),
                Scenario::Malformed => (true, json!({"models": "invalid"})),
                _ => (
                    true,
                    json!({
                        "models": [
                            {
                                "id": "fixture-model",
                                "name": "Fixture Model",
                                "api": "anthropic-messages",
                                "provider": "fixture-provider",
                                "baseUrl": "https://fixture-private.invalid",
                                "reasoning": true,
                                "input": ["text", "image"],
                                "contextWindow": 200000,
                                "maxTokens": 8192,
                                "cost": {"input": 1.0, "output": 2.0}
                            },
                            {
                                "id": "fixture-text-model",
                                "name": "Fixture Text Model",
                                "api": "openai-completions",
                                "provider": "fixture-provider",
                                "baseUrl": "https://fixture-private.invalid",
                                "reasoning": false,
                                "input": ["text"],
                                "contextWindow": 128000,
                                "maxTokens": 4096,
                                "cost": {"input": 0.0, "output": 0.0}
                            }
                        ]
                    }),
                ),
            };
            output(
                state,
                json!({
                    "id": id,
                    "type": "response",
                    "command": response_command,
                    "success": success,
                    "data": data
                }),
            );
        }
        "set_auto_retry"
        | "set_auto_compaction"
        | "set_steering_mode"
        | "set_follow_up_mode"
        | "steer"
        | "follow_up" => {
            let data = if matches!(scenario, Scenario::ScheduledHandled) {
                json!({"disposition": "handled"})
            } else {
                json!({"disposition": "queued"})
            };
            output(
                state,
                json!({"id": id, "type": "response", "command": kind, "success": true, "data": data}),
            );
            if kind == "follow_up" && !matches!(scenario, Scenario::ScheduledHandled) {
                output(
                    state,
                    json!({"type": "message_update", "message": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "fixture answer", "partial": {}}}),
                );
                output(
                    state,
                    json!({"type": "extension_ui_request", "id": "ui-dialog-1", "method": "select", "title": "fixture title", "options": ["Allow", "Block"], "timeout": 10000}),
                );
                output(
                    state,
                    json!({"type": "extension_ui_request", "id": "ui-display-1", "method": "notify", "message": "fixture notice"}),
                );
            }
        }
        "get_state" => {
            let provider = if matches!(scenario, Scenario::StateMismatch) {
                "wrong-provider"
            } else {
                "fixture-provider"
            };
            output(
                state,
                json!({"id": id, "type": "response", "command": "get_state", "success": true, "data": {"model": {"id": "fixture-model", "provider": provider}, "isStreaming": false, "isCompacting": false, "steeringMode": "one-at-a-time", "followUpMode": "one-at-a-time", "autoCompactionEnabled": false, "pendingMessageCount": 0}}),
            );
        }
        "prompt" => {
            let response_command = if matches!(scenario, Scenario::ResponseMismatch) {
                "follow_up"
            } else {
                "prompt"
            };
            let disposition = match scenario {
                Scenario::PromptHandled => Some("handled"),
                Scenario::PromptInvalidDisposition => Some("future"),
                Scenario::PromptMissingDisposition => None,
                _ => Some("started"),
            };
            let mut response =
                json!({"id": id, "type": "response", "command": response_command, "success": true});
            if let Some(disposition) = disposition {
                response["data"] = json!({"disposition": disposition});
            }
            output(state, response);
            if matches!(
                scenario,
                Scenario::PromptHandled
                    | Scenario::PromptInvalidDisposition
                    | Scenario::PromptMissingDisposition
            ) {
                return Ok(());
            }
            output(state, json!({"type": "agent_start"}));
            match scenario {
                Scenario::Complete => {
                    output(
                        state,
                        json!({"type": "message_update", "message": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "fixture answer", "partial": {}}}),
                    );
                    settled(state, None);
                }
                Scenario::CurrentComplete => settled(state, Some(false)),
                Scenario::AgentAborted => settled(state, Some(true)),
                Scenario::SettledMissingAborted => settled(state, None),
                Scenario::Disconnect => state.stopped = true,
                Scenario::Malformed => state.output.push_back(ProcessOutputChunk::new(
                    ProcessOutputStream::Stdout,
                    b"{not-json}\n".to_vec(),
                )),
                Scenario::ProviderFailure => output(
                    state,
                    json!({"type": "extension_error", "message": "fixture provider secret"}),
                ),
                Scenario::PromptUi => {
                    output(
                        state,
                        json!({"type": "extension_ui_request", "id": "ui-dialog-run", "method": "select", "title": "fixture title", "options": ["Allow", "Block"], "timeout": 10000}),
                    );
                    output(
                        state,
                        json!({"type": "extension_ui_request", "id": "ui-display-run", "method": "notify", "message": "fixture notice"}),
                    );
                }
                Scenario::RetryDrift => output(
                    state,
                    json!({"type": "auto_retry_start", "attempt": 1, "delayMs": 1}),
                ),
                Scenario::SummarizationRetryDrift => output(
                    state,
                    json!({"type": "summarization_retry_attempt_start", "source": "compaction", "reason": "threshold"}),
                ),
                Scenario::CacheWarmTwoTurns => {
                    let prompt_count = state
                        .input
                        .iter()
                        .filter(|entry| entry["type"] == "prompt")
                        .count();
                    if prompt_count == 1 {
                        output(
                            state,
                            json!({"type": "message_start", "message": {"role": "assistant"}}),
                        );
                        output(
                            state,
                            json!({"type": "message_update", "message": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "turn one answer", "partial": {}}}),
                        );
                        output(
                            state,
                            json!({"type": "message_end", "message": {"role": "assistant", "stopReason": "stop", "usage": {"input": 100, "output": 20, "cacheRead": 10, "cacheWrite": 5}}}),
                        );
                        output(
                            state,
                            json!({"type": "agent_end", "messages": [], "willRetry": false}),
                        );
                        output(state, json!({"type": "agent_settled", "aborted": false}));
                    } else {
                        output(
                            state,
                            json!({"type": "message_start", "message": {"role": "assistant"}}),
                        );
                        output(
                            state,
                            json!({
                                "type": "entry_appended",
                                "entry": {
                                    "type": "usage",
                                    "id": "warm-active-1",
                                    "parentId": "msg-1",
                                    "timestamp": "2026-12-03T12:00:05.000Z",
                                    "kind": "cache_warm",
                                    "provider": "fixture-provider",
                                    "model": "fixture-model",
                                    "usage": {
                                        "input": 777,
                                        "output": 1,
                                        "cacheRead": 6666,
                                        "cacheWrite": 0,
                                        "totalTokens": 7444,
                                        "cost": {
                                            "input": 0.002331,
                                            "output": 0.000015,
                                            "cacheRead": 0.0019998,
                                            "cacheWrite": 0.0,
                                            "total": 0.0043458
                                        }
                                    }
                                }
                            }),
                        );
                        output(
                            state,
                            json!({"type": "message_update", "message": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "turn two answer", "partial": {}}}),
                        );
                        output(
                            state,
                            json!({"type": "message_end", "message": {"role": "assistant", "stopReason": "stop", "usage": {"input": 50, "output": 10, "cacheRead": 40, "cacheWrite": 0}}}),
                        );
                        output(
                            state,
                            json!({"type": "agent_end", "messages": [], "willRetry": false}),
                        );
                        output(state, json!({"type": "agent_settled", "aborted": false}));
                    }
                }
                Scenario::ToolSuccessAndBodyError => {
                    let prompt_count = state
                        .input
                        .iter()
                        .filter(|entry| entry["type"] == "prompt")
                        .count();
                    if prompt_count == 1 {
                        // Successful tool execution (body entered -> durationMs present, isError false).
                        output(
                            state,
                            json!({"type": "tool_execution_start", "toolCallId": "call_ok", "toolName": "read", "args": {"path": "README.md"}}),
                        );
                        output(
                            state,
                            json!({"type": "tool_execution_end", "toolCallId": "call_ok", "toolName": "read", "result": {"content": [{"type": "text", "text": "ok"}], "details": {}}, "isError": false, "durationMs": 12}),
                        );
                        output(
                            state,
                            json!({"type": "message_update", "message": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "read ok", "partial": {}}}),
                        );
                        settled(state, Some(false));
                    } else {
                        // Error after body entry (durationMs present, isError true).
                        output(
                            state,
                            json!({"type": "tool_execution_start", "toolCallId": "call_body_err", "toolName": "read", "args": {"path": "missing.txt"}}),
                        );
                        output(
                            state,
                            json!({"type": "tool_execution_end", "toolCallId": "call_body_err", "toolName": "read", "result": {"content": [{"type": "text", "text": "ENOENT"}], "details": {}}, "isError": true, "durationMs": 7}),
                        );
                        output(
                            state,
                            json!({"type": "message_update", "message": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "handled error", "partial": {}}}),
                        );
                        settled(state, Some(false));
                    }
                }
                Scenario::ToolPreExecRejectionAndAbortedBatch => {
                    let prompt_count = state
                        .input
                        .iter()
                        .filter(|entry| entry["type"] == "prompt")
                        .count();
                    if prompt_count == 1 {
                        // Pre-execution rejection (no durationMs, isError true).
                        output(
                            state,
                            json!({"type": "tool_execution_start", "toolCallId": "call_pre_err", "toolName": "unknown_tool", "args": {}}),
                        );
                        output(
                            state,
                            json!({"type": "tool_execution_end", "toolCallId": "call_pre_err", "toolName": "unknown_tool", "result": {"content": [{"type": "text", "text": "Tool unknown_tool not found"}], "details": {}}, "isError": true}),
                        );
                        output(
                            state,
                            json!({"type": "message_update", "message": {}, "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": "handled rejection", "partial": {}}}),
                        );
                        settled(state, Some(false));
                    } else {
                        // Interrupted two-tool batch (1.6.0+): emit call_1 start and hold until
                        // the caller explicitly requests cancellation (abort command).
                        output(
                            state,
                            json!({"type": "tool_execution_start", "toolCallId": "call_1", "toolName": "read", "args": {"path": "a.rs"}}),
                        );
                    }
                }
                Scenario::Hold
                | Scenario::AbortRejected
                | Scenario::ResponseMismatch
                | Scenario::StateMismatch
                | Scenario::ScheduledHandled => {}
                Scenario::PromptHandled
                | Scenario::PromptInvalidDisposition
                | Scenario::PromptMissingDisposition => unreachable!(),
            }
        }
        "extension_ui_response" => {
            if command.get("cancelled").and_then(Value::as_bool) != Some(true) {
                settled(state, None);
            }
        }
        "abort" => {
            if matches!(scenario, Scenario::AbortRejected) {
                output(
                    state,
                    json!({"id": id, "type": "response", "command": "abort", "success": false}),
                );
                return Ok(());
            }
            output(
                state,
                json!({"id": id, "type": "response", "command": "abort", "success": true}),
            );
            if matches!(scenario, Scenario::ToolPreExecRejectionAndAbortedBatch) {
                output(
                    state,
                    json!({"type": "tool_execution_end", "toolCallId": "call_1", "toolName": "read", "result": {"content": [{"type": "text", "text": "Operation aborted"}], "details": {}}, "isError": true, "durationMs": 4}),
                );
                output(
                    state,
                    json!({"type": "tool_execution_start", "toolCallId": "call_2", "toolName": "grep", "args": {"pattern": "foo"}}),
                );
                output(
                    state,
                    json!({"type": "tool_execution_end", "toolCallId": "call_2", "toolName": "grep", "result": {"content": [{"type": "text", "text": "Operation aborted"}], "details": {}}, "isError": true}),
                );
                settled(state, Some(true));
            } else {
                settled(state, Some(false));
            }
        }
        _ => return Err(fixture_failure()),
    }
    Ok(())
}

fn settled(state: &mut ProcessState, aborted: Option<bool>) {
    output(
        state,
        json!({
            "type": "message_end",
            "message": {
                "role": "assistant",
                "content": [],
                "api": "anthropic-messages",
                "provider": "fixture-provider",
                "model": "fixture-model",
                "usage": {
                    "input": 12,
                    "output": 4,
                    "cacheRead": 3,
                    "cacheWrite": 2,
                    "cost": {
                        "input": 0.001,
                        "output": 0.002,
                        "cacheRead": 0.0001,
                        "cacheWrite": 0.0002,
                        "total": 0.0033
                    }
                },
                "stopReason": "stop",
                "timestamp": 1
            }
        }),
    );
    output(
        state,
        json!({
            "type": "message_end",
            "message": {
                "role": "assistant",
                "content": [],
                "api": "anthropic-messages",
                "provider": "fixture-provider",
                "model": "fixture-model",
                "usage": {
                    "input": 8,
                    "output": 6,
                    "cacheRead": 1,
                    "cacheWrite": 0,
                    "cost": {
                        "input": 0.001,
                        "output": 0.003,
                        "cacheRead": 0.0001,
                        "cacheWrite": 0.0,
                        "total": 0.0041
                    }
                },
                "stopReason": "stop",
                "timestamp": 2
            }
        }),
    );
    output(
        state,
        json!({"type": "agent_end", "messages": [], "willRetry": false}),
    );
    let event = match aborted {
        Some(aborted) => json!({"type": "agent_settled", "aborted": aborted}),
        None => json!({"type": "agent_settled"}),
    };
    output(state, event);
}

fn output(state: &mut ProcessState, value: Value) {
    let mut bytes = serde_json::to_vec(&value).expect("Pi fixture JSON serializes");
    bytes.push(b'\n');
    state
        .output
        .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
}
