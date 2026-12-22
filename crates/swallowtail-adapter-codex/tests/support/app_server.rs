use super::ObservedProcessRequest;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use swallowtail_runtime::{
    BoxFuture, ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk,
    ProcessOutputStream, ProcessRequest, ProcessService, RuntimeFailure, ScopeId,
};

mod approval;
pub(crate) use approval::{ApprovalKind, ApprovalScenario, ApprovalTiming};

#[derive(Clone, Copy)]
pub(crate) enum AppServerMode {
    CompleteTurn,
    FailedTurn,
    RejectModelList,
    RejectTurnStart,
    HoldCatalog,
    HoldTurn,
    RequestCallback,
    ObserveApproval,
    ObserveUserInput,
    ExchangeUserInput,
    ExchangeUserInputNumericRequestId,
    DynamicToolCall,
    HoldDynamicToolCall,
    RegisteredToolCall,
    MalformedNotification,
    SemanticOverflow,
    DisconnectTurn,
    MismatchedTurnSession,
    SubstituteResume,
    LoadWithoutTurns,
    LifecycleSuccess,
    LifecycleReject,
    LifecycleDisconnect,
    LifecycleHold,
    LifecycleMalformed,
    LifecycleCleanupFailure,
    LifecycleWrongNotification,
    AttachedChildDeleteRefusal,
    ThreadCatalogue(ThreadCatalogueMode),
}

#[derive(Clone, Copy)]
pub(crate) enum ThreadCatalogueMode {
    Available,
    IgnoreEof,
    AttachedChildHidden,
    EmptyHistory,
    WrongResource,
    Missing,
    Active,
    Changed,
    Mismatched,
    Hold,
    Disconnect,
    CleanupFailure,
}

#[derive(Default)]
pub(crate) struct AppServerState {
    approval_fixture: Option<approval::ApprovalFixture>,
    request: Mutex<Option<ObservedProcessRequest>>,
    messages: Mutex<Vec<serde_json::Value>>,
    messages_changed: Condvar,
    output: Mutex<VecDeque<ProcessOutputChunk>>,
    input: Mutex<Vec<u8>>,
    active_thread: Mutex<Option<String>>,
    experimental_api: AtomicBool,
    closed: AtomicBool,
    stop_requested: AtomicBool,
    forced: AtomicBool,
    waited: AtomicBool,
}

impl AppServerState {
    pub(crate) fn started(&self) -> bool {
        self.request
            .lock()
            .expect("request lock is available")
            .is_some()
    }

    pub(crate) fn request(&self) -> ObservedProcessRequest {
        self.request
            .lock()
            .expect("request lock is available")
            .clone()
            .expect("process request was captured")
    }

    pub(crate) fn methods(&self) -> Vec<String> {
        self.messages
            .lock()
            .expect("messages lock is available")
            .iter()
            .filter_map(|message| message.get("method")?.as_str().map(str::to_owned))
            .collect()
    }

    pub(crate) fn messages(&self) -> Vec<serde_json::Value> {
        self.messages
            .lock()
            .expect("messages lock is available")
            .clone()
    }

    pub(crate) fn wait_for_message(
        &self,
        predicate: impl Fn(&serde_json::Value) -> bool,
    ) -> serde_json::Value {
        let messages = self.messages.lock().expect("messages lock is available");
        let (messages, timeout) = self
            .messages_changed
            .wait_timeout_while(messages, std::time::Duration::from_secs(2), |messages| {
                !messages.iter().any(&predicate)
            })
            .expect("messages wait lock is available");
        assert!(
            !timeout.timed_out(),
            "expected fixture message did not arrive"
        );
        messages
            .iter()
            .find(|message| predicate(message))
            .cloned()
            .expect("waited fixture message exists")
    }

    pub(crate) fn stop_requested(&self) -> bool {
        self.stop_requested.load(Ordering::SeqCst)
    }

    pub(crate) fn forced(&self) -> bool {
        self.forced.load(Ordering::SeqCst)
    }

    pub(crate) fn waited(&self) -> bool {
        self.waited.load(Ordering::SeqCst)
    }

    fn push(&self, message: serde_json::Value) {
        let mut bytes = serde_json::to_vec(&message).expect("fixture JSON is valid");
        bytes.push(b'\n');
        self.output
            .lock()
            .expect("output lock is available")
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
    }

    fn push_stderr(&self, bytes: Vec<u8>) {
        self.output
            .lock()
            .expect("output lock is available")
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stderr, bytes));
    }
}

pub(crate) struct ScriptedAppServer {
    state: Arc<AppServerState>,
    mode: AppServerMode,
    enforce_experimental_gate: bool,
    started: AtomicBool,
}

impl ScriptedAppServer {
    pub(crate) fn new(mode: AppServerMode) -> (Arc<Self>, Arc<AppServerState>) {
        Self::with_state(mode, false, AppServerState::default())
    }

    pub(crate) fn gate_enforcing(mode: AppServerMode) -> (Arc<Self>, Arc<AppServerState>) {
        Self::with_state(mode, true, AppServerState::default())
    }

    fn with_state(
        mode: AppServerMode,
        enforce_experimental_gate: bool,
        state: AppServerState,
    ) -> (Arc<Self>, Arc<AppServerState>) {
        let state = Arc::new(state);
        (
            Arc::new(Self {
                state: Arc::clone(&state),
                mode,
                enforce_experimental_gate,
                started: AtomicBool::new(false),
            }),
            state,
        )
    }
}

impl ProcessService for ScriptedAppServer {
    fn start(
        &self,
        _scope: ScopeId,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        assert!(!self.started.swap(true, Ordering::SeqCst));
        *self
            .state
            .request
            .lock()
            .expect("request lock is available") = Some(ObservedProcessRequest {
            executable: request.executable().as_host_value().to_owned(),
            arguments: request.arguments().map(str::to_owned).collect(),
            environments: request
                .environment()
                .map(|value| value.as_host_value().to_owned())
                .collect(),
            working_resource: request
                .working_resource()
                .map(|value| value.as_host_value().to_owned()),
        });
        let handle = ScriptedAppServerHandle {
            state: Arc::clone(&self.state),
            mode: self.mode,
            enforce_experimental_gate: self.enforce_experimental_gate,
        };
        Box::pin(async move { Ok(Box::new(handle) as Box<dyn ProcessHandle>) })
    }
}

struct ScriptedAppServerHandle {
    state: Arc<AppServerState>,
    mode: AppServerMode,
    enforce_experimental_gate: bool,
}

include!("app_server/handle.rs");
include!("app_server/respond.rs");
include!("app_server/turn_complete.rs");
include!("app_server/process_handle.rs");
include!("app_server/thread_catalogue.rs");
