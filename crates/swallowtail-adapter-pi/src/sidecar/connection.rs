use super::PiSdkSidecarWire;
use super::failure::{failure, protocol_failure};
use super::replay::ReplayCollector;
use super::turn::SidecarActiveTurn;
use super::wire::{MAXIMUM_COMMAND_ID_BYTES, PiSdkSidecarCommand, encode_command};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
#[cfg(test)]
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{SafeDiagnostic, SessionRef};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, ControlPriority, Controlled, Deadline, DeadlineObservation,
    DebugObservationKind, HostServices, ProcessHandle, ProcessInputChunk, RuntimeFailure,
    race_with_controls,
};

#[cfg(test)]
mod connection_tests;
mod pump;

const MAXIMUM_PENDING_COMMANDS: usize = 16;
const MAXIMUM_TRACKED_IDS: usize = 4096;
const MAXIMUM_TRACKED_ID_BYTES: usize = 1024;
/// How long one `close` acknowledgement may hold the shutdown stages.
const CLOSE_ACKNOWLEDGEMENT_GRACE: Duration = Duration::from_millis(500);

pub(crate) struct CommandResult {
    pub(crate) success: bool,
    pub(crate) data: Option<Value>,
}

pub(super) const TURN_RELEASED: &str = "swallowtail.pi.sdk-sidecar.turn_released";

struct TurnControl<'a>(&'a AtomicUsize);

impl Drop for TurnControl<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) struct SidecarConnection {
    process: Arc<dyn ProcessHandle>,
    services: HostServices,
    wire: PiSdkSidecarWire,
    pending: Mutex<BTreeMap<String, PendingCommand>>,
    superseded_aborts: Mutex<BTreeSet<String>>,
    abandoned_close: Mutex<Option<String>>,
    used_ids: Mutex<BTreeSet<String>>,
    used_caller_turn_ids: Mutex<BTreeSet<String>>,
    used_caller_command_ids: Mutex<BTreeSet<String>>,
    next_wire_id: AtomicU64,
    active_turn: Mutex<Option<Arc<SidecarActiveTurn>>>,
    controls_in_flight: AtomicUsize,
    replay: Mutex<Option<ReplayCollector>>,
    closed: AtomicBool,
    terminal_error: Mutex<Option<SafeDiagnostic>>,
    cleanup: Mutex<Option<CleanupOutcome>>,
    #[cfg(test)]
    send_registration_gate: Mutex<Option<Arc<(Barrier, Barrier)>>>,
}

impl SidecarConnection {
    #[cfg(test)]
    pub(crate) fn new(process: Arc<dyn ProcessHandle>, services: HostServices) -> Arc<Self> {
        Self::for_wire(process, services, PiSdkSidecarWire::V1)
    }

    pub(super) fn for_wire(
        process: Arc<dyn ProcessHandle>,
        services: HostServices,
        wire: PiSdkSidecarWire,
    ) -> Arc<Self> {
        Arc::new(Self {
            process,
            services,
            wire,
            pending: Mutex::new(BTreeMap::new()),
            superseded_aborts: Mutex::new(BTreeSet::new()),
            abandoned_close: Mutex::new(None),
            used_ids: Mutex::new(BTreeSet::new()),
            used_caller_turn_ids: Mutex::new(BTreeSet::new()),
            used_caller_command_ids: Mutex::new(BTreeSet::new()),
            next_wire_id: AtomicU64::new(1),
            active_turn: Mutex::new(None),
            controls_in_flight: AtomicUsize::new(0),
            replay: Mutex::new(None),
            closed: AtomicBool::new(false),
            terminal_error: Mutex::new(None),
            cleanup: Mutex::new(None),
            #[cfg(test)]
            send_registration_gate: Mutex::new(None),
        })
    }

    pub(super) const fn wire(&self) -> PiSdkSidecarWire {
        self.wire
    }

    /// Allocates a unique, bounded, connection-owned wire command ID.
    ///
    /// All caller-derived commands (`prompt`, `abort`, `deadline-abort`,
    /// `close`, `steer`, `follow-up`) use this namespace so no caller-supplied
    /// identifier can collide with another command's wire ID or exceed
    /// `MAXIMUM_COMMAND_ID_BYTES`.
    pub(crate) fn next_command_id(&self, prefix: &str) -> String {
        let seq = self.next_wire_id.fetch_add(1, Ordering::SeqCst);
        let id = format!("{prefix}:w-{seq}");
        debug_assert!(id.len() <= MAXIMUM_COMMAND_ID_BYTES);
        id
    }

