use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use swallowtail_core::sync::MutexExt as _;

const SELECTED_SCHEMA: &str =
    include_str!("../../../tests/fixtures/opencode-http-2.4.5/selected-openapi.json");
const READ_SCHEMA: &str =
    include_str!("../../../tests/fixtures/opencode-http-2.4.5/read-openapi.json");
const INTERACTIVE_SCHEMA: &str =
    include_str!("../../../tests/fixtures/opencode-http-2.4.5/interactive-openapi.json");

fn selected_schema() -> &'static Value {
    static DOC: OnceLock<Value> = OnceLock::new();
    DOC.get_or_init(|| serde_json::from_str(SELECTED_SCHEMA).expect("selected schema parses"))
}

fn read_schema() -> &'static Value {
    static DOC: OnceLock<Value> = OnceLock::new();
    DOC.get_or_init(|| serde_json::from_str(READ_SCHEMA).expect("read schema parses"))
}

fn interactive_schema() -> &'static Value {
    static DOC: OnceLock<Value> = OnceLock::new();
    DOC.get_or_init(|| serde_json::from_str(INTERACTIVE_SCHEMA).expect("interactive schema parses"))
}

#[derive(Clone, Default)]
pub(super) struct Gate {
    inner: Arc<(Mutex<GateState>, Condvar)>,
}

#[derive(Default)]
struct GateState {
    entered: bool,
    released: bool,
}

impl Gate {
    pub(super) fn wait_until_entered(&self) {
        let (lock, condvar) = &*self.inner;
        let mut state = lock.lock_unpoisoned();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !state.entered {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(!remaining.is_zero(), "timed out waiting for gate entry");
            let (next, _) = condvar
                .wait_timeout(state, remaining)
                .expect("gate lock poisoned");
            state = next;
        }
    }

    pub(super) fn release(&self) {
        let (lock, condvar) = &*self.inner;
        let mut state = lock.lock_unpoisoned();
        state.released = true;
        condvar.notify_all();
    }

    fn enter_and_wait(&self, stop: &AtomicBool) {
        let (lock, condvar) = &*self.inner;
        let mut state = lock.lock_unpoisoned();
        state.entered = true;
        condvar.notify_all();
        while !state.released && !stop.load(Ordering::SeqCst) {
            let (next, _) = condvar
                .wait_timeout(state, Duration::from_millis(10))
                .expect("gate lock poisoned");
            state = next;
        }
    }
}

#[derive(Clone)]
pub(super) struct SessionRecord {
    pub(super) id: String,
    pub(super) parent_id: Option<String>,
    pub(super) directory: String,
    pub(super) title: Option<String>,
    pub(super) updated: u64,
    pub(super) busy: Option<u64>,
    pub(super) idle: Option<u64>,
    pub(super) outcome: Option<String>,
    pub(super) tokens: Value,
    pub(super) rules: Option<Value>,
    model: Option<Value>,
}

