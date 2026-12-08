#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scenario {
    Success,
    UnexpectedWrite,
    Permission,
    Cancellation,
    Disconnect,
    AuthRequired,
    AuthRequiredOnPrompt,
    Malformed,
    ProtocolMismatch,
    Oversized,
    McpNotAdvertised,
    AgentInfoAbsent,
    PlanModeConfigOption,
    PlanModeSetMode,
    PlanModeAlreadyActive,
    PlanModeOptionMissing,
    PlanModeOptionMalformed,
    PlanModeOptionAmbiguous,
    PlanModeConfirmationRejected,
    PlanModeConfirmationMissing,
    PlanModeCoalescedConfirmationAndDrift,
    PlanModeWidenedDuringTurn,
    PlanModeWidenedBetweenTurns,
    NegotiatedModelOptionsMalformed,
    ClineModelOptionMalformed,
    ClineModelOptionDuplicate,
}

#[derive(Clone, Debug)]
pub struct ObservedProcess {
    pub arguments: Vec<String>,
    pub executable: swallowtail_runtime::ExecutableRef,
    pub environment: Vec<swallowtail_runtime::EnvironmentRef>,
    pub working_resource: Option<WorkingResourceRef>,
}

#[derive(Default)]
struct AgentState {
    output: VecDeque<ProcessOutputChunk>,
    writes: Vec<Value>,
    prompt_id: Option<u64>,
    permission_cancel_sent: bool,
    stopped: bool,
    waits: usize,
    hold_wait: bool,
    wait_entered: bool,
}

struct SharedAgent {
    state: Mutex<AgentState>,
    changed: Condvar,
    harness: &'static AcpHarness,
    scenario: Scenario,
    version: String,
}

impl SharedAgent {
    fn enqueue(state: &mut AgentState, message: Value) {
        let mut bytes = serde_json::to_vec(&message).expect("fixture message serializes");
        bytes.push(b'\n');
        state
            .output
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
    }

    fn enqueue_batch(state: &mut AgentState, messages: &[Value]) {
        let mut bytes = Vec::new();
        for message in messages {
            bytes.extend(serde_json::to_vec(message).expect("fixture message serializes"));
            bytes.push(b'\n');
        }
        state
            .output
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
    }

    fn enqueue_raw(state: &mut AgentState, bytes: Vec<u8>) {
        state
            .output
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
    }

