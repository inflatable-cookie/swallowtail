use crate::limits::MAX_STDOUT_LINE_BYTES;
use crate::safe_excerpt::{normalized_ascii, sanitize_stderr};
use crate::turn_state::ActiveTurn;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::{
    BoxFuture, CallbackId, CleanupOutcome, DebugObservation, DebugObservationKind, HostServices,
    ProcessHandle, ProcessInputChunk, RuntimeFailure, RuntimeTurnId, StderrTail, TerminalStatus,
};

/// Lifecycle notifications retained for the confirmation that reads them.
const MAX_RETAINED_LIFECYCLE_NOTIFICATIONS: usize = 256;
/// Maximum number of fire-and-forget request ids retained to ignore late replies.
const MAX_IGNORED_RESPONSES: usize = 256;

struct BoundedIgnoredResponses {
    ids: BTreeSet<u64>,
    order: VecDeque<u64>,
    capacity: usize,
}

impl BoundedIgnoredResponses {
    fn new(capacity: usize) -> Self {
        Self {
            ids: BTreeSet::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    fn insert(&mut self, id: u64) {
        if self.ids.contains(&id) {
            return;
        }
        while self.ids.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.ids.remove(&oldest);
            } else {
                break;
            }
        }
        self.ids.insert(id);
        self.order.push_back(id);
    }

