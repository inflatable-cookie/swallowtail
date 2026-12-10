#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Scenario {
    Success,
    SemanticOverflow { message_chunks: usize },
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
    RetryObserved,
}

#[derive(Clone, Debug)]
pub(super) struct ObservedProcess {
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
    permission_replied: bool,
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

const CLAUDE_AGENT_INITIALIZE: &str =
    include_str!("../claude_agent/fixtures/claude-agent-acp-0.100.0/initialize.json");
const CLAUDE_AGENT_SESSION_NEW: &str =
    include_str!("../claude_agent/fixtures/claude-agent-acp-0.100.0/session-new.json");
const CLAUDE_AGENT_SESSION_PROMPT: &str =
    include_str!("../claude_agent/fixtures/claude-agent-acp-0.100.0/session-prompt.json");
const CLAUDE_AGENT_SESSION_CANCEL: &str =
    include_str!("../claude_agent/fixtures/claude-agent-acp-0.100.0/session-cancel.json");
const OPENCODE_INITIALIZE: &str =
    include_str!("../opencode/fixtures/opencode-acp-2.4.5/initialize.json");
const OPENCODE_SESSION_NEW: &str =
    include_str!("../opencode/fixtures/opencode-acp-2.4.5/session-new.json");
const OPENCODE_SESSION_PROMPT: &str =
    include_str!("../opencode/fixtures/opencode-acp-2.4.5/session-prompt.json");
const OPENCODE_SESSION_CANCEL: &str =
    include_str!("../opencode/fixtures/opencode-acp-2.4.5/session-cancel.json");
const OH_MY_PI_INITIALIZE: &str =
    include_str!("../oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/initialize.json");
const OH_MY_PI_SESSION_NEW: &str =
    include_str!("../oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/session-new.json");
const OH_MY_PI_SESSION_PROMPT: &str =
    include_str!("../oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/session-prompt.json");
const OH_MY_PI_SESSION_CANCEL: &str =
    include_str!("../oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/session-cancel.json");

pub(super) fn expected_session_id(harness: &AcpHarness) -> &'static str {
    match harness.route_id() {
        "claude-agent.acp" => "claude-acp-0-100-0-session",
        "opencode.acp" => "ses_opencode_2_4_5_fixture",
        "oh-my-pi.acp" => "01a254b2-85f4-7304-b1e8-7cafe4c3f3cd",
        _ => "opaque-fixture-session",
    }
}

pub(super) fn expected_prompt_output(harness: &AcpHarness) -> &'static str {
    match harness.route_id() {
        "claude-agent.acp" => "Claude display text.",
        "opencode.acp" => "Hello from fake.",
        "oh-my-pi.acp" => "Hello from omp fake.",
        _ => "fixture response.",
    }
}

fn prompt_fixture(harness: &AcpHarness) -> Option<Value> {
    let raw = match harness.route_id() {
        "claude-agent.acp" => CLAUDE_AGENT_SESSION_PROMPT,
        "opencode.acp" => OPENCODE_SESSION_PROMPT,
        "oh-my-pi.acp" => OH_MY_PI_SESSION_PROMPT,
        _ => return None,
    };
    Some(serde_json::from_str(raw).expect("frozen session-prompt fixture"))
}

fn cancel_fixture(harness: &AcpHarness) -> Option<Value> {
    let raw = match harness.route_id() {
        "claude-agent.acp" => CLAUDE_AGENT_SESSION_CANCEL,
        "opencode.acp" => OPENCODE_SESSION_CANCEL,
        "oh-my-pi.acp" => OH_MY_PI_SESSION_CANCEL,
        _ => return None,
    };
    Some(serde_json::from_str(raw).expect("frozen session-cancel fixture"))
}

fn agent_name(harness: &AcpHarness) -> &'static str {
    match harness.route_id() {
        "claude-agent.acp" => "@agentclientprotocol/claude-agent-acp",
        "opencode.acp" => "OpenCode",
        "oh-my-pi.acp" => "oh-my-pi",
        "gemini-cli.acp" => "gemini-cli",
        _ => harness.executable_name(),
    }
}