    fn handle_write(&self, chunk: ProcessInputChunk) -> Result<(), RuntimeFailure> {
        let message: Value =
            serde_json::from_slice(chunk.bytes()).map_err(|_| fixture_failure())?;
        let mut state = self.state.lock().expect("fixture agent lock poisoned");
        state.writes.push(message.clone());
        let id = message.get("id").and_then(Value::as_u64);
        match message.get("method").and_then(Value::as_str) {
            Some("initialize") => match self.scenario {
                Scenario::Malformed => {
                    Self::enqueue_raw(&mut state, b"{\n".to_vec());
                }
                Scenario::ProtocolMismatch => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": 2,
                            "agentInfo": {"name": self.harness.driver_descriptor().integration_family().as_str(), "version": self.version}
                        }
                    }),
                ),
                Scenario::AgentInfoAbsent => Self::enqueue(
                    &mut state,
                    json!({"jsonrpc": "2.0", "id": id, "result": {"protocolVersion": 1}}),
                ),
                Scenario::McpNotAdvertised => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": 1,
                            "agentCapabilities": {"mcpCapabilities": {"http": false, "sse": false}},
                            "agentInfo": {"name": self.harness.driver_descriptor().integration_family().as_str(), "version": self.version}
                        }
                    }),
                ),
                _ => {
                    let mut result = json!({
                        "protocolVersion": 1,
                        "agentCapabilities": {
                            "loadSession": true,
                            "promptCapabilities": {
                                "image": true,
                                "audio": false,
                                "embeddedContext": true
                            },
                            "mcpCapabilities": { "http": true },
                            "sessionCapabilities": {
                                "list": {},
                                "close": {}
                            }
                        },
                        "authMethods": [
                            {
                                "id": match self.harness.route_id() {
                                    "grok-build.acp" => "cached_token",
                                    "gemini-cli.acp" => "gemini-api-key",
                                    _ => "goose-provider",
                                },
                                "name": "Configure Provider",
                                "description": "Provider authentication method"
                            }
                        ]
                    });
                    match self.harness.route_id() {
                        "grok-build.acp" => {
                            result["_meta"] = json!({"agentVersion": self.version});
                        }
                        "cursor-agent.acp" => {}
                        "kimi-code.acp" => {
                            result["agentInfo"] = json!({
                                "name": "Kimi Code CLI",
                                "version": self.version
                            });
                        }
                        "gemini-cli.acp" => {
                            result["agentInfo"] = json!({
                                "name": "gemini-cli",
                                "version": self.version
                            });
                        }
                        _ => {
                            result["agentInfo"] = json!({
                                "name": self.harness.executable_name(),
                                "version": self.version
                            });
                        }
                    }
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": result
                        }),
                    );
                }
            },
            Some("authenticate") if self.harness.route_id() == "grok-build.acp" => Self::enqueue(
                &mut state,
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {}
                }),
            ),
            Some("session/new") => match self.scenario {
                Scenario::AuthRequired => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32603,
                        "message": match self.harness.route_id() {
                            "kiro.acp" | "deepagents.acp" => {
                                "not authenticated; sign in or set API key"
                            }
                            "copilot-cli.acp" => "unauthorized: not logged in",
                            "gemini-cli.acp" => "Authentication required",
                            _ => "auth_required",
                        }
                        }
                    }),
                ),
                Scenario::PlanModeConfigOption
                | Scenario::PlanModeConfirmationRejected
                | Scenario::PlanModeConfirmationMissing
                | Scenario::PlanModeCoalescedConfirmationAndDrift
                    if self.harness.route_id() == "cline.acp" =>
                {
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "sessionId": "opaque-fixture-session",
                                "modes": {
                                    "availableModes": [
                                        {"id": "plan", "name": "Plan"},
                                        {"id": "act", "name": "Act"}
                                    ],
                                    "currentModeId": "act"
                                },
                                "configOptions": [
                                    {
                                        "id": "mode",
                                        "type": "select",
                                        "category": "mode",
                                        "currentValue": "act",
                                        "options": [
                                            {"value": "plan", "name": "Plan"},
                                            {"value": "act", "name": "Act"}
                                        ]
                                    },
                                    {
                                        "id": "model",
                                        "type": "select",
                                        "category": "model",
                                        "currentValue": "claude-sonnet-4",
                                        "options": [
                                            {"value": "claude-sonnet-4", "name": "Claude Sonnet 4"},
                                            {"value": "claude-opus-4", "name": "Claude Opus 4"}
                                        ]
                                    }
                                ]
                            }
                        }),
                    );
                }
                Scenario::PlanModeSetMode | Scenario::PlanModeCoalescedConfirmationAndDrift => {
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "sessionId": "opaque-fixture-session",
                                "modes": {
                                    "availableModes": [
                                        {"id": "default", "name": "Default"},
                                        {"id": "plan", "name": "Plan"}
                                    ],
                                    "currentModeId": "default"
                                },
                                "models": {
                                    "currentModelId": "gemini-2.5-pro",
                                    "availableModels": [
                                        {"modelId": "gemini-2.5-pro", "name": "Gemini 2.5 Pro"},
                                        {"modelId": "gemini-2.5-flash", "name": "Gemini 2.5 Flash"}
                                    ]
                                }
                            }
                        }),
                    );
                }
                Scenario::PlanModeAlreadyActive
                | Scenario::PlanModeWidenedDuringTurn
                | Scenario::PlanModeWidenedBetweenTurns => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "sessionId": "opaque-fixture-session",
                            "modes": {
                                "availableModes": [
                                    {"id": "default", "name": "Default"},
                                    {"id": "plan", "name": "Plan"}
                                ],
                                "currentModeId": "plan"
                            }
                        }
                    }),
                ),
                Scenario::PlanModeOptionMissing => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "sessionId": "opaque-fixture-session"
                        }
                    }),
                ),
                Scenario::PlanModeOptionMalformed => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "sessionId": "opaque-fixture-session",
                            "configOptions": [{
                                "id": "mode",
                                "type": "toggle",
                                "category": "mode",
                                "currentValue": "act",
                                "options": [{"value": "plan"}, {"value": "act"}]
                            }]
                        }
                    }),
                ),
                Scenario::PlanModeOptionAmbiguous => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "sessionId": "opaque-fixture-session",
                            "modes": {
                                "availableModes": [
                                    {"id": "plan", "name": "Plan"},
                                    {"id": "act", "name": "Act"}
                                ],
                                "currentModeId": "plan"
                            },
                            "configOptions": [{
                                "id": "mode",
                                "type": "select",
                                "category": "mode",
                                "currentValue": "act",
                                "options": [
                                    {"value": "plan", "name": "Plan"},
                                    {"value": "act", "name": "Act"}
                                ]
                            }]
                        }
                    }),
                ),
                Scenario::NegotiatedModelOptionsMalformed => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "sessionId": "opaque-fixture-session",
                            "models": {
                                "currentModelId": "missing-model",
                                "availableModels": [
                                    {"modelId": "gemini-2.5-pro", "name": "Gemini 2.5 Pro"}
                                ]
                            }
                        }
                    }),
                ),
                Scenario::ClineModelOptionMalformed => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "sessionId": "opaque-fixture-session",
                            "configOptions": [{
                                "id": "model",
                                "type": "text",
                                "category": "model",
                                "currentValue": "claude-sonnet-4",
                                "options": [
                                    {"value": "claude-sonnet-4", "name": "Claude Sonnet 4"}
                                ]
                            }]
                        }
                    }),
                ),
                Scenario::ClineModelOptionDuplicate => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "sessionId": "opaque-fixture-session",
                            "configOptions": [
                                {
                                    "id": "model",
                                    "type": "select",
                                    "category": "model",
                                    "currentValue": "claude-sonnet-4",
                                    "options": [
                                        {"value": "claude-sonnet-4", "name": "Claude Sonnet 4"}
                                    ]
                                },
                                {
                                    "id": "model",
                                    "type": "select",
                                    "category": "model",
                                    "currentValue": "claude-opus-4",
                                    "options": [
                                        {"value": "claude-opus-4", "name": "Claude Opus 4"}
                                    ]
                                }
                            ]
                        }
                    }),
                ),
                _ => {
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "sessionId": "opaque-fixture-session",
                                "modes": {
                                    "availableModes": [
                                        {"id": "auto", "name": "auto"},
                                        {"id": "approve", "name": "approve"},
                                        {"id": "smart_approve", "name": "smart_approve"},
                                        {"id": "chat", "name": "chat"}
                                    ],
                                    "currentModeId": "approve"
                                }
                            }
                        }),
                    );
                    enqueue_session_metadata(&mut state);
                }
            },
            Some("session/set_config_option") => match self.scenario {
                Scenario::PlanModeConfigOption => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "configOptions": [{
                                "id": "mode",
                                "type": "select",
                                "category": "mode",
                                "currentValue": "plan",
                                "options": [
                                    {"value": "plan", "name": "Plan"},
                                    {"value": "act", "name": "Act"}
                                ]
                            }]
                        }
                    }),
                ),
                Scenario::PlanModeConfirmationRejected => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "configOptions": [{
                                "id": "mode",
                                "type": "select",
                                "category": "mode",
                                "currentValue": "act",
                                "options": [
                                    {"value": "plan", "name": "Plan"},
                                    {"value": "act", "name": "Act"}
                                ]
                            }]
                        }
                    }),
                ),
                Scenario::PlanModeCoalescedConfirmationAndDrift => Self::enqueue_batch(
                    &mut state,
                    &[
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "configOptions": [{
                                    "id": "mode",
                                    "type": "select",
                                    "category": "mode",
                                    "currentValue": "plan",
                                    "options": [
                                        {"value": "plan", "name": "Plan"},
                                        {"value": "act", "name": "Act"}
                                    ]
                                }]
                            }
                        }),
                        json!({
                            "jsonrpc": "2.0",
                            "method": "session/update",
                            "params": {
                                "sessionId": "opaque-fixture-session",
                                "update": {
                                    "sessionUpdate": "config_option_update",
                                    "configOptions": [{
                                        "id": "mode",
                                        "type": "select",
                                        "category": "mode",
                                        "currentValue": "act",
                                        "options": [
                                            {"value": "plan", "name": "Plan"},
                                            {"value": "act", "name": "Act"}
                                        ]
                                    }]
                                }
                            }
                        }),
                    ],
                ),
                Scenario::PlanModeConfirmationMissing => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {}
                    }),
                ),
                _ => return Err(fixture_failure()),
            },
            Some("session/set_mode") => match self.scenario {
                Scenario::PlanModeSetMode => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {}
                    }),
                ),
                Scenario::PlanModeCoalescedConfirmationAndDrift => Self::enqueue_batch(
                    &mut state,
                    &[
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {}
                        }),
                        json!({
                            "jsonrpc": "2.0",
                            "method": "session/update",
                            "params": {
                                "sessionId": "opaque-fixture-session",
                                "update": {
                                    "sessionUpdate": "current_mode_update",
                                    "currentModeId": "yolo"
                                }
                            }
                        }),
                    ],
                ),
                _ => return Err(fixture_failure()),
            },
            Some("session/prompt") => {
                state.prompt_id = id;
                match self.scenario {
                    Scenario::Success => {
                        enqueue_session_metadata(&mut state);
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": "opaque-fixture-session",
                                    "update": {
                                        "sessionUpdate": "agent_message_chunk",
                                        "content": {"type": "text", "text": "fixture "}
                                    }
                                }
                            }),
                        );
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": "opaque-fixture-session",
                                    "update": {
                                        "sessionUpdate": "agent_message_chunk",
                                        "content": {"type": "text", "text": "response."}
                                    }
                                }
                            }),
                        );
                        if let Some(prompt_id) = state.prompt_id.take() {
                            Self::enqueue(
                                &mut state,
                                json!({
                                    "jsonrpc": "2.0",
                                    "id": prompt_id,
                                    "result": {"stopReason": "end_turn"}
                                }),
                            );
                        }
                    }
                    Scenario::UnexpectedWrite => Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": 702,
                            "method": "fs/write_text_file",
                            "params": {
                                "sessionId": "opaque-fixture-session",
                                "path": "/private/fixture/src/lib.rs",
                                "content": "fixture replacement"
                            }
                        }),
                    ),
                    Scenario::Permission => {
                        let tool = if self.harness.route_id() == "goose.acp" {
                            enqueue_session_metadata(&mut state);
                            Self::enqueue(
                                &mut state,
                                json!({
                                    "jsonrpc": "2.0",
                                    "method": "session/update",
                                    "params": {
                                        "sessionId": "opaque-fixture-session",
                                        "update": {
                                            "sessionUpdate": "tool_call",
                                            "toolCallId": "tool-goose",
                                            "title": "Read fixture",
                                            "kind": "read",
                                            "status": "in_progress"
                                        }
                                    }
                                }),
                            );
                            json!({"toolCallId": "tool-goose", "title": "Read fixture", "kind": "read", "status": "pending"})
                        } else {
                            json!({"toolCallId": "tool-kiro", "status": "pending"})
                        };
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "id": 900,
                                "method": "session/request_permission",
                                "params": {
                                    "sessionId": "opaque-fixture-session",
                                    "toolCall": tool,
                                    "options": [
                                        {"optionId": "allow_always", "name": "allow_always", "kind": "allow_always"},
                                        {"optionId": "allow_once", "name": "allow_once", "kind": "allow_once"},
                                        {"optionId": "reject_once", "name": "reject_once", "kind": "reject_once"},
                                        {"optionId": "reject_always", "name": "reject_always", "kind": "reject_always"}
                                    ]
                                }
                            }),
                        );
                    }
                    Scenario::Oversized => {
                        let mut bytes = b"{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"opaque-fixture-session\",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"".to_vec();
                        bytes.extend(std::iter::repeat_n(b'x', 64 * 1024));
                        bytes.extend(br#"\"}}}"#);
                        bytes.push(b'\n');
                        Self::enqueue_raw(&mut state, bytes);
                    }
                    Scenario::Cancellation => {}
                    Scenario::Disconnect => state.stopped = true,
                    Scenario::PlanModeWidenedDuringTurn => {
                        let update = if self.harness.route_id() == "cline.acp" {
                            json!({
                                "sessionUpdate": "config_option_update",
                                "configOptions": [{
                                    "id": "mode",
                                    "type": "select",
                                    "category": "mode",
                                    "currentValue": "act",
                                    "options": [
                                        {"value": "plan", "name": "Plan"},
                                        {"value": "act", "name": "Act"}
                                    ]
                                }]
                            })
                        } else {
                            json!({
                                "sessionUpdate": "current_mode_update",
                                "currentModeId": "yolo"
                            })
                        };
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": "opaque-fixture-session",
                                    "update": update
                                }
                            }),
                        );
                    }
                    Scenario::PlanModeWidenedBetweenTurns => {
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": "opaque-fixture-session",
                                    "update": {
                                        "sessionUpdate": "agent_message_chunk",
                                        "content": {"type": "text", "text": "first turn ok"}
                                    }
                                }
                            }),
                        );
                        if let Some(prompt_id) = state.prompt_id.take() {
                            Self::enqueue(
                                &mut state,
                                json!({
                                    "jsonrpc": "2.0",
                                    "id": prompt_id,
                                    "result": {"stopReason": "end_turn"}
                                }),
                            );
                        }
                    }
                    Scenario::AuthRequired
                    | Scenario::Malformed
                    | Scenario::ProtocolMismatch
                    | Scenario::McpNotAdvertised
                    | Scenario::AgentInfoAbsent
                    | Scenario::PlanModeConfigOption
                    | Scenario::PlanModeSetMode
                    | Scenario::PlanModeAlreadyActive
                    | Scenario::PlanModeOptionMissing
                    | Scenario::PlanModeOptionMalformed
                    | Scenario::PlanModeOptionAmbiguous
                    | Scenario::PlanModeConfirmationRejected
                    | Scenario::PlanModeConfirmationMissing
                    | Scenario::PlanModeCoalescedConfirmationAndDrift
                    | Scenario::NegotiatedModelOptionsMalformed
                    | Scenario::ClineModelOptionMalformed
                    | Scenario::ClineModelOptionDuplicate => {}
                    Scenario::AuthRequiredOnPrompt => Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": {
                                "code": -32603,
                                "message": "auth_required"
                            }
                        }),
                    ),
                }
            }
            Some("session/cancel") => {
                if self.scenario == Scenario::Permission && self.harness.route_id() == "goose.acp" {
                    state.permission_cancel_sent = true;
                } else if let Some(prompt_id) = state.prompt_id.take() {
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": prompt_id,
                            "result": {"stopReason": "cancelled"}
                        }),
                    );
                }
            }
            Some("session/load") | Some("authenticate") => return Err(fixture_failure()),
            None if id == Some(900) && self.scenario == Scenario::Permission && self.harness.route_id() == "goose.acp" => {
                let outcome = &message["result"]["outcome"];
                if !state.permission_cancel_sent
                    || outcome["outcome"] != "cancelled"
                    || outcome.get("optionId").is_some()
                {
                    return Err(fixture_failure());
                }
                if let Some(prompt_id) = state.prompt_id.take() {
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "method": "session/update",
                            "params": {
                                "sessionId": "opaque-fixture-session",
                                "update": {
                                    "sessionUpdate": "tool_call_update",
                                    "toolCallId": "tool-goose",
                                    "status": "failed",
                                    "content": [{
                                        "type": "content",
                                        "content": {
                                            "type": "text",
                                            "text": "Tool call was interrupted before completing"
                                        }
                                    }]
                                }
                            }
                        }),
                    );
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": prompt_id,
                            "result": {"stopReason": "cancelled"}
                        }),
                    );
                }
            }
            None if id == Some(702) || id == Some(900) => {}
            _ => return Err(fixture_failure()),
        }
        self.changed.notify_all();
        Ok(())
    }
}