    /// Reserves a caller-supplied turn ID for `prompt` independently of wire
    /// IDs and scheduled command IDs so repeating a settled turn ID is rejected
    /// before dispatch without colliding with connection-owned wire IDs.
    pub(crate) fn reserve_caller_turn_id(&self, turn_id: &str) -> Result<(), RuntimeFailure> {
        reserve_id(&self.used_caller_turn_ids, turn_id, MAXIMUM_TRACKED_IDS)
    }

    /// Reserves a caller-supplied scheduled command ID independently of wire
    /// IDs so duplicate caller command IDs are rejected without colliding with
    /// connection-owned wire IDs.
    pub(crate) fn reserve_caller_command_id(&self, caller_id: &str) -> Result<(), RuntimeFailure> {
        reserve_id(
            &self.used_caller_command_ids,
            caller_id,
            MAXIMUM_TRACKED_IDS,
        )
    }

    pub(crate) fn services(&self) -> &HostServices {
        &self.services
    }

    pub(crate) fn emit_protocol_debug(&self, error: &RuntimeFailure, stage: &'static str) {
        let diagnostic = error.diagnostic();
        self.services.emit_failure_debug(
            DebugObservationKind::ProtocolParse,
            "pi.sdk-sidecar",
            stage,
            diagnostic.code(),
            diagnostic.message(),
        );
    }

    pub(crate) async fn command(
        &self,
        id: String,
        command: PiSdkSidecarCommand,
        params: Value,
    ) -> Result<CommandResult, RuntimeFailure> {
        self.send_command(id, command, params, None, None).await
    }

    pub(crate) async fn command_tracked(
        &self,
        id: String,
        command: PiSdkSidecarCommand,
        params: Value,
        dispatched: &AtomicBool,
    ) -> Result<CommandResult, RuntimeFailure> {
        self.send_command(id, command, params, Some(dispatched), None)
            .await
    }

    pub(crate) async fn abort_command(
        &self,
        id: String,
        turn: &Arc<SidecarActiveTurn>,
    ) -> Result<CommandResult, RuntimeFailure> {
        let _claim = self.claim_turn_control(turn, PiSdkSidecarCommand::Abort)?;
        self.send_command(
            id,
            PiSdkSidecarCommand::Abort,
            json!({"turnId": turn.runtime_id().as_str()}),
            None,
            Some(Arc::clone(turn)),
        )
        .await
    }

    pub(crate) async fn schedule_message(
        &self,
        id: String,
        turn: &Arc<SidecarActiveTurn>,
        command: PiSdkSidecarCommand,
        text: &str,
    ) -> Result<CommandResult, RuntimeFailure> {
        let _claim = self.claim_turn_control(turn, command)?;
        self.command(
            id,
            command,
            json!({"turnId": turn.runtime_id().as_str(), "text": text}),
        )
        .await
    }