    fn remove(&mut self, id: &u64) -> bool {
        if self.ids.remove(id) {
            self.order.retain(|existing| existing != id);
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.ids.len()
    }
}

#[derive(Default)]
struct PumpStop {
    stopped: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl PumpStop {
    fn signal(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(waker) = self.waker.lock().expect("pump-stop lock poisoned").take() {
            waker.wake();
        }
    }

    fn poll_stopped(&self, context: &mut Context<'_>) -> Poll<()> {
        if self.stopped.load(Ordering::SeqCst) {
            return Poll::Ready(());
        }
        *self.waker.lock().expect("pump-stop lock poisoned") = Some(context.waker().clone());
        if self.stopped.load(Ordering::SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

pub(crate) struct RpcConnection {
    process: Arc<dyn ProcessHandle>,
    services: HostServices,
    next_id: AtomicU64,
    next_callback_id: AtomicU64,
    pending: Mutex<BTreeMap<u64, ResponseSender>>,
    ignored_responses: Mutex<BoundedIgnoredResponses>,
    active_turn: Mutex<Option<Arc<ActiveTurn>>>,
    lifecycle_notifications: Mutex<VecDeque<LifecycleNotification>>,
    closing: AtomicBool,
    session_cancelled: AtomicBool,
    closed: AtomicBool,
    pump_stop: PumpStop,
    cleanup: Mutex<Option<CleanupOutcome>>,
    stderr_tail: Mutex<StderrTail>,
}

impl RpcConnection {
    pub(crate) fn new(process: Arc<dyn ProcessHandle>, services: HostServices) -> Arc<Self> {
        Arc::new(Self {
            process,
            services,
            next_id: AtomicU64::new(1),
            next_callback_id: AtomicU64::new(1),
            pending: Mutex::new(BTreeMap::new()),
            ignored_responses: Mutex::new(BoundedIgnoredResponses::new(MAX_IGNORED_RESPONSES)),
            active_turn: Mutex::new(None),
            lifecycle_notifications: Mutex::new(VecDeque::new()),
            closing: AtomicBool::new(false),
            session_cancelled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            pump_stop: PumpStop::default(),
            cleanup: Mutex::new(None),
            stderr_tail: Mutex::new(StderrTail::default()),
        })
    }

    pub(crate) async fn initialize(&self, experimental_api: bool) -> Result<(), RuntimeFailure> {
        let mut params = serde_json::json!({
            "clientInfo": {
                "name": "swallowtail",
                "title": "Swallowtail",
                "version": env!("CARGO_PKG_VERSION")
            }
        });
        if experimental_api {
            params
                .as_object_mut()
                .expect("static initialize parameters are an object")
                .insert(
                    "capabilities".to_owned(),
                    serde_json::json!({ "experimentalApi": true }),
                );
        }
        self.request_with_id(0, "initialize", params).await?;
        self.notify("initialized", serde_json::json!({})).await
    }

    pub(crate) async fn request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Value, RuntimeFailure> {
        self.dispatch_request(method, params).await?.await
    }

    pub(crate) async fn dispatch_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<ResponseFuture, RuntimeFailure> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.dispatch_request_with_id(id, method, params).await
    }

    async fn request_with_id(
        &self,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Value, RuntimeFailure> {
        self.dispatch_request_with_id(id, method, params)
            .await?
            .await
    }

    async fn dispatch_request_with_id(
        &self,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<ResponseFuture, RuntimeFailure> {
        let (sender, response) = response_channel();
        {
            let mut pending = self
                .pending
                .lock()
                .expect("RPC pending-response lock poisoned");
            if self.closed.load(Ordering::SeqCst) {
                return Err(failure(
                    "swallowtail.codex.app_server.connection_closed",
                    "Codex app-server connection is closed",
                ));
            }
            pending.insert(id, sender);
        }
        let message = serde_json::json!({"id": id, "method": method, "params": params});
        if let Err(write_failure) = self.write_message(&message).await {
            self.pending
                .lock()
                .expect("RPC pending-response lock poisoned")
                .remove(&id);
            return Err(write_failure);
        }
        Ok(response)
    }

    pub(crate) async fn notify(&self, method: &str, params: Value) -> Result<(), RuntimeFailure> {
        self.write_message(&serde_json::json!({"method": method, "params": params}))
            .await
    }

    pub(crate) async fn request_without_waiting(
        &self,
        method: &str,
        params: Value,
    ) -> Result<(), RuntimeFailure> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.ignored_responses
            .lock()
            .expect("ignored-response lock poisoned")
            .insert(id);
        let message = serde_json::json!({"id": id, "method": method, "params": params});
        if let Err(error) = self.write_message(&message).await {
            self.ignored_responses
                .lock()
                .expect("ignored-response lock poisoned")
                .remove(&id);
            return Err(error);
        }
        Ok(())
    }

    pub(crate) async fn respond_server_request(
        &self,
        id: Value,
        result: Value,
    ) -> Result<(), RuntimeFailure> {
        self.write_message(&serde_json::json!({"id": id, "result": result}))
            .await
    }

    pub(crate) async fn reject_abandoned_callbacks(
        &self,
        requests: Vec<Value>,
    ) -> Result<(), RuntimeFailure> {
        for id in requests {
            self.reject_server_request(&id, -32000, "Dynamic tool callback abandoned")
                .await?;
        }
        Ok(())
    }

    pub(crate) fn allocate_callback_id(&self, turn_id: &RuntimeTurnId) -> CallbackId {
        let sequence = self.next_callback_id.fetch_add(1, Ordering::SeqCst);
        CallbackId::new(format!("{}:callback:{sequence}", turn_id.as_str()))
            .expect("runtime turn id produces a valid callback id")
    }

    async fn write_message(&self, value: &Value) -> Result<(), RuntimeFailure> {
        let mut bytes = serde_json::to_vec(value).map_err(|_| malformed_outbound())?;
        bytes.push(b'\n');
        self.process
            .write_stdin(ProcessInputChunk::new(bytes))
            .await
    }

    pub(crate) fn set_active_turn(&self, turn: Arc<ActiveTurn>) -> Result<(), RuntimeFailure> {
        let mut active = self.active_turn.lock().expect("active-turn lock poisoned");
        if active.as_ref().is_some_and(|turn| !turn.is_finished()) {
            return Err(failure(
                "swallowtail.codex.app_server.turn_already_active",
                "Codex app-server session already has an active turn",
            ));
        }
        *active = Some(turn);
        Ok(())
    }

    pub(crate) fn clear_active_turn(&self, turn: &Arc<ActiveTurn>) {
        let mut active = self.active_turn.lock().expect("active-turn lock poisoned");
        if active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, turn))
        {
            *active = None;
        }
    }

    pub(crate) fn process(&self) -> &dyn ProcessHandle {
        self.process.as_ref()
    }

    pub(crate) const fn services(&self) -> &HostServices {
        &self.services
    }

    pub(crate) async fn close_input(&self) -> Result<(), RuntimeFailure> {
        self.closing.store(true, Ordering::SeqCst);
        self.process.close_stdin().await
    }

    pub(crate) async fn cancel_session(&self) -> Result<(), RuntimeFailure> {
        self.session_cancelled.store(true, Ordering::SeqCst);
        self.process.force_stop().await
    }

    /// Signals a stuck pump loop to exit cleanly after force-stop refusal so
    /// the owning task can always be joined before returning.
    pub(crate) fn abort_pump(&self) {
        self.pump_stop.signal();
    }

    pub(crate) fn cleanup_outcome(&self) -> CleanupOutcome {
        self.cleanup
            .lock()
            .expect("RPC cleanup lock poisoned")
            .clone()
            .unwrap_or_else(|| {
                CleanupOutcome::Failed(SafeDiagnostic::new(
                    "swallowtail.codex.app_server.cleanup_missing",
                    "Codex app-server cleanup did not complete",
                ))
            })
    }

    /// Returns the retained lifecycle notifications, oldest first.
    ///
    /// Only the most recent `MAX_RETAINED_LIFECYCLE_NOTIFICATIONS` are kept, so
    /// lifecycle confirmation must read them promptly after the request.
    pub(crate) fn lifecycle_notifications(&self) -> Vec<LifecycleNotification> {
        self.lifecycle_notifications
            .lock()
            .expect("lifecycle-notification lock poisoned")
            .iter()
            .cloned()
            .collect()
    }
}

include!("rpc/pump.rs");

struct ResponseState {
    result: Option<Result<Value, RuntimeFailure>>,
    waiter: Option<Waker>,
}

struct ResponseSender(Arc<Mutex<ResponseState>>);

impl ResponseSender {
    fn complete(self, result: Result<Value, RuntimeFailure>) {
        let mut state = self.0.lock().expect("RPC response lock poisoned");
        state.result = Some(result);
        if let Some(waiter) = state.waiter.take() {
            waiter.wake();
        }
    }
}

pub(crate) struct ResponseFuture(Arc<Mutex<ResponseState>>);

impl Future for ResponseFuture {
    type Output = Result<Value, RuntimeFailure>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.0.lock().expect("RPC response lock poisoned");
        if let Some(result) = state.result.take() {
            Poll::Ready(result)
        } else {
            state.waiter = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

fn response_channel() -> (ResponseSender, ResponseFuture) {
    let state = Arc::new(Mutex::new(ResponseState {
        result: None,
        waiter: None,
    }));
    (ResponseSender(Arc::clone(&state)), ResponseFuture(state))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LifecycleNotification {
    method: String,
    thread_id: String,
}

impl LifecycleNotification {
    fn from_message(method: &str, params: &Value) -> Option<Self> {
        if !matches!(
            method,
            "thread/archived" | "thread/unarchived" | "thread/deleted"
        ) {
            return None;
        }
        Some(Self {
            method: method.to_owned(),
            thread_id: params.get("threadId")?.as_str()?.to_owned(),
        })
    }

    pub(crate) fn matches(&self, method: &str, thread_id: &str) -> bool {
        self.method == method && self.thread_id == thread_id
    }
}

fn malformed_inbound() -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.malformed_message",
        "Codex app-server returned a malformed protocol message",
    )
}

fn line_too_large() -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.line_too_large",
        "Codex app-server stdout line exceeded its byte bound",
    )
}

fn malformed_outbound() -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.encode_failed",
        "Codex app-server request could not be encoded",
    )
}

