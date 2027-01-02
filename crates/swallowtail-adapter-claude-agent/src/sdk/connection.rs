//! Bounded correlated connection to one Claude Agent SDK Node sidecar.
//!
//! Commands are correlated by single-use id, responses match their command,
//! events reach the active turn, and admission callbacks reach the turn's
//! bounded exchange. Pending work is capped, so a stalled consumer cannot
//! make the sidecar an unbounded buffer.

use self::stderr::safe_excerpt;
use super::failure::{failure, protocol_failure};
use super::turn::SdkActiveTurn;
use super::wire::{
    ClaudeAgentSdkCommand, ClaudeAgentSdkFailureCode, ClaudeAgentSdkToolDecision,
    encode_callback_response, encode_command,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
#[cfg(test)]
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{
    DebugObservationKind, HostServices, ProcessExit, ProcessHandle, ProcessInputChunk,
    RuntimeFailure,
};

mod pump;
mod stderr;

const MAXIMUM_PENDING_COMMANDS: usize = 16;
/// Maximum number of recent command ids retained for duplicate-id rejection.
const MAXIMUM_TRACKED_COMMAND_IDS: usize = 4096;

struct BoundedIdSet {
    entries: BTreeSet<String>,
    order: VecDeque<String>,
    capacity: usize,
}

impl BoundedIdSet {
    fn new(capacity: usize) -> Self {
        Self {
            entries: BTreeSet::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    fn insert(&mut self, id: String) -> bool {
        if self.entries.contains(&id) {
            return false;
        }
        while self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.entries.insert(id.clone());
        self.order.push_back(id);
        true
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

pub(crate) struct CommandResult {
    pub(crate) success: bool,
    pub(crate) data: Option<Value>,
    pub(crate) failure_code: Option<ClaudeAgentSdkFailureCode>,
    pub(crate) original_failure_code: Option<ClaudeAgentSdkFailureCode>,
}

pub(super) const TURN_RELEASED: &str = "swallowtail.claude-agent.sdk.turn_released";

#[derive(Clone, Copy)]
pub(crate) enum InterruptKind {
    Request,
    TurnClose,
    Deadline,
    SessionClose,
}

pub(crate) struct SdkConnection {
    process: Arc<dyn ProcessHandle>,
    services: HostServices,
    pending: Mutex<BTreeMap<String, PendingCommand>>,
    used_ids: Mutex<BoundedIdSet>,
    used_caller_turn_ids: Mutex<BoundedIdSet>,
    next_wire_id: AtomicU64,
    active_turn: Mutex<Option<Arc<SdkActiveTurn>>>,
    interrupts_in_flight: AtomicUsize,
    closed: AtomicBool,
    terminal_error: Mutex<Option<SafeDiagnostic>>,
    stderr_tail: Mutex<swallowtail_runtime::StderrTail>,
    exit: Mutex<Option<ProcessExit>>,
    #[cfg(test)]
    send_registration_gate: Mutex<Option<Arc<(Barrier, Barrier)>>>,
}

impl SdkConnection {
    pub(crate) fn new(process: Arc<dyn ProcessHandle>, services: HostServices) -> Arc<Self> {
        Arc::new(Self {
            process,
            services,
            pending: Mutex::new(BTreeMap::new()),
            used_ids: Mutex::new(BoundedIdSet::new(MAXIMUM_TRACKED_COMMAND_IDS)),
            used_caller_turn_ids: Mutex::new(BoundedIdSet::new(MAXIMUM_TRACKED_COMMAND_IDS)),
            next_wire_id: AtomicU64::new(1),
            active_turn: Mutex::new(None),
            interrupts_in_flight: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            terminal_error: Mutex::new(None),
            stderr_tail: Mutex::new(swallowtail_runtime::StderrTail::default()),
            exit: Mutex::new(None),
            #[cfg(test)]
            send_registration_gate: Mutex::new(None),
        })
    }

    /// Allocates a unique, bounded, connection-owned wire command ID.
    ///
    /// Outbound commands use this namespace so no caller-supplied identifier
    /// can collide with another command's wire ID, carry control characters,
    /// or exceed `MAXIMUM_COMMAND_ID_BYTES`.
    pub(crate) fn next_command_id(&self, prefix: &str) -> String {
        let seq = self.next_wire_id.fetch_add(1, Ordering::SeqCst);
        let id = format!("{prefix}:w-{seq}");
        debug_assert!(id.len() <= super::wire::MAXIMUM_COMMAND_ID_BYTES);
        id
    }

    /// Reserves a caller-supplied turn ID for `query` independently of wire
    /// IDs so repeating a settled turn ID is rejected locally before dispatch
    /// without colliding with connection-owned wire IDs.
    pub(crate) fn reserve_caller_turn_id(&self, turn_id: &str) -> Result<(), RuntimeFailure> {
        if !self
            .used_caller_turn_ids
            .lock_unpoisoned()
            .insert(turn_id.to_owned())
        {
            return Err(failure(
                "swallowtail.claude-agent.sdk.command_id_reused",
                "Claude Agent SDK sidecar command id was reused",
            ));
        }
        Ok(())
    }

    pub(crate) fn emit_protocol_debug(&self, error: &RuntimeFailure, stage: &'static str) {
        let diagnostic = error.diagnostic();
        self.services.emit_failure_debug(
            DebugObservationKind::ProtocolParse,
            "claude-agent.sdk",
            stage,
            diagnostic.code(),
            diagnostic.message(),
        );
    }

    /// Writes one correlated command and returns its pending response.
    ///
    /// The caller decides how the response is bounded. Nothing here awaits the
    /// provider, so no call site can accidentally inherit an unbounded wait.
    pub(crate) async fn send(
        &self,
        id: String,
        command: ClaudeAgentSdkCommand,
        params: Value,
    ) -> Result<ResponseFuture, RuntimeFailure> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_failure());
        }
        #[cfg(test)]
        if let Some(gate) = self.send_registration_gate.lock_unpoisoned().clone() {
            gate.0.wait();
            gate.1.wait();
        }
        if !self.used_ids.lock_unpoisoned().insert(id.clone()) {
            return Err(failure(
                "swallowtail.claude-agent.sdk.command_id_reused",
                "Claude Agent SDK sidecar command id was reused",
            ));
        }
        let (sender, response) = response_channel();
        {
            let mut pending = self.pending.lock_unpoisoned();
            // The pump can close the connection after the fast check above.
            // Recheck under the lock used to drain pending work, so a sender
            // cannot register after that drain and wait forever.
            if self.closed.load(Ordering::SeqCst) {
                return Err(self.closed_failure());
            }
            if pending.contains_key(&id) {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.command_id_reused",
                    "Claude Agent SDK sidecar command id was reused",
                ));
            }
            if pending.len() >= MAXIMUM_PENDING_COMMANDS {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.command_capacity_exceeded",
                    "Claude Agent SDK sidecar exceeded the pending command limit",
                ));
            }
            pending.insert(id.clone(), PendingCommand { command, sender });
        }
        let bytes = encode_command(&id, command, params).map_err(|_| protocol_failure())?;
        if let Err(error) = self
            .process
            .write_stdin(ProcessInputChunk::new(bytes))
            .await
        {
            self.pending.lock_unpoisoned().remove(&id);
            return Err(error);
        }
        Ok(response)
    }

    /// Sends one command and awaits its response. Public deadlines and bounded
    /// cleanup race this future at the call site.
    pub(crate) async fn command(
        &self,
        id: String,
        command: ClaudeAgentSdkCommand,
        params: Value,
    ) -> Result<CommandResult, RuntimeFailure> {
        self.send(id, command, params).await?.await
    }

    /// Claims the exact recipient under the same lock that admits successors.
    /// The receipt itself can outlive provider completion, so keep the claim
    /// until this future completes or is dropped. The sidecar also holds its
    /// own claim for the duration of the SDK call.
    pub(crate) async fn interrupt(
        &self,
        id: String,
        turn: &Arc<SdkActiveTurn>,
        kind: InterruptKind,
    ) -> Result<CommandResult, RuntimeFailure> {
        struct InFlight<'a>(&'a AtomicUsize);
        impl Drop for InFlight<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }

        let (_claim, unanswered) = {
            let active = self.active_turn.lock_unpoisoned();
            let live = match kind {
                InterruptKind::Request | InterruptKind::TurnClose => !turn.is_finished(),
                InterruptKind::Deadline => turn.is_timed_out(),
                // Session close has already resolved its local terminal.
                InterruptKind::SessionClose => true,
            };
            if !live
                || !active
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, turn))
            {
                return Err(failure(
                    TURN_RELEASED,
                    "Claude Agent SDK turn no longer owns interruption",
                ));
            }
            let unanswered = match kind {
                InterruptKind::Request => {
                    let unanswered = turn.interrupt_admissions();
                    turn.interruption().record_request();
                    unanswered
                }
                InterruptKind::TurnClose => {
                    turn.mark_cancelled();
                    turn.interrupt_admissions()
                }
                InterruptKind::Deadline | InterruptKind::SessionClose => Vec::new(),
            };
            self.interrupts_in_flight.fetch_add(1, Ordering::SeqCst);
            (InFlight(&self.interrupts_in_flight), unanswered)
        };
        let response = self
            .send(
                id,
                ClaudeAgentSdkCommand::Interrupt,
                json!({"turnId": turn.runtime_id().as_str()}),
            )
            .await?;
        // Settle the sidecar's outstanding promises without waiting for a
        // native terminal or cancellation notification.
        for sidecar_id in unanswered {
            self.respond_admission(&sidecar_id, ClaudeAgentSdkToolDecision::Deny)
                .await?;
        }
        response.await
    }

    pub(crate) async fn respond_admission(
        &self,
        sidecar_id: &str,
        decision: ClaudeAgentSdkToolDecision,
    ) -> Result<(), RuntimeFailure> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_failure());
        }
        let bytes =
            encode_callback_response(sidecar_id, decision).map_err(|_| protocol_failure())?;
        self.process
            .write_stdin(ProcessInputChunk::new(bytes))
            .await
    }

    pub(crate) fn set_active_turn(&self, turn: Arc<SdkActiveTurn>) -> Result<(), RuntimeFailure> {
        let mut active = self.active_turn.lock_unpoisoned();
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_failure());
        }
        if self.interrupts_in_flight.load(Ordering::SeqCst) != 0
            || active.as_ref().is_some_and(|active| !active.is_reusable())
        {
            return Err(failure(
                "swallowtail.claude-agent.sdk.turn_active",
                "Claude Agent SDK sidecar session already has an active turn",
            ));
        }
        *active = Some(turn);
        Ok(())
    }

    /// Roll back registration only when deadline setup failed before a task or
    /// query was submitted. Public completion uses `clear_active_turn` instead;
    /// an expired recipient must never lose its outstanding drain obligation.
    pub(crate) fn rollback_pre_query_turn(&self, turn: &Arc<SdkActiveTurn>) -> bool {
        let mut active = self.active_turn.lock_unpoisoned();
        if active.as_ref().is_some_and(|current| {
            Arc::ptr_eq(current, turn)
                && !current.is_query_committed()
                && !current.is_finished()
                && !current.is_timed_out()
        }) {
            *active = None;
            return true;
        }
        false
    }

    /// Commit before query enqueue/write. A failed or ambiguous send never
    /// restores the pre-query rollback privilege.
    pub(crate) fn commit_turn_query(
        &self,
        turn: &Arc<SdkActiveTurn>,
    ) -> Result<(), RuntimeFailure> {
        let active = self.active_turn.lock_unpoisoned();
        // This only commits ownership. The existing bounded command retains
        // responsibility for public deadline/closed failure ordering.
        if !active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, turn) && !current.is_query_committed())
        {
            return Err(failure(
                "swallowtail.claude-agent.sdk.turn_active",
                "Claude Agent SDK sidecar query recipient is no longer available",
            ));
        }
        turn.commit_query();
        Ok(())
    }

    pub(crate) fn clear_active_turn(&self, turn: &Arc<SdkActiveTurn>) -> bool {
        let mut active = self.active_turn.lock_unpoisoned();
        if active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, turn) && current.is_reusable())
        {
            *active = None;
            return true;
        }
        false
    }

    pub(crate) fn may_release_turn(&self, turn: &SdkActiveTurn) -> bool {
        let _active = self.active_turn.lock_unpoisoned();
        turn.is_reusable()
    }

    fn dispatch_turn_event(
        &self,
        event: super::wire::ClaudeAgentSdkEvent,
    ) -> Result<(), RuntimeFailure> {
        // Selection and dispatch share the replacement/expiry lock. Never take
        // a recipient snapshot and subsequently apply an event after replacement.
        let active = self.active_turn.lock_unpoisoned();
        match active.as_ref() {
            Some(turn) => turn.handle_event(event),
            None => Err(failure(
                "swallowtail.claude-agent.sdk.event_without_turn",
                "Claude Agent SDK sidecar emitted a turn event outside an active turn",
            )),
        }
    }

    /// Linearize deadline expiry with event dispatch and recipient replacement.
    /// A normal terminal that won the lock cannot acquire a timeout obligation.
    pub(crate) fn expire_turn(&self, turn: &Arc<SdkActiveTurn>) -> bool {
        let active = self.active_turn.lock_unpoisoned();
        if !active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, turn))
            || turn.is_finished()
        {
            return false;
        }
        turn.mark_timed_out();
        turn.fail_connection(SafeDiagnostic::new(
            "swallowtail.claude-agent.sdk.turn_deadline_elapsed",
            "Claude Agent SDK sidecar turn reached its host deadline",
        ));
        true
    }

    /// Ends sidecar input and requests cooperative stop. This is not a join
    /// and is never evidence that any process exited.
    pub(crate) async fn begin_close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = self.process.close_stdin().await;
        let _ = self.process.request_stop().await;
    }

    /// Returns the host-owned sidecar process this connection speaks to, so an
    /// enclosing cleanup guardian can own the same handle.
    pub(crate) fn process(&self) -> Arc<dyn ProcessHandle> {
        Arc::clone(&self.process)
    }

    /// Escalates through the host's descendant-tree termination authority.
    pub(crate) async fn escalate(&self) -> Result<(), RuntimeFailure> {
        self.closed.store(true, Ordering::SeqCst);
        self.process.force_stop().await
    }

    /// Returns the sidecar root exit the pump joined, carrying the host's own
    /// owned-tree completion evidence. `None` means no exit was observed, which
    /// is never evidence that the process stopped.
    pub(crate) fn observed_exit(&self) -> Option<ProcessExit> {
        *self.exit.lock_unpoisoned()
    }

    /// Closes command admission and resolves every waiter when the pump can no
    /// longer receive responses. The pending lock makes closure and draining
    /// one linearized transition with command registration.
    pub(crate) fn fail_connection(&self, error: &RuntimeFailure) {
        let pending = {
            let mut pending = self.pending.lock_unpoisoned();
            *self.terminal_error.lock_unpoisoned() = Some(error.diagnostic().clone());
            self.closed.store(true, Ordering::SeqCst);
            std::mem::take(&mut *pending)
        };
        for (_, command) in pending {
            command
                .sender
                .complete(Err(RuntimeFailure::new(error.diagnostic().clone())));
        }
        if let Some(turn) = self.active_turn.lock_unpoisoned().as_ref()
            && !turn.is_finished()
        {
            turn.fail_connection(error.diagnostic().clone());
        }
    }

    pub(crate) fn record_stderr(&self, bytes: &[u8]) {
        self.stderr_tail.lock_unpoisoned().append(bytes);
    }

    pub(crate) fn diagnostic_with_stderr(&self, diagnostic: SafeDiagnostic) -> SafeDiagnostic {
        let Some(excerpt) = safe_excerpt(&self.stderr_tail.lock_unpoisoned()) else {
            return diagnostic;
        };
        SafeDiagnostic::new(
            diagnostic.code(),
            format!("{}; stderr: {excerpt}", diagnostic.message()),
        )
        .with_failure_classification(diagnostic.failure_classification())
    }

    pub(crate) fn terminal_error_with_stderr(&self, error: RuntimeFailure) -> RuntimeFailure {
        RuntimeFailure::new(self.diagnostic_with_stderr(error.diagnostic().clone()))
    }

    fn closed_failure(&self) -> RuntimeFailure {
        match self.terminal_error.lock_unpoisoned().clone() {
            Some(diagnostic) => RuntimeFailure::new(diagnostic),
            None => connection_closed(),
        }
    }
}

#[cfg(test)]
mod connection_tests;

struct PendingCommand {
    command: ClaudeAgentSdkCommand,
    sender: ResponseSender,
}

#[derive(Default)]
struct ResponseState {
    result: Option<Result<CommandResult, RuntimeFailure>>,
    waiter: Option<Waker>,
}

struct ResponseSender(Arc<Mutex<ResponseState>>);
pub(crate) struct ResponseFuture(Arc<Mutex<ResponseState>>);

fn response_channel() -> (ResponseSender, ResponseFuture) {
    let state = Arc::new(Mutex::new(ResponseState::default()));
    (ResponseSender(Arc::clone(&state)), ResponseFuture(state))
}

impl ResponseSender {
    fn complete(self, result: Result<CommandResult, RuntimeFailure>) {
        let mut state = self.0.lock_unpoisoned();
        state.result = Some(result);
        if let Some(waiter) = state.waiter.take() {
            waiter.wake();
        }
    }
}

impl Future for ResponseFuture {
    type Output = Result<CommandResult, RuntimeFailure>;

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

pub(crate) fn connection_closed() -> RuntimeFailure {
    failure(
        "swallowtail.claude-agent.sdk.connection_closed",
        "Claude Agent SDK sidecar connection is closed",
    )
}