    /// Claims the same turn slot that successor admission checks. The
    /// claim spans the write and response; the sidecar retains its own claim
    /// in case this future is dropped before it answers.
    fn claim_turn_control(
        &self,
        turn: &Arc<SidecarActiveTurn>,
        command: PiSdkSidecarCommand,
    ) -> Result<TurnControl<'_>, RuntimeFailure> {
        let active = self.active_turn.lock_unpoisoned();
        if turn.is_finished()
            || !active
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, turn))
        {
            return Err(failure(
                TURN_RELEASED,
                "Pi SDK sidecar turn no longer owns controls",
            ));
        }
        if command == PiSdkSidecarCommand::Abort {
            turn.mark_abort_in_flight();
        }
        self.controls_in_flight.fetch_add(1, Ordering::SeqCst);
        Ok(TurnControl(&self.controls_in_flight))
    }

    /// Removes every other pending abort for `turn` and queues the same
    /// outcome for each on `deliveries`. The caller queues them only after
    /// [`SidecarActiveTurn::reconcile_abort_response`] has settled the turn,
    /// so no abort waiter can wake before that reconciliation.
    pub(crate) fn drain_sibling_aborts(
        &self,
        turn: &Arc<SidecarActiveTurn>,
        success: bool,
        deliveries: &mut ResponseDeliveries,
    ) {
        let siblings: Vec<(String, ResponseSender)> = {
            let mut pending = self.pending.lock_unpoisoned();
            let ids: Vec<String> = pending
                .iter()
                .filter(|(_, entry)| {
                    entry
                        .abort_turn
                        .as_ref()
                        .is_some_and(|other| Arc::ptr_eq(other, turn))
                })
                .map(|(id, _)| id.clone())
                .collect();
            let mut drained = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(entry) = pending.remove(&id) {
                    drained.push((id, entry.sender));
                }
            }
            drained
        };
        if siblings.is_empty() {
            return;
        }
        let mut superseded = self.superseded_aborts.lock_unpoisoned();
        for (id, sender) in siblings {
            superseded.insert(id);
            deliveries.queue(
                sender,
                Ok(CommandResult {
                    success,
                    data: None,
                }),
            );
        }
    }

    async fn send_command(
        &self,
        id: String,
        command: PiSdkSidecarCommand,
        params: Value,
        dispatched: Option<&AtomicBool>,
        abort_turn: Option<Arc<SidecarActiveTurn>>,
    ) -> Result<CommandResult, RuntimeFailure> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_failure());
        }
        #[cfg(test)]
        if let Some(gate) = self.send_registration_gate.lock_unpoisoned().clone() {
            gate.0.wait();
            gate.1.wait();
        }
        // Encode before remembering the ID, so an invalid or oversized record
        // cannot exhaust the connection's correlation history.
        let bytes =
            encode_command(self.wire, &id, command, params).map_err(|_| protocol_failure())?;
        let id_limit = match command {
            PiSdkSidecarCommand::Close => MAXIMUM_TRACKED_IDS,
            PiSdkSidecarCommand::Abort => MAXIMUM_TRACKED_IDS - 1,
            _ => MAXIMUM_TRACKED_IDS - 2,
        };
        reserve_id(&self.used_ids, &id, id_limit)?;
        let (sender, response) = response_channel();
        let is_abort = abort_turn.is_some();
        {
            let mut pending = self.pending.lock_unpoisoned();
            // The pump can close the connection after the fast check above.
            // Recheck under the lock used to drain pending work, so a sender
            // cannot register after that drain and wait forever.
            if self.closed.load(Ordering::SeqCst) {
                return Err(self.closed_failure());
            }
            if pending.len() >= MAXIMUM_PENDING_COMMANDS {
                return Err(failure(
                    "swallowtail.pi.sdk-sidecar.command_capacity_exceeded",
                    "Pi SDK sidecar exceeded the pending command limit",
                ));
            }
            pending.insert(
                id.clone(),
                PendingCommand {
                    command,
                    sender,
                    abort_turn,
                },
            );
        }
        struct PendingGuard<'a> {
            pending: &'a Mutex<BTreeMap<String, PendingCommand>>,
            superseded_aborts: Option<&'a Mutex<BTreeSet<String>>>,
            id: Option<String>,
        }
        impl Drop for PendingGuard<'_> {
            fn drop(&mut self) {
                if let Some(id) = self.id.take() {
                    let mut pending = self.pending.lock_unpoisoned();
                    if pending.remove(&id).is_some()
                        && let Some(superseded) = self.superseded_aborts
                    {
                        superseded.lock_unpoisoned().insert(id);
                    }
                }
            }
        }
        let mut guard = PendingGuard {
            pending: &self.pending,
            superseded_aborts: is_abort.then_some(&self.superseded_aborts),
            // A dropped scheduling wait can still have a valid response
            // queued by the sidecar. Keep its correlation for the pump.
            id: (!matches!(
                command,
                PiSdkSidecarCommand::Steer | PiSdkSidecarCommand::FollowUp
            ))
            .then_some(id),
        };
        if let Some(dispatched) = dispatched {
            dispatched.store(true, Ordering::SeqCst);
        }
        self.process
            .write_stdin(ProcessInputChunk::new(bytes))
            .await?;
        let result = response.await;
        guard.id = None;
        result
    }

    pub(crate) fn set_active_turn(
        &self,
        turn: Arc<SidecarActiveTurn>,
    ) -> Result<(), RuntimeFailure> {
        let mut active = self.active_turn.lock_unpoisoned();
        if self.closed.load(Ordering::SeqCst) {
            return Err(self.closed_failure());
        }
        if self.controls_in_flight.load(Ordering::SeqCst) != 0
            || active.as_ref().is_some_and(|active| !active.is_finished())
        {
            return Err(failure(
                "swallowtail.pi.sdk-sidecar.turn_active",
                "Pi SDK sidecar session already has an active turn",
            ));
        }
        *active = Some(turn);
        Ok(())
    }

    /// Closes the connection to any further commands or turns when `turn`'s
    /// abort was rejected while `turn` is still the active unfinished turn.
    ///
    /// If `turn` already settled (or a replacement turn now owns the slot),
    /// the late refusal is ignored so it cannot terminate a replacement turn.
    pub(crate) fn close_on_rejected_abort(
        &self,
        turn: &Arc<SidecarActiveTurn>,
        diagnostic: SafeDiagnostic,
    ) -> bool {
        let mut active = self.active_turn.lock_unpoisoned();
        let is_current_unfinished = !turn.is_finished()
            && active
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, turn));
        if !is_current_unfinished {
            return false;
        }
        let pending = {
            let mut pending = self.pending.lock_unpoisoned();
            *self.terminal_error.lock_unpoisoned() = Some(diagnostic.clone());
            self.closed.store(true, Ordering::SeqCst);
            std::mem::take(&mut *pending)
        };
        let active_turn = active.take();
        drop(active);
        let error = RuntimeFailure::new(diagnostic.clone());
        let mut deliveries = ResponseDeliveries::new();
        for (_, pending) in pending {
            deliveries.queue(pending.sender, Err(error.clone()));
        }
        deliveries.flush();
        if let Some(active_turn) = active_turn
            && !active_turn.is_finished()
        {
            active_turn.fail_rejected_abort(diagnostic);
        }
        true
    }

    pub(crate) fn clear_active_turn(&self, turn: &Arc<SidecarActiveTurn>) {
        let mut active = self.active_turn.lock_unpoisoned();
        if active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, turn))
        {
            *active = None;
        }
    }

    /// Arms the bounded replay collector for one in-flight `session_replay`
    /// command. Only one replay phase may be armed at a time.
    pub(crate) fn arm_replay(&self, session: SessionRef) -> Result<(), RuntimeFailure> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(connection_closed());
        }
        let mut replay = self.replay.lock_unpoisoned();
        if replay.is_some() {
            return Err(failure(
                "swallowtail.pi.sdk-sidecar.replay_active",
                "Pi SDK sidecar already has an active replay phase",
            ));
        }
        *replay = Some(ReplayCollector::new(session));
        Ok(())
    }

    pub(crate) fn take_replay(&self) -> Option<ReplayCollector> {
        self.replay.lock_unpoisoned().take()
    }

    pub(crate) async fn begin_close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = self.process.close_stdin().await;
        let _ = self.process.request_stop().await;
    }

    /// Closes one session through the documented `close` command, then always
    /// runs the process shutdown stages.
    ///
    /// The acknowledgement is best effort: the shutdown stages run as soon as
    /// one grace expires, so a harness that never answers `close` cannot keep
    /// stdin open or the stop request unsent. Any outstanding acknowledgement
    /// is dropped before process shutdown begins.
    pub(crate) async fn close_session(&self, id: String, shutdown_deadline: Option<Deadline>) {
        let mut close = Box::pin(self.command(id.clone(), PiSdkSidecarCommand::Close, json!({})));
        let mut grace = self.close_acknowledgement_wait(shutdown_deadline);
        let acknowledged = matches!(
            race_with_controls(&mut close, None, grace.as_mut(), ControlPriority::WorkFirst,).await,
            Controlled::Completed(_)
        );
        if !acknowledged {
            let mut pending = self.pending.lock_unpoisoned();
            if pending.remove(&id).is_some() {
                // The pump can still receive this exact acknowledgement during shutdown.
                *self.abandoned_close.lock_unpoisoned() = Some(id);
            }
        }
        drop(close);
        self.begin_close().await;
    }

    fn close_acknowledgement_wait(
        &self,
        shutdown_deadline: Option<Deadline>,
    ) -> Option<BoxFuture<'static, DeadlineObservation>> {
        let time = self.services.time()?;
        let grace = time
            .now()
            .saturating_add_duration(CLOSE_ACKNOWLEDGEMENT_GRACE);
        let deadline = shutdown_deadline.map_or(grace, |deadline| deadline.instant().min(grace));
        Some(time.wait_until(Deadline::at(deadline)))
    }

    pub(crate) async fn force_stop(&self) -> Result<(), RuntimeFailure> {
        self.closed.store(true, Ordering::SeqCst);
        self.process.force_stop().await
    }

    pub(crate) fn cleanup_outcome(&self) -> CleanupOutcome {
        self.cleanup.lock_unpoisoned().clone().unwrap_or_else(|| {
            CleanupOutcome::Failed(SafeDiagnostic::new(
                "swallowtail.pi.sdk-sidecar.cleanup_missing",
                "Pi SDK sidecar process cleanup did not complete",
            ))
        })
    }
}