pub(crate) fn failure(code: &'static str, message: impl Into<String>) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}

#[cfg(test)]
mod tests {
    use super::{BoundedIgnoredResponses, RpcConnection};
    use crate::turn_state::ActiveTurn;
    use serde_json::{Value, json};
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};
    use swallowtail_core::{ExecutionHostId, ProviderRequestPolicy};
    use swallowtail_runtime::{
        BoxFuture, HostServices, ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk,
        RuntimeFailure, RuntimeTurnId,
    };

    #[derive(Default)]
    struct RecordingProcess {
        writes: Mutex<Vec<Value>>,
    }

    impl ProcessHandle for RecordingProcess {
        fn write_stdin(
            &self,
            chunk: ProcessInputChunk,
        ) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            let parsed: Value =
                serde_json::from_slice(chunk.bytes()).expect("written RPC frame is valid JSON");
            self.writes.lock().expect("writes lock").push(parsed);
            Box::pin(async { Ok(()) })
        }

        fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
            Box::pin(async { Ok(None) })
        }

        fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
            Box::pin(async { Ok(ProcessExit::new(true, Some(0))) })
        }
    }

    #[test]
    fn ignored_responses_evicts_oldest_entries_at_capacity() {
        let mut ignored = BoundedIgnoredResponses::new(3);
        ignored.insert(1);
        ignored.insert(2);
        ignored.insert(3);
        ignored.insert(4);
        assert_eq!(ignored.len(), 3);
        assert!(!ignored.remove(&1), "oldest entry should be evicted");
        assert!(ignored.remove(&2));
        assert_eq!(ignored.len(), 2);
        assert!(ignored.remove(&4));
        assert!(ignored.remove(&3));
        assert_eq!(ignored.len(), 0);
    }

    #[test]
    fn late_non_tool_server_request_on_stopping_turn_is_rejected_without_tearing_down_session() {
        let process = Arc::new(RecordingProcess::default());
        let services = HostServices::new(
            ExecutionHostId::new("codex.app-server.late-request-test").expect("host id"),
        );
        let connection =
            RpcConnection::new(Arc::clone(&process) as Arc<dyn ProcessHandle>, services);
        let (turn, _events, _callbacks, _terminal) = ActiveTurn::new(
            RuntimeTurnId::new("turn-stopping").expect("turn id"),
            None,
            BTreeSet::new(),
            None,
            ProviderRequestPolicy::reject_all(),
            "thread-1".to_owned(),
            Arc::downgrade(&connection),
        )
        .expect("active turn constructs");
        turn.set_provider_id("provider-turn-1")
            .expect("provider turn id sets");
        connection
            .set_active_turn(Arc::clone(&turn))
            .expect("active turn attaches");
        turn.mark_cancelled();

        let late_request = serde_json::to_vec(&json!({
            "id": 99,
            "method": "item/tool/requestUserInput",
            "params": {
                "threadId": "thread-1",
                "turnId": "provider-turn-1",
                "itemId": "item-1",
                "questions": []
            }
        }))
        .expect("serializes");
        futures_executor::block_on(connection.dispatch(&late_request))
            .expect("late non-tool server request on stopping turn must not fail the session");

        let writes = process.writes.lock().expect("writes lock");
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0]["id"], json!(99));
        assert_eq!(writes[0]["error"]["code"], json!(-32601));
    }
}