fn auth_error_message(harness: &AcpHarness) -> &'static str {
    match harness.route_id() {
        "kiro.acp" | "deepagents.acp" => "not authenticated; sign in or set API key",
        "copilot-cli.acp" => "unauthorized: not logged in",
        "claude-agent.acp" | "gemini-cli.acp" => "Authentication required",
        "opencode.acp" => "not authenticated",
        "oh-my-pi.acp" => "not authenticated; missing API key",
        _ => "auth_required",
    }
}

fn session_new_result(harness: &AcpHarness) -> Value {
    match harness.route_id() {
        "claude-agent.acp" => {
            let fixture: Value =
                serde_json::from_str(CLAUDE_AGENT_SESSION_NEW).expect("frozen Claude session/new");
            fixture["result"].clone()
        }
        "opencode.acp" => {
            let fixture: Value = serde_json::from_str(OPENCODE_SESSION_NEW)
                .expect("frozen OpenCode 2.4.5 session/new");
            fixture["result"].clone()
        }
        "oh-my-pi.acp" => {
            let fixture: Value = serde_json::from_str(OH_MY_PI_SESSION_NEW)
                .expect("frozen Oh My Pi 18.3.4 session/new");
            fixture["result"].clone()
        }
        _ => json!({
            "sessionId": expected_session_id(harness),
            "modes": {
                "availableModes": [
                    {"id": "auto", "name": "auto"},
                    {"id": "approve", "name": "approve"},
                    {"id": "smart_approve", "name": "smart_approve"},
                    {"id": "chat", "name": "chat"}
                ],
                "currentModeId": "approve"
            }
        }),
    }
}

fn permission_options(harness: &AcpHarness) -> Value {
    if harness.route_id() == "claude-agent.acp" {
        let fixture: Value =
            serde_json::from_str(CLAUDE_AGENT_SESSION_NEW).expect("frozen Claude session/new");
        return fixture["permission_options"].clone();
    }
    json!([
        {"optionId": "allow_always", "name": "allow_always", "kind": "allow_always"},
        {"optionId": "allow_once", "name": "allow_once", "kind": "allow_once"},
        {"optionId": "reject_once", "name": "reject_once", "kind": "reject_once"},
        {"optionId": "reject_always", "name": "reject_always", "kind": "reject_always"}
    ])
}