// Keep duplicate detection exact for the connection's lifetime. Eviction
// would allow a late response or a repeated caller ID to name new work.
fn reserve_id(ids: &Mutex<BTreeSet<String>>, id: &str, limit: usize) -> Result<(), RuntimeFailure> {
    if id.len() > MAXIMUM_TRACKED_ID_BYTES {
        return Err(failure(
            "swallowtail.pi.sdk-sidecar.command_id_too_long",
            "Pi SDK sidecar exceeded the command id byte limit",
        ));
    }
    let mut ids = ids.lock_unpoisoned();
    if ids.contains(id) {
        return Err(failure(
            "swallowtail.pi.sdk-sidecar.command_id_reused",
            "Pi SDK sidecar command id was reused",
        ));
    }
    if ids.len() >= limit {
        return Err(failure(
            "swallowtail.pi.sdk-sidecar.command_capacity_exceeded",
            "Pi SDK sidecar exceeded the connection command id limit",
        ));
    }
    ids.insert(id.to_owned());
    Ok(())
}

struct PendingCommand {
    command: PiSdkSidecarCommand,
    sender: ResponseSender,
    abort_turn: Option<Arc<SidecarActiveTurn>>,
}

#[derive(Default)]
struct ResponseState {
    result: Option<Result<CommandResult, RuntimeFailure>>,
    waiter: Option<Waker>,
}

