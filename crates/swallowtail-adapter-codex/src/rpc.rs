use crate::chatgpt_preflight::{
    AccountGuardOutcome, AccountUpdateSnapshot, AccountUpdateTracker, check_account_guard,
};
use crate::turn_state::{
    ActiveTurn, duplicate_terminal_notification, malformed_notification,
    validate_strict_turn_completed_fields,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{
    CallbackId, CleanupOutcome, HostServices, ProcessHandle, ProcessInputChunk, RuntimeFailure,
    RuntimeTurnId, StderrTail,
};

/// Lifecycle notifications retained for the confirmation that reads them.
const MAX_RETAINED_LIFECYCLE_NOTIFICATIONS: usize = 256;
/// Maximum number of fire-and-forget request ids retained to ignore late replies.
const MAX_IGNORED_RESPONSES: usize = 256;
/// Maximum number of completed/interrupted turn wire-terminal entries retained.
const MAX_RETAINED_TURN_TERMINALS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TurnWireDisposition {
    AwaitingCleanupReceipt,
    WireTerminalObserved,
}

struct BoundedTurnTerminalHistory {
    entries: BTreeMap<(String, String), TurnWireDisposition>,
    order: VecDeque<(String, String)>,
    capacity: usize,
}

impl BoundedTurnTerminalHistory {
    fn new(capacity: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    fn set(&mut self, thread_id: &str, turn_id: &str, disposition: TurnWireDisposition) {
        let key = (thread_id.to_owned(), turn_id.to_owned());
        if let Some(existing) = self.entries.get_mut(&key) {
            *existing = disposition;
            return;
        }
        while self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.entries.insert(key.clone(), disposition);
        self.order.push_back(key);
    }

    fn get(&self, thread_id: &str, turn_id: &str) -> Option<TurnWireDisposition> {
        self.entries
            .get(&(thread_id.to_owned(), turn_id.to_owned()))
            .copied()
    }
}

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
        if let Some(waker) = self.waker.lock_unpoisoned().take() {
            waker.wake();
        }
    }

    fn poll_stopped(&self, context: &mut Context<'_>) -> Poll<()> {
        if self.stopped.load(Ordering::SeqCst) {
            return Poll::Ready(());
        }
        *self.waker.lock_unpoisoned() = Some(context.waker().clone());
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
    account_updates: Mutex<AccountUpdateTracker>,
    #[cfg(unix)]
    skills_generation: AtomicU64,
    strict_turn_observation: AtomicBool,
    turn_terminals: Mutex<BoundedTurnTerminalHistory>,
    idle_protocol_failure: Mutex<Option<RuntimeFailure>>,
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
            account_updates: Mutex::new(AccountUpdateTracker::default()),
            #[cfg(unix)]
            skills_generation: AtomicU64::new(0),
            strict_turn_observation: AtomicBool::new(false),
            turn_terminals: Mutex::new(BoundedTurnTerminalHistory::new(
                MAX_RETAINED_TURN_TERMINALS,
            )),
            idle_protocol_failure: Mutex::new(None),
            closing: AtomicBool::new(false),
            session_cancelled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            pump_stop: PumpStop::default(),
            cleanup: Mutex::new(None),
            stderr_tail: Mutex::new(StderrTail::default()),
        })
    }

    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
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

    pub(crate) async fn start_native_turn(
        &self,
        params: Value,
        turn: Arc<ActiveTurn>,
    ) -> Result<Value, RuntimeFailure> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.dispatch_request_with_id(id, "turn/start", params, Some(turn))
            .await?
            .await
    }

    pub(crate) async fn dispatch_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<ResponseFuture, RuntimeFailure> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.dispatch_request_with_id(id, method, params, None)
            .await
    }

    async fn request_with_id(
        &self,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Value, RuntimeFailure> {
        self.dispatch_request_with_id(id, method, params, None)
            .await?
            .await
    }

    async fn dispatch_request_with_id(
        &self,
        id: u64,
        method: &str,
        params: Value,
        native_start: Option<Arc<ActiveTurn>>,
    ) -> Result<ResponseFuture, RuntimeFailure> {
        let (sender, response) = response_channel(native_start);
        {
            let mut pending = self.pending.lock_unpoisoned();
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
            self.pending.lock_unpoisoned().remove(&id);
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
        self.ignored_responses.lock_unpoisoned().insert(id);
        let message = serde_json::json!({"id": id, "method": method, "params": params});
        if let Err(error) = self.write_message(&message).await {
            self.ignored_responses.lock_unpoisoned().remove(&id);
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

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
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

    #[cfg(test)]
    pub(crate) fn set_active_turn(&self, turn: Arc<ActiveTurn>) -> Result<(), RuntimeFailure> {
        self.install_active_turn_guarded(turn, None)
    }

    /// Atomically checks the account guard (when present) and installs the
    /// active turn under a consistent lock order (`active_turn` -> `account_updates`).
    ///
    /// This orders pump-observed `account/updated` recording against active-turn
    /// installation; `turn/start` request construction and the asynchronous stdin
    /// write follow afterward, and any `account/updated` arriving after
    /// installation is delivered to the installed active turn.
    pub(crate) fn install_active_turn_guarded(
        &self,
        turn: Arc<ActiveTurn>,
        account_guard: Option<AccountUpdateSnapshot>,
    ) -> Result<(), RuntimeFailure> {
        if self.strict_turn_observation()
            && let Some(error) = self.idle_protocol_failure.lock_unpoisoned().clone()
        {
            return Err(error);
        }
        let mut active = self.active_turn.lock_unpoisoned();
        if let Some(baseline) = account_guard {
            let current = self.account_updates.lock_unpoisoned().snapshot();
            match check_account_guard(baseline, current) {
                AccountGuardOutcome::Clear => {}
                AccountGuardOutcome::ReverifyRequired => {
                    return Err(failure(
                        "swallowtail.codex.preflight.reverify_required",
                        "Codex account/updated workspaceRoutingReady requires re-verification before turn/start",
                    ));
                }
                AccountGuardOutcome::Invalidated(refusal) => {
                    return Err(failure(refusal.diagnostic_code(), refusal.summary()));
                }
            }
        }
        if active.as_ref().is_some_and(|turn| !turn.is_finished()) {
            return Err(failure(
                "swallowtail.codex.app_server.turn_already_active",
                "Codex app-server session already has an active turn",
            ));
        }
        *active = Some(turn);
        Ok(())
    }

    #[cfg(unix)]
    pub(crate) fn has_active_turn(&self) -> bool {
        self.active_turn
            .lock_unpoisoned()
            .as_ref()
            .is_some_and(|turn| !turn.is_finished())
    }

    pub(crate) fn clear_active_turn(&self, turn: &Arc<ActiveTurn>) {
        let mut active = self.active_turn.lock_unpoisoned();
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
        self.cleanup.lock_unpoisoned().clone().unwrap_or_else(|| {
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
            .lock_unpoisoned()
            .iter()
            .cloned()
            .collect()
    }

    pub(crate) fn account_update_snapshot(&self) -> AccountUpdateSnapshot {
        self.account_updates.lock_unpoisoned().snapshot()
    }

    pub(super) fn record_account_updated_and_active_turn(
        &self,
        params: &Value,
    ) -> Option<Arc<ActiveTurn>> {
        let active = self.active_turn.lock_unpoisoned();
        self.account_updates
            .lock_unpoisoned()
            .record_account_updated(params);
        active.clone()
    }

    pub(crate) fn mark_turn_awaiting_cleanup_receipt(&self, thread_id: &str, turn_id: &str) {
        let mut history = self.turn_terminals.lock_unpoisoned();
        if history.get(thread_id, turn_id) != Some(TurnWireDisposition::WireTerminalObserved) {
            history.set(
                thread_id,
                turn_id,
                TurnWireDisposition::AwaitingCleanupReceipt,
            );
        }
    }

    pub(super) fn record_wire_terminal_observed(&self, thread_id: &str, turn_id: &str) {
        self.turn_terminals.lock_unpoisoned().set(
            thread_id,
            turn_id,
            TurnWireDisposition::WireTerminalObserved,
        );
    }

    /// Validates a strict `turn/completed` frame and checks whether it resolves
    /// a retained terminal entry (`AwaitingCleanupReceipt` or
    /// `WireTerminalObserved`) before dispatching to any active turn.
    ///
    /// Returns `Ok(true)` when the frame was consumed as the expected cleanup
    /// receipt for a locally interrupted turn, `Ok(false)` when no retained
    /// history entry matches this `(threadId, turn.id)`, or `Err(...)` when the
    /// frame is malformed or duplicates a previously observed wire terminal.
    pub(super) fn try_consume_retained_turn_completed(
        &self,
        params: &Value,
    ) -> Result<bool, RuntimeFailure> {
        let thread_id = params
            .get("threadId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(malformed_notification)?;
        let turn = params.get("turn").ok_or_else(malformed_notification)?;
        let (turn_id, _status) = validate_strict_turn_completed_fields(turn)?;
        let mut history = self.turn_terminals.lock_unpoisoned();
        match history.get(thread_id, turn_id) {
            Some(TurnWireDisposition::AwaitingCleanupReceipt) => {
                history.set(
                    thread_id,
                    turn_id,
                    TurnWireDisposition::WireTerminalObserved,
                );
                Ok(true)
            }
            Some(TurnWireDisposition::WireTerminalObserved) => {
                Err(duplicate_terminal_notification())
            }
            None => Ok(false),
        }
    }

    pub(super) fn record_idle_protocol_failure(&self, error: RuntimeFailure) {
        let mut slot = self.idle_protocol_failure.lock_unpoisoned();
        if slot.is_none() {
            *slot = Some(error);
        }
    }

    pub(super) fn record_inbound_decode_failure(&self) {
        self.account_updates
            .lock_unpoisoned()
            .record_decode_failure();
    }

    #[cfg(unix)]
    pub(crate) fn skills_generation(&self) -> Option<u64> {
        let generation = self.skills_generation.load(Ordering::SeqCst);
        (!self.closing.load(Ordering::SeqCst) && !self.closed.load(Ordering::SeqCst))
            .then_some(generation)
    }

    pub(crate) fn enable_strict_turn_observation(&self) {
        self.strict_turn_observation.store(true, Ordering::SeqCst);
    }

    pub(super) fn strict_turn_observation(&self) -> bool {
        self.strict_turn_observation.load(Ordering::SeqCst)
    }
}

mod pump;

struct ResponseState {
    result: Option<Result<Value, RuntimeFailure>>,
    waiter: Option<Waker>,
}

struct ResponseSender {
    state: Arc<Mutex<ResponseState>>,
    native_start: Option<Arc<ActiveTurn>>,
}

impl ResponseSender {
    fn complete(self, result: Result<Value, RuntimeFailure>) {
        // Bind the native turn from its own response on the pump. The next
        // frame may be an approval before the async caller sees this response.
        let result = result.and_then(|response| {
            if let Some(turn) = self.native_start {
                turn.confirm_native_start(&response)?;
            }
            Ok(response)
        });
        let mut state = self.state.lock_unpoisoned();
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
        let mut state = self.0.lock_unpoisoned();
        if let Some(result) = state.result.take() {
            Poll::Ready(result)
        } else {
            state.waiter = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

fn response_channel(native_start: Option<Arc<ActiveTurn>>) -> (ResponseSender, ResponseFuture) {
    let state = Arc::new(Mutex::new(ResponseState {
        result: None,
        waiter: None,
    }));
    (
        ResponseSender {
            state: Arc::clone(&state),
            native_start,
        },
        ResponseFuture(state),
    )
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
    use std::sync::Arc;
    use swallowtail_core::{ExecutionHostId, ProviderRequestPolicy};
    use swallowtail_runtime::{HostServices, ProcessHandle, RuntimeTurnId};
    use swallowtail_testkit::ScriptedProcess;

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
        let process = Arc::new(ScriptedProcess::new());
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
            crate::turn_state::TurnObservationMode::Standard,
            None,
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

        let writes: Vec<Value> = process
            .written_stdin()
            .into_iter()
            .map(|bytes| serde_json::from_slice(&bytes).expect("written RPC frame is valid JSON"))
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0]["id"], json!(99));
        assert_eq!(writes[0]["error"]["code"], json!(-32601));
    }
}