fn enqueue_session_metadata(state: &mut AgentState) {
    for update in [
        json!({"sessionUpdate": "config_option_update", "configOptions": []}),
        json!({"sessionUpdate": "current_mode_update", "currentModeId": "approve"}),
    ] {
        SharedAgent::enqueue(
            state,
            json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {"sessionId": "opaque-fixture-session", "update": update}
            }),
        );
    }
}

struct FixtureProcessHandle(Arc<SharedAgent>);

impl ProcessHandle for FixtureProcessHandle {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let result = self.0.handle_write(chunk);
        Box::pin(async move { result })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.stop()
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        Box::pin(async move {
            let mut state = self.0.state.lock().expect("fixture agent lock poisoned");
            while state.output.is_empty() && !state.stopped {
                state = self
                    .0
                    .changed
                    .wait(state)
                    .expect("fixture agent wait lock poisoned");
            }
            Ok(state.output.pop_front())
        })
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.stop()
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.stop()
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        Box::pin(async move {
            let mut state = self.0.state.lock().expect("fixture agent");
            state.wait_entered = true;
            while state.hold_wait {
                state = self
                    .0
                    .changed
                    .wait(state)
                    .expect("fixture agent wait lock poisoned");
            }
            state.waits += 1;
            Ok(ProcessExit::new(true, Some(0)))
        })
    }
}

impl FixtureProcessHandle {
    fn stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let mut state = self.0.state.lock().expect("fixture agent lock poisoned");
        state.stopped = true;
        self.0.changed.notify_all();
        Box::pin(async { Ok(()) })
    }
}