pub(super) struct ResponseSender(Arc<Mutex<ResponseState>>);
struct ResponseFuture(Arc<Mutex<ResponseState>>);

fn response_channel() -> (ResponseSender, ResponseFuture) {
    let state = Arc::new(Mutex::new(ResponseState::default()));
    (ResponseSender(Arc::clone(&state)), ResponseFuture(state))
}

/// The one path by which a command response reaches its waiter.
///
/// Pump dispatch and connection teardown only queue deliveries here; the
/// queue is drained at exactly one point, in queue order:
///
/// - [`Self::flush`] after a whole pump batch dispatched without failure,
///   so every record in the batch (events included) is processed before
///   any waiter wakes;
/// - [`Self::fail_all`] when a batch record fails, failing every queued
///   waiter with the batch error instead of an earlier `Ok`, because the
///   pump is ending and no `Ok` may be acted on;
/// - [`Self::flush`] after teardown drains the pending map, with the
///   teardown error already queued per waiter.
///
/// Abort reconciliation stays ahead of queueing: dispatch reconciles the
/// turn and queues sibling aborts before queueing the primary response,
/// so a waiter can never observe its result before the turn settled.
#[derive(Default)]
pub(super) struct ResponseDeliveries {
    queue: Vec<(ResponseSender, Result<CommandResult, RuntimeFailure>)>,
}

impl ResponseDeliveries {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn queue(
        &mut self,
        sender: ResponseSender,
        result: Result<CommandResult, RuntimeFailure>,
    ) {
        self.queue.push((sender, result));
    }

    pub(super) fn flush(mut self) {
        for (sender, result) in std::mem::take(&mut self.queue) {
            sender.complete(result);
        }
    }

    pub(super) fn fail_all(mut self, error: &RuntimeFailure) {
        let failure = RuntimeFailure::new(error.diagnostic().clone());
        for (sender, _) in std::mem::take(&mut self.queue) {
            sender.complete(Err(failure.clone()));
        }
    }
}

impl Drop for ResponseDeliveries {
    /// A queue dropped without `flush`/`fail_all` (for example by a panic
    /// mid-batch) fails its remaining waiters instead of leaving them
    /// pending forever: nothing else completes a `ResponseSender`.
    fn drop(&mut self) {
        let failure = RuntimeFailure::new(SafeDiagnostic::new(
            "swallowtail.pi.sdk-sidecar.response_delivery_dropped",
            "Pi SDK sidecar response delivery was dropped before completion",
        ));
        for (sender, _) in std::mem::take(&mut self.queue) {
            sender.complete(Err(failure.clone()));
        }
    }
}

impl ResponseSender {
    pub(super) fn complete(self, result: Result<CommandResult, RuntimeFailure>) {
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

impl SidecarConnection {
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
        let failure = RuntimeFailure::new(error.diagnostic().clone());
        let mut deliveries = ResponseDeliveries::new();
        for (_, pending) in pending {
            deliveries.queue(pending.sender, Err(failure.clone()));
        }
        deliveries.flush();
        if let Some(turn) = self.active_turn.lock_unpoisoned().take()
            && !turn.is_finished()
        {
            turn.fail_connection(error.diagnostic().clone());
        }
    }

    fn closed_failure(&self) -> RuntimeFailure {
        match self.terminal_error.lock_unpoisoned().clone() {
            Some(diagnostic) => RuntimeFailure::new(diagnostic),
            None => connection_closed(),
        }
    }
}

fn connection_closed() -> RuntimeFailure {
    failure(
        "swallowtail.pi.sdk-sidecar.connection_closed",
        "Pi SDK sidecar connection is closed",
    )
}