impl SessionRecord {
    pub(super) fn new(id: &str, directory: &str) -> Self {
        Self {
            id: id.to_owned(),
            parent_id: None,
            directory: directory.to_owned(),
            title: Some("Fixture session".to_owned()),
            updated: 2,
            busy: None,
            idle: None,
            outcome: None,
            tokens: json!({"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}),
            rules: None,
            model: None,
        }
    }

    fn to_json(&self) -> Value {
        let mut time = Map::new();
        time.insert("created".to_owned(), json!(1));
        time.insert("updated".to_owned(), json!(self.updated));
        if let Some(busy) = self.busy {
            time.insert("busy".to_owned(), json!(busy));
        }
        if let Some(idle) = self.idle {
            time.insert("idle".to_owned(), json!(idle));
        }
        let mut obj = Map::new();
        obj.insert("id".to_owned(), json!(self.id));
        if let Some(parent_id) = &self.parent_id {
            obj.insert("parentID".to_owned(), json!(parent_id));
        }
        obj.insert("projectID".to_owned(), json!("fixture"));
        obj.insert("cost".to_owned(), json!(0));
        obj.insert("tokens".to_owned(), self.tokens.clone());
        if let Some(rules) = &self.rules {
            obj.insert("permissions".to_owned(), rules.clone());
        }
        if let Some(model) = &self.model {
            obj.insert("model".to_owned(), model.clone());
        }
        if let Some(outcome) = &self.outcome {
            obj.insert("outcome".to_owned(), json!(outcome));
        }
        obj.insert("time".to_owned(), Value::Object(time));
        if let Some(title) = &self.title {
            obj.insert("title".to_owned(), json!(title));
        }
        obj.insert("location".to_owned(), json!({"directory": self.directory}));
        Value::Object(obj)
    }
}

pub(super) struct V2ServerState {
    pub(super) requests: Vec<(String, String)>,
    pub(super) sessions: BTreeMap<String, SessionRecord>,
    pub(super) active: BTreeSet<String>,
    pub(super) inbox: BTreeMap<String, Vec<Value>>,
    pub(super) messages: BTreeMap<String, Vec<Value>>,
    pub(super) permissions: BTreeMap<String, Vec<Value>>,
    pub(super) forms: BTreeMap<String, Vec<Value>>,
    pub(super) prompt_events: VecDeque<Vec<Value>>,
    pub(super) reply_events: VecDeque<Vec<Value>>,
    pub(super) live_events: VecDeque<Value>,
    pub(super) sse_connected: bool,
    pub(super) sse_generation: u64,
    pub(super) close_sse_after_queue: bool,
    pub(super) override_create_id: Option<String>,
    pub(super) override_create_directory: Option<String>,
    pub(super) malformed_create_body: bool,
    pub(super) interrupt_returns_false: bool,
    pub(super) emit_interrupted_on_interrupt: bool,
    pub(super) delete_status_override: Option<u16>,
    pub(super) callback_gate: Option<Gate>,
    pub(super) delete_gate: Option<Gate>,
    /// Holds the interrupt response after the interrupt has applied.
    pub(super) interrupt_gate: Option<Gate>,
    pub(super) server_version: &'static str,
    pub(super) mutate_session_after_messages: Option<String>,
    pub(super) messages_fetched: BTreeSet<String>,
}

impl Default for V2ServerState {
    fn default() -> Self {
        Self {
            requests: Vec::new(),
            sessions: BTreeMap::new(),
            active: BTreeSet::new(),
            inbox: BTreeMap::new(),
            messages: BTreeMap::new(),
            permissions: BTreeMap::new(),
            forms: BTreeMap::new(),
            prompt_events: VecDeque::new(),
            reply_events: VecDeque::new(),
            live_events: VecDeque::new(),
            sse_connected: false,
            sse_generation: 0,
            close_sse_after_queue: false,
            override_create_id: None,
            override_create_directory: None,
            malformed_create_body: false,
            interrupt_returns_false: false,
            emit_interrupted_on_interrupt: true,
            delete_status_override: None,
            callback_gate: None,
            delete_gate: None,
            interrupt_gate: None,
            server_version: "2.4.5",
            mutate_session_after_messages: None,
            messages_fetched: BTreeSet::new(),
        }
    }
}

pub(super) struct V2TestServer {
    endpoint: String,
    state: Arc<(Mutex<V2ServerState>, Condvar)>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl V2TestServer {
    pub(super) fn start(initial: V2ServerState) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("v2 test listener binds");
        listener
            .set_nonblocking(true)
            .expect("v2 test listener nonblocking");
        let address = listener.local_addr().expect("v2 test local addr");
        let endpoint = format!("http://{address}");
        let state = Arc::new((Mutex::new(initial), Condvar::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let server_state = Arc::clone(&state);
        let server_stop = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let mut handlers = Vec::new();
            while !server_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let conn_state = Arc::clone(&server_state);
                        let conn_stop = Arc::clone(&server_stop);
                        handlers.push(thread::spawn(move || {
                            handle_connection(stream, conn_state, conn_stop);
                        }));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
            for handle in handlers {
                let _ = handle.join();
            }
        });
        Self {
            endpoint,
            state,
            stop,
            thread: Some(thread),
        }
    }

    pub(super) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub(super) fn with_state<R>(&self, f: impl FnOnce(&mut V2ServerState) -> R) -> R {
        let (lock, condvar) = &*self.state;
        let mut guard = lock.lock_unpoisoned();
        let result = f(&mut guard);
        condvar.notify_all();
        result
    }

    pub(super) fn push_event(&self, event: Value) {
        self.with_state(|state| state.live_events.push_back(event));
    }

    pub(super) fn requests(&self) -> Vec<(String, String)> {
        self.with_state(|state| state.requests.clone())
    }

    pub(super) fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let (lock, condvar) = &*self.state;
        if let Ok(state) = lock.lock() {
            if let Some(gate) = &state.callback_gate {
                gate.release();
            }
            if let Some(gate) = &state.delete_gate {
                gate.release();
            }
            condvar.notify_all();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for V2TestServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn handle_connection(
    mut stream: TcpStream,
    state: Arc<(Mutex<V2ServerState>, Condvar)>,
    stop: Arc<AtomicBool>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let Some((target, body)) = read_request(&mut stream) else {
        return;
    };
    let (route, _) = target
        .rsplit_once(' ')
        .expect("request line has HTTP version");
    let (method, raw_path) = route
        .split_once(' ')
        .expect("request line has method and path");
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    {
        let (lock, _) = &*state;
        let mut guard = lock.lock_unpoisoned();
        guard.requests.push((route.to_owned(), body.clone()));
    }

    if method == "GET" && path == "/api/event" {
        handle_sse(&mut stream, state, stop);
        return;
    }

    let (status, response_body) = match (method, path) {
        ("GET", "/api/plugin") => (200, Some(json!({"data":[{"id":"fixture"}]}))),
        ("GET", "/api/config") => (
            200,
            Some(json!([
                {"type":"document","info":{"agents":{"title":{"disabled":true}}}},
                {"type":"runtime"}
            ])),
        ),
        ("GET", "/api/agent") => (200, Some(json!({"data":[{"id":"build"}]}))),
        ("GET", "/api/session") => {
            let sessions = state.0.lock_unpoisoned();
            let data: Vec<_> = sessions
                .sessions
                .values()
                .map(SessionRecord::to_json)
                .collect();
            (200, Some(json!({"data":data,"cursor":{}})))
        }
        ("POST", "/v1/chat/completions") => (200, Some(json!({"fixture": "forwarded"}))),
        ("GET", "/api/info") => {
            let data = json!({
                "version": state.0.lock_unpoisoned().server_version,
                "pid": 42,
                "urls": ["http://127.0.0.1:0"],
                "paths": { "tmp": "/fixture/tmp" },
                "capabilities": { "persistentPty": true }
            });
            assert_response_schema(selected_schema(), "/api/info", "get", "200", &data);
            (200, Some(data))
        }
        ("POST", "/api/session") => {
            let req: Value = serde_json::from_str(&body).expect("create body is JSON");
            assert_request_schema(selected_schema(), "/api/session", "post", &req);
            let (lock, _) = &*state;
            let mut guard = lock.lock_unpoisoned();
            let id = guard
                .override_create_id
                .clone()
                .or_else(|| req.get("id").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "ses_created".to_owned());
            let requested_dir = req["location"]["directory"]
                .as_str()
                .unwrap_or("/fixture/workspace");
            let dir = guard
                .override_create_directory
                .as_deref()
                .unwrap_or(requested_dir);
            let mut record = SessionRecord::new(&id, dir);
            record.rules = req.get("permissions").cloned();
            record.model = req.get("model").cloned();
            // A malformed body still creates the session under its ID; the body
            // carries only the ID, so it cannot parse as a session.
            let malformed = guard.malformed_create_body;
            let data = if malformed {
                json!({ "data": { "id": id } })
            } else {
                json!({ "data": record.to_json() })
            };
            guard.sessions.insert(id, record);
            if !malformed {
                assert_response_schema(selected_schema(), "/api/session", "post", "200", &data);
            }
            (200, Some(data))
        }
        ("GET", "/api/session/active") => {
            let (lock, _) = &*state;
            let guard = lock.lock_unpoisoned();
            let mut map = Map::new();
            for id in &guard.active {
                map.insert(id.clone(), json!({"type": "running"}));
            }
            let data = json!({ "data": Value::Object(map) });
            assert_response_schema(read_schema(), "/api/session/active", "get", "200", &data);
            (200, Some(data))
        }
        _ => handle_session_route(method, path, &body, &state, &stop),
    };

    match response_body {
        Some(value) => respond_json(&mut stream, status, &value.to_string()),
        None => respond_empty(&mut stream, status),
    }
}

fn handle_session_route(
    method: &str,
    path: &str,
    body: &str,
    state: &(Mutex<V2ServerState>, Condvar),
    stop: &AtomicBool,
) -> (u16, Option<Value>) {
    let rest = path
        .strip_prefix("/api/session/")
        .unwrap_or_else(|| panic!("unexpected v2 path: {method} {path}"));
    let segments: Vec<&str> = rest.split('/').collect();
    match (method, segments.as_slice()) {
        ("GET", [session_id]) => {
            let (lock, _) = state;
            let mut guard = lock.lock_unpoisoned();
            if guard.mutate_session_after_messages.as_deref() == Some(*session_id)
                && guard.messages_fetched.contains(*session_id)
                && let Some(session) = guard.sessions.get_mut(*session_id)
            {
                session.updated += 1;
            }
            match guard.sessions.get(*session_id) {
                Some(session) => {
                    let data = json!({ "data": session.to_json() });
                    assert_response_schema(
                        read_schema(),
                        "/api/session/{sessionID}",
                        "get",
                        "200",
                        &data,
                    );
                    (200, Some(data))
                }
                None => (
                    404,
                    Some(json!({"_tag":"SessionNotFoundError","sessionID":session_id})),
                ),
            }
        }
        ("DELETE", [session_id]) => {
            let gate = {
                let (lock, _) = state;
                lock.lock_unpoisoned().delete_gate.clone()
            };
            if let Some(gate) = gate {
                gate.enter_and_wait(stop);
            }
            let (lock, _) = state;
            let mut guard = lock.lock_unpoisoned();
            if let Some(override_status) = guard.delete_status_override {
                return match override_status {
                    204 => (204, None),
                    404 => (
                        404,
                        Some(json!({"_tag":"SessionNotFoundError","sessionID":session_id})),
                    ),
                    code => (
                        code,
                        Some(json!({"_tag":"UnknownError","message":"injected delete error"})),
                    ),
                };
            }
            if !guard.sessions.contains_key(*session_id) {
                return (
                    404,
                    Some(json!({"_tag":"SessionNotFoundError","sessionID":session_id})),
                );
            }
            // Delete the session and all provider-defined descendants.
            let mut to_remove = BTreeSet::new();
            to_remove.insert((*session_id).to_owned());
            loop {
                let before = to_remove.len();
                let children: Vec<String> = guard
                    .sessions
                    .values()
                    .filter(|s| {
                        s.parent_id
                            .as_ref()
                            .is_some_and(|parent| to_remove.contains(parent))
                    })
                    .map(|s| s.id.clone())
                    .collect();
                for child in children {
                    to_remove.insert(child);
                }
                if to_remove.len() == before {
                    break;
                }
            }
            for id in &to_remove {
                guard.sessions.remove(id);
                guard.active.remove(id);
            }
            (204, None)
        }
        ("POST", [session_id, "model"]) => {
            let req: Value = serde_json::from_str(body).expect("switchModel body is JSON");
            assert_request_schema(
                interactive_schema(),
                "/api/session/{sessionID}/model",
                "post",
                &req,
            );
            let _ = session_id;
            (204, None)
        }
        ("POST", [session_id, "prompt"]) => {
            let req: Value = serde_json::from_str(body).expect("prompt body is JSON");
            assert_request_schema(
                selected_schema(),
                "/api/session/{sessionID}/prompt",
                "post",
                &req,
            );
            let inbox_id = req
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("msg_prompt")
                .to_owned();
            let text = req["text"].as_str().unwrap_or("").to_owned();
            let (lock, condvar) = state;
            let mut guard = lock.lock_unpoisoned();
            guard.active.insert((*session_id).to_owned());
            if let Some(events) = guard.prompt_events.pop_front() {
                for event in events {
                    if matches!(
                        event["type"].as_str(),
                        Some(
                            "session.execution.succeeded"
                                | "session.execution.failed"
                                | "session.execution.interrupted"
                        )
                    ) {
                        guard.active.remove(*session_id);
                    }
                    guard.live_events.push_back(event);
                }
                condvar.notify_all();
            }
            let data = json!({
                "data": {
                    "id": inbox_id,
                    "sessionID": session_id,
                    "time": { "created": 10 },
                    "type": "user",
                    "payload": { "text": text },
                    "delivery": "steer"
                }
            });
            assert_response_schema(
                selected_schema(),
                "/api/session/{sessionID}/prompt",
                "post",
                "200",
                &data,
            );
            (200, Some(data))
        }
        ("POST", [session_id, "interrupt"]) => {
            let (lock, condvar) = state;
            let mut guard = lock.lock_unpoisoned();
            let interrupted = !guard.interrupt_returns_false;
            if interrupted {
                guard.active.remove(*session_id);
                if guard.emit_interrupted_on_interrupt {
                    guard.live_events.push_back(v2_event(
                        "session.execution.interrupted",
                        json!({"sessionID": session_id, "reason": "user"}),
                    ));
                    condvar.notify_all();
                }
            }
            let gate = guard.interrupt_gate.clone();
            drop(guard);
            if let Some(gate) = gate {
                gate.enter_and_wait(stop);
            }
            let data = json!({ "interrupted": interrupted });
            assert_response_schema(
                interactive_schema(),
                "/api/session/{sessionID}/interrupt",
                "post",
                "200",
                &data,
            );
            (200, Some(data))
        }
        ("GET", [session_id, "inbox"]) => {
            let (lock, _) = state;
            let guard = lock.lock_unpoisoned();
            let items = guard.inbox.get(*session_id).cloned().unwrap_or_default();
            let data = json!({ "data": items });
            assert_response_schema(
                interactive_schema(),
                "/api/session/{sessionID}/inbox",
                "get",
                "200",
                &data,
            );
            (200, Some(data))
        }
        ("GET", [session_id, "message"]) => {
            let (lock, _) = state;
            let mut guard = lock.lock_unpoisoned();
            guard.messages_fetched.insert((*session_id).to_owned());
            let messages = guard.messages.get(*session_id).cloned().unwrap_or_default();
            let data = json!({ "data": messages, "cursor": {} });
            assert_response_schema(
                read_schema(),
                "/api/session/{sessionID}/message",
                "get",
                "200",
                &data,
            );
            (200, Some(data))
        }
        ("GET", [session_id, "permission"]) => {
            let (lock, _) = state;
            let guard = lock.lock_unpoisoned();
            let items = guard
                .permissions
                .get(*session_id)
                .cloned()
                .unwrap_or_default();
            let data = json!({ "data": items });
            assert_response_schema(
                interactive_schema(),
                "/api/session/{sessionID}/permission",
                "get",
                "200",
                &data,
            );
            (200, Some(data))
        }
        ("POST", [session_id, "permission", request_id, "reply"]) => {
            let req: Value = serde_json::from_str(body).expect("permission reply body is JSON");
            assert_request_schema(
                interactive_schema(),
                "/api/session/{sessionID}/permission/{requestID}/reply",
                "post",
                &req,
            );
            let gate = {
                let (lock, _) = state;
                lock.lock_unpoisoned().callback_gate.clone()
            };
            if let Some(gate) = gate {
                gate.enter_and_wait(stop);
            }
            let (lock, condvar) = state;
            let mut guard = lock.lock_unpoisoned();
            if let Some(items) = guard.permissions.get_mut(*session_id) {
                items.retain(|item| item["id"].as_str() != Some(*request_id));
            }
            if let Some(events) = guard.reply_events.pop_front() {
                for event in events {
                    guard.live_events.push_back(event);
                }
                condvar.notify_all();
            }
            (204, None)
        }
        ("GET", [session_id, "form"]) => {
            let (lock, _) = state;
            let guard = lock.lock_unpoisoned();
            let items = guard.forms.get(*session_id).cloned().unwrap_or_default();
            let data = json!({ "data": items });
            assert_response_schema(
                interactive_schema(),
                "/api/session/{sessionID}/form",
                "get",
                "200",
                &data,
            );
            (200, Some(data))
        }
        ("POST", [session_id, "form", form_id, "reply"]) => {
            let req: Value = serde_json::from_str(body).expect("form reply body is JSON");
            assert_request_schema(
                interactive_schema(),
                "/api/session/{sessionID}/form/{formID}/reply",
                "post",
                &req,
            );
            let gate = {
                let (lock, _) = state;
                lock.lock_unpoisoned().callback_gate.clone()
            };
            if let Some(gate) = gate {
                gate.enter_and_wait(stop);
            }
            let (lock, condvar) = state;
            let mut guard = lock.lock_unpoisoned();
            if let Some(items) = guard.forms.get_mut(*session_id) {
                items.retain(|item| item["id"].as_str() != Some(*form_id));
            }
            if let Some(events) = guard.reply_events.pop_front() {
                for event in events {
                    guard.live_events.push_back(event);
                }
                condvar.notify_all();
            }
            (204, None)
        }
        ("DELETE", [session_id, "form", form_id]) => {
            let (lock, condvar) = state;
            let mut guard = lock.lock_unpoisoned();
            if let Some(items) = guard.forms.get_mut(*session_id) {
                items.retain(|item| item["id"].as_str() != Some(*form_id));
            }
            if let Some(events) = guard.reply_events.pop_front() {
                for event in events {
                    guard.live_events.push_back(event);
                }
                condvar.notify_all();
            }
            (204, None)
        }
        _ => panic!("unexpected v2 session route: {method} {path}"),
    }
}

fn handle_sse(
    stream: &mut TcpStream,
    state: Arc<(Mutex<V2ServerState>, Condvar)>,
    stop: Arc<AtomicBool>,
) {
    let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
    if stream.write_all(header.as_bytes()).is_err() {
        return;
    }
    let connected = json!({
        "id": "evt_connected",
        "metadata": {},
        "location": null,
        "type": "server.connected",
        "data": { "stream": "stream-fixture" }
    });
    assert_v2_event_schema(&connected);
    if write_sse(stream, &connected).is_err() {
        return;
    }
    let (lock, condvar) = &*state;
    let my_gen = {
        let mut guard = lock.lock_unpoisoned();
        guard.sse_generation += 1;
        guard.sse_connected = true;
        condvar.notify_all();
        guard.sse_generation
    };
    while !stop.load(Ordering::SeqCst) {
        let next = {
            let guard = lock.lock_unpoisoned();
            if guard.sse_generation != my_gen {
                return;
            }
            if guard.live_events.is_empty() && guard.close_sse_after_queue {
                return;
            }
            let mut guard = if guard.live_events.is_empty() {
                let (next_guard, _) = condvar
                    .wait_timeout(guard, Duration::from_millis(10))
                    .expect("v2 state poisoned");
                next_guard
            } else {
                guard
            };
            if guard.sse_generation != my_gen {
                return;
            }
            guard.live_events.pop_front()
        };
        if let Some(event) = next {
            assert_v2_event_schema(&event);
            if write_sse(stream, &event).is_err() {
                let mut guard = lock.lock_unpoisoned();
                guard.live_events.push_front(event);
                condvar.notify_all();
                return;
            }
        }
    }
}

fn write_sse(stream: &mut TcpStream, event: &Value) -> std::io::Result<()> {
    let payload = format!("event: message\ndata: {event}\n\n");
    stream.write_all(payload.as_bytes())?;
    stream.flush()
}

pub(super) fn v2_event(kind: &str, data: Value) -> Value {
    let durable = kind.starts_with("session.")
        && !kind.ends_with(".delta")
        && !matches!(
            kind,
            "session.usage.updated" | "session.tool.progress" | "session.status" | "session.idle"
        );
    let mut obj = Map::new();
    obj.insert("id".to_owned(), json!("evt_1"));
    obj.insert("created".to_owned(), json!(1));
    obj.insert("metadata".to_owned(), json!({}));
    obj.insert("type".to_owned(), json!(kind));
    if durable {
        let doc = interactive_schema();
        let version = doc["components"]["schemas"]
            .get(kind)
            .and_then(|ev| ev["properties"]["durable"]["properties"]["version"]["$ref"].as_str())
            .and_then(|reference| doc.pointer(&reference[1..]))
            .and_then(|schema| schema["enum"][0].as_u64())
            .unwrap_or(1);
        let aggregate_id = data
            .get("sessionID")
            .and_then(Value::as_str)
            .unwrap_or("ses_created");
        obj.insert(
            "durable".to_owned(),
            json!({
                "aggregateID": aggregate_id,
                "seq": 1,
                "version": version
            }),
        );
    }
    if kind.starts_with("rpc.") {
        obj.insert(
            "location".to_owned(),
            json!({"directory": "/fixture/workspace"}),
        );
    }
    obj.insert("data".to_owned(), data);
    Value::Object(obj)
}

fn assert_v2_event_schema(event: &Value) {
    let doc = interactive_schema();
    let schema = &doc["components"]["schemas"]["V2Event"];
    assert!(
        matches_schema(doc, schema, event),
        "emitted SSE event failed 2.4.5 V2Event schema: {event}"
    );
}

fn assert_request_schema(doc: &Value, path: &str, method: &str, body: &Value) {
    let schema =
        &doc["paths"][path][method]["requestBody"]["content"]["application/json"]["schema"];
    assert!(
        matches_schema(doc, schema, body),
        "request body for {method} {path} failed 2.4.5 schema: {body}"
    );
}

fn assert_response_schema(doc: &Value, path: &str, method: &str, status: &str, body: &Value) {
    let schema =
        &doc["paths"][path][method]["responses"][status]["content"]["application/json"]["schema"];
    assert!(
        matches_schema(doc, schema, body),
        "response body for {method} {path} ({status}) failed 2.4.5 schema: {body}"
    );
}

fn matches_schema(document: &Value, schema: &Value, data: &Value) -> bool {
    if let Some(reference) = schema["$ref"].as_str() {
        return matches_schema(
            document,
            document
                .pointer(&reference[1..])
                .expect("local reference resolves"),
            data,
        );
    }
    if let Some(alternatives) = schema["anyOf"].as_array() {
        return alternatives
            .iter()
            .any(|alternative| matches_schema(document, alternative, data));
    }
    if let Some(requirements) = schema["allOf"].as_array()
        && !requirements
            .iter()
            .all(|requirement| matches_schema(document, requirement, data))
    {
        return false;
    }
    if let Some(forbidden) = schema.get("not")
        && matches_schema(document, forbidden, data)
    {
        return false;
    }
    if let Some(variants) = schema["enum"].as_array()
        && !variants.contains(data)
    {
        return false;
    }
    match schema["type"].as_str() {
        Some("object") => data.as_object().is_some_and(|object| {
            if let Some(required) = schema["required"].as_array()
                && required
                    .iter()
                    .any(|key| !object.contains_key(key.as_str().unwrap()))
            {
                return false;
            }
            object.iter().all(|(key, value)| {
                if let Some(field) = schema["properties"].get(key) {
                    matches_schema(document, field, value)
                } else if let Some(patterns) = schema["patternProperties"].as_object()
                    && patterns.iter().any(|(pattern, sub)| {
                        let prefix = pattern.trim_start_matches('^');
                        key.starts_with(prefix) && matches_schema(document, sub, value)
                    })
                {
                    true
                } else if let Some(extra) = schema["additionalProperties"].as_object() {
                    matches_schema(document, &Value::Object(extra.clone()), value)
                } else {
                    schema["additionalProperties"] != false
                }
            })
        }),
        Some("array") => data.as_array().is_some_and(|items| {
            if let Some(min) = schema["minItems"].as_u64()
                && (items.len() as u64) < min
            {
                return false;
            }
            let item_schema = &schema["items"];
            items
                .iter()
                .all(|item| matches_schema(document, item_schema, item))
        }),
        Some("string") => data.is_string(),
        Some("number" | "integer") => data.is_number(),
        Some("boolean") => data.is_boolean(),
        Some("null") => data.is_null(),
        None => true,
        Some(_) => false,
    }
}

fn read_request(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(count) => {
                buffer.extend_from_slice(&chunk[..count]);
                if let Some(pos) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
                    break pos + 4;
                }
            }
        }
    };
    let header_text = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    let target = header_text.lines().next()?.to_owned();
    let content_length = header_text
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while buffer.len() < header_end + content_length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => buffer.extend_from_slice(&chunk[..count]),
        }
    }
    let body =
        String::from_utf8_lossy(&buffer[header_end..buffer.len().min(header_end + content_length)])
            .into_owned();
    Some((target, body))
}

fn respond_json(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn respond_empty(stream: &mut TcpStream, status: u16) {
    let response =
        format!("HTTP/1.1 {status} No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}
