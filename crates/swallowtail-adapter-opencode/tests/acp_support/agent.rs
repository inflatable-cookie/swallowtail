#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scenario {
    Success,
    #[allow(dead_code)]
    HttpMcpHonour,
    #[allow(dead_code)]
    ShippedPrompt(&'static str),
    UnexpectedWrite,
    Permission,
    Cancellation,
    Disconnect,
    AuthRequired,
    Malformed,
    ProtocolMismatch,
    Oversized,
}

#[derive(Clone, Debug)]
pub struct ObservedProcess {
    pub arguments: Vec<String>,
    pub environment_count: usize,
    pub working_resource: Option<WorkingResourceRef>,
}

#[derive(Default)]
struct AgentState {
    output: VecDeque<ProcessOutputChunk>,
    writes: Vec<Value>,
    prompt_id: Option<u64>,
    stopped: bool,
    http_mcp: Option<(String, Vec<(String, String)>)>,
}

struct SharedAgent {
    state: Mutex<AgentState>,
    changed: Condvar,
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
                            "agentInfo": {"name": "opencode", "version": self.version}
                        }
                    }),
                ),
                _ => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": 1
                        }
                    }),
                ),
            },
            Some("session/new") => match self.scenario {
                Scenario::AuthRequired => Self::enqueue(
                    &mut state,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32603,
                            "message": "Unauthorized"
                        }
                    }),
                ),
                Scenario::HttpMcpHonour => {
                    let placement = message.get("params").and_then(placement_from_session_new);
                    drop(state);
                    if let Some((url, headers)) = placement.as_ref() {
                        let _ = connect_and_list(url, headers);
                    }
                    let mut state = self.state.lock().expect("fixture agent lock poisoned");
                    state.http_mcp = placement;
                    // Send session-scoped metadata before the session/new response
                    // so the pump processes it while no turn is active instead of
                    // racing with the caller's start_turn().
                    enqueue_session_metadata(&mut state);
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "sessionId": "opaque-fixture-session"
                            }
                        }),
                    );
                }
                _ => {
                    // Send session-scoped metadata before the session/new response
                    // so the pump processes it while no turn is active instead of
                    // racing with the caller's start_turn().
                    enqueue_session_metadata(&mut state);
                    Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "sessionId": "opaque-fixture-session"
                            }
                        }),
                    );
                }
            },
            Some("session/prompt") => {
                state.prompt_id = id;
                match self.scenario {
                    Scenario::HttpMcpHonour => {
                        let prompt_id = state.prompt_id.take();
                        let placement = state.http_mcp.clone();
                        drop(state);
                        let result = placement
                            .as_ref()
                            .and_then(|(url, headers)| call_ping(url, headers).ok())
                            .unwrap_or_else(|| "missing-tool-result".to_owned());
                        let mut state = self.state.lock().expect("fixture agent lock poisoned");
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": "opaque-fixture-session",
                                    "update": {
                                        "sessionUpdate": "tool_call",
                                        "toolCallId": "tool-mcp-ping",
                                        "title": "ping",
                                        "kind": "other",
                                        "status": "in_progress"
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
                                        "sessionUpdate": "tool_call_update",
                                        "toolCallId": "tool-mcp-ping",
                                        "status": "completed",
                                        "content": [{"type":"content","content":{"type":"text","text": result}}]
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
                                        "content": {"type": "text", "text": result}
                                    }
                                }
                            }),
                        );
                        if let Some(prompt_id) = prompt_id {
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
                    Scenario::ShippedPrompt(case) => {
                        let corpus: Value = serde_json::from_str(include_str!(
                            "../fixtures/opencode-acp-1.19-proof/prompt-frames.json"
                        ))
                        .expect("valid retained ACP wire corpus");
                        let frames = corpus[case].as_array().expect("retained prompt case");
                        for mut frame in frames.iter().cloned() {
                            if frame.get("method").is_none() {
                                frame["id"] = json!(state.prompt_id.take().expect("prompt id"));
                            }
                            Self::enqueue(&mut state, frame);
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
                    Scenario::Permission => Self::enqueue(
                        &mut state,
                        json!({
                            "jsonrpc": "2.0",
                            "id": 900,
                            "method": "session/request_permission",
                            "params": {
                                "sessionId": "opaque-fixture-session",
                                "toolCall": {"toolCallId": "tool-opencode", "status": "pending"},
                                "options": [
                                    {"optionId": "allow_always", "name": "allow_always", "kind": "allow_always"},
                                    {"optionId": "allow_once", "name": "allow_once", "kind": "allow_once"},
                                    {"optionId": "reject_once", "name": "reject_once", "kind": "reject_once"},
                                    {"optionId": "reject_always", "name": "reject_always", "kind": "reject_always"}
                                ]
                            }
                        }),
                    ),
                    Scenario::Oversized => {
                        Self::enqueue(
                            &mut state,
                            json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": "opaque-fixture-session",
                                    "update": {
                                        "sessionUpdate": "tool_call_update",
                                        "toolCallId": "tool-1",
                                        "status": "completed",
                                        "rawOutput": {"attachments": [{
                                            "type": "file",
                                            "mime": "image/png",
                                            "url": format!("data:image/png;base64,{}", "A".repeat(64 * 1024))
                                        }]}
                                    }
                                }
                            }),
                        );
                    }
                    Scenario::Cancellation => {}
                    Scenario::Disconnect => state.stopped = true,
                    Scenario::AuthRequired
                    | Scenario::Malformed
                    | Scenario::ProtocolMismatch => {}
                }
            }
            Some("session/cancel") => {
                if let Some(prompt_id) = state.prompt_id.take() {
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
            Some("session/close") => Self::enqueue(
                &mut state,
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {}
                }),
            ),
            Some("session/load") | Some("authenticate") => return Err(fixture_failure()),
            None if id == Some(900) => {}
            None if id == Some(702) => {}
            _ => return Err(fixture_failure()),
        }
        self.changed.notify_all();
        Ok(())
    }
}

fn enqueue_session_metadata(state: &mut AgentState) {
    SharedAgent::enqueue(
        state,
        json!({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "opaque-fixture-session",
                "update": {
                    "sessionUpdate": "available_commands_update",
                    "availableCommands": [{"name": "context", "description": "fixture"}]
                }
            }
        }),
    );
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
        Box::pin(async { Ok(ProcessExit::new(true, Some(0))) })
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