fn initialize_result(harness: &AcpHarness, version: &str) -> Value {
    match harness.route_id() {
        "claude-agent.acp" => {
            let mut result: Value =
                serde_json::from_str(CLAUDE_AGENT_INITIALIZE).expect("frozen Claude initialize");
            if result["agentInfo"]["version"] != version {
                result["agentInfo"]["version"] = json!(version);
            }
            result
        }
        "opencode.acp" => {
            let mut result: Value =
                serde_json::from_str(OPENCODE_INITIALIZE).expect("frozen OpenCode 2.4.5 initialize");
            if result["agentInfo"]["version"] != version {
                result["agentInfo"]["version"] = json!(version);
            }
            result
        }
        "oh-my-pi.acp" => {
            let mut result: Value =
                serde_json::from_str(OH_MY_PI_INITIALIZE).expect("frozen Oh My Pi 18.3.4 initialize");
            if result["agentInfo"]["version"] != version {
                result["agentInfo"]["version"] = json!(version);
            }
            result
        }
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
                        "id": match harness.route_id() {
                            "grok-build.acp" => "cached_token",
                            "gemini-cli.acp" => "gemini-api-key",
                            _ => "goose-provider",
                        },
                        "name": "Configure Provider",
                        "description": "Provider authentication method"
                    }
                ]
            });
            match harness.route_id() {
                "grok-build.acp" => {
                    result["_meta"] = json!({"agentVersion": version});
                }
                "cursor-agent.acp" => {}
                "kimi-code.acp" => {
                    result["agentInfo"] = json!({
                        "name": "Kimi Code CLI",
                        "version": version
                    });
                }
                _ => {
                    result["agentInfo"] = json!({
                        "name": agent_name(harness),
                        "version": version
                    });
                }
            }
            result
        }
    }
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
                            "agentInfo": {"name": agent_name(self.harness), "version": self.version}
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
                            "agentInfo": {"name": agent_name(self.harness), "version": self.version}
                        }
                    }),
                ),
                _ => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": initialize_result(self.harness, &self.version),
                    }),
                ),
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
                            "code": swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
                            "message": auth_error_message(self.harness)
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
                            "result": session_new_result(self.harness)
                        }),
                    );
                    // SemanticOverflow asserts exact buffer capacity accounting for
                    // the prompt turn. Session-new metadata (`config_option_update`
                    // / `current_mode_update`) races turn registration: handled
                    // before `start_turn` it is ignored, after it consumes two
                    // `Progress` slots and shifts the overflow boundary so the
                    // 63-chunk case ends on `OutputDelta` instead of `Activity`.
                    // Withhold it here so the overflow stimulus is deterministic;
                    // Contract 009 coverage does not depend on it.
                    if !matches!(self.scenario, Scenario::SemanticOverflow { .. }) {
                        enqueue_session_metadata(&mut state, self.harness);
                    }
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
                let session_id = expected_session_id(self.harness);
                state.prompt_id = id;
                match self.scenario {
                    Scenario::Success => {
                        if let Some(fixture) = prompt_fixture(self.harness) {
                            for update in fixture["updates"]
                                .as_array()
                                .expect("prompt fixture updates array")
                            {
                                Self::enqueue(
                                    &mut state,
                                    json!({
                                        "jsonrpc": "2.0",
                                        "method": "session/update",
                                        "params": {
                                            "sessionId": session_id,
                                            "update": update
                                        }
                                    }),
                                );
                            }
                            if let Some(prompt_id) = state.prompt_id.take() {
                                Self::enqueue(
                                    &mut state,
                                    json!({
                                        "jsonrpc": "2.0",
                                        "id": prompt_id,
                                        "result": fixture["result"]
                                    }),
                                );
                            }
                        } else {
                            enqueue_session_metadata(&mut state, self.harness);
                            Self::enqueue(
                                &mut state,
                                json!({
                                    "jsonrpc": "2.0",
                                    "method": "session/update",
                                    "params": {
                                        "sessionId": session_id,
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
                                        "sessionId": session_id,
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
                    }
                    Scenario::SemanticOverflow { message_chunks } => {
                        for _ in 0..message_chunks {
                            Self::enqueue(
                                &mut state,
                                json!({
                                    "jsonrpc": "2.0",
                                    "method": "session/update",
                                    "params": {
                                        "sessionId": session_id,
                                        "update": {
                                            "sessionUpdate": "agent_message_chunk",
                                            "content": {"type": "text", "text": "text"}
                                        }
                                    }
                                }),
                            );
                        }
                        let prompt_id = state.prompt_id.take().expect("prompt request id");
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "id": prompt_id,
                                "result": {"stopReason": "end_turn"}
                            }),
                        );
                    }
                    Scenario::UnexpectedWrite => Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": 702,
                            "method": "fs/write_text_file",
                            "params": {
                                "sessionId": session_id,
                                "path": "/private/fixture/src/lib.rs",
                                "content": "fixture replacement"
                            }
                        }),
                    ),
                    Scenario::Permission => {
                        let tool = if self.harness.route_id() == "goose.acp" {
                            enqueue_session_metadata(&mut state, self.harness);
                            Self::enqueue(
                                &mut state,
                                json!({
                                    "jsonrpc": "2.0",
                                    "method": "session/update",
                                    "params": {
                                        "sessionId": session_id,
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
                            json!({
                                "toolCallId": format!("tool-{}", self.harness.route_id()),
                                "status": "pending"
                            })
                        };
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "id": 900,
                                "method": "session/request_permission",
                                "params": {
                                    "sessionId": session_id,
                                    "toolCall": tool,
                                    "options": permission_options(self.harness)
                                }
                            }),
                        );
                    }
                    Scenario::Oversized => {
                        let prefix = format!(
                            "{{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{{\"sessionId\":\"{session_id}\",\"update\":{{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{{\"type\":\"text\",\"text\":\""
                        );
                        let mut bytes = prefix.into_bytes();
                        bytes.extend(std::iter::repeat_n(b'x', 64 * 1024));
                        bytes.extend(br#"\"}}}"#);
                        bytes.push(b'\n');
                        Self::enqueue_raw(&mut state, bytes);
                    }
                    Scenario::Cancellation => {
                        if let Some(fixture) = cancel_fixture(self.harness) {
                            for update in fixture["pre_cancel_updates"]
                                .as_array()
                                .expect("cancel fixture pre_cancel_updates")
                            {
                                Self::enqueue(
                                    &mut state,
                                    json!({
                                        "jsonrpc": "2.0",
                                        "method": "session/update",
                                        "params": {
                                            "sessionId": session_id,
                                            "update": update
                                        }
                                    }),
                                );
                            }
                        }
                    }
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
                    Scenario::RetryObserved => {
                        let fixture: Value = serde_json::from_str(OPENCODE_SESSION_CANCEL)
                            .expect("frozen opencode cancel fixture");
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": session_id,
                                    "update": fixture["post_cancel_updates"][0]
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
                                "code": swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
                                "message": auth_error_message(self.harness)
                            }
                        }),
                    ),
                }
            }
            Some("session/cancel") => {
                let session_id = expected_session_id(self.harness);
                if self.scenario == Scenario::Permission && !state.permission_replied {
                    return Err(fixture_failure());
                }
                if let Some(prompt_id) = state.prompt_id.take() {
                    if self.scenario == Scenario::Permission && self.harness.route_id() == "goose.acp" {
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": session_id,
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
                    }
                    if let Some(fixture) = cancel_fixture(self.harness) {
                        for update in fixture["post_cancel_updates"]
                            .as_array()
                            .expect("cancel fixture post_cancel_updates")
                        {
                            Self::enqueue(
                                &mut state,
                                json!({
                                    "jsonrpc": "2.0",
                                    "method": "session/update",
                                    "params": {
                                        "sessionId": session_id,
                                        "update": update
                                    }
                                }),
                            );
                        }
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "id": prompt_id,
                                "result": fixture["result"]
                            }),
                        );
                    } else {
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
            }
            None if id == Some(900) && self.scenario == Scenario::Permission => {
                let outcome = &message["result"]["outcome"];
                if outcome["outcome"] != "cancelled" || outcome.get("optionId").is_some() {
                    return Err(fixture_failure());
                }
                state.permission_replied = true;
            }
            None if id == Some(702) || id == Some(900) => {}
            _ => return Err(fixture_failure()),
        }
        self.changed.notify_all();
        Ok(())
    }
}

fn enqueue_session_metadata(state: &mut AgentState, harness: &AcpHarness) {
    let session_id = expected_session_id(harness);
    match harness.route_id() {
        "opencode.acp" => {
            let fixture: Value = serde_json::from_str(OPENCODE_SESSION_NEW)
                .expect("frozen OpenCode 2.4.5 session/new");
            SharedAgent::enqueue(
                state,
                json!({
                    "jsonrpc": "2.0",
                    "method": "session/update",
                    "params": {
                        "sessionId": session_id,
                        "update": fixture["post_session_new_update"]
                    }
                }),
            );
        }
        "claude-agent.acp" | "oh-my-pi.acp" => {}
        _ => {
            for update in [
                json!({"sessionUpdate": "config_option_update", "configOptions": []}),
                json!({"sessionUpdate": "current_mode_update", "currentModeId": "approve"}),
            ] {
                SharedAgent::enqueue(
                    state,
                    json!({
                        "jsonrpc": "2.0",
                        "method": "session/update",
                        "params": {"sessionId": session_id, "update": update}
                    }),
                );
            }
        }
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
