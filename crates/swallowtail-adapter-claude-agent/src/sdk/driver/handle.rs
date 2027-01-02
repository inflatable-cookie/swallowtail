use super::session::ActiveSlot;
use crate::sdk::connection::{InterruptKind, SdkConnection, TURN_RELEASED};
use crate::sdk::failure::{command_rejected, failure};
use crate::sdk::turn::{ClaudeAgentSdkTurnInterruption, SdkActiveTurn};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{CancellationScope, TurnRef};
use swallowtail_runtime::DeadlineBound;
use swallowtail_runtime::{
    BoxEventStream, BoxFuture, CallbackAbandonment, CallbackExchange, CancellationAcknowledgement,
    CancellationControl, CleanupOutcome, HarnessCommandResponse, HarnessScheduledMessage,
    RuntimeFailure, RuntimeTurnId, TerminalOutcome, TurnHandle,
};

/// Interrupts the live turn through the SDK's own control surface. A receipt
/// exists only where the runtime advertised `interrupt_receipt_v1`; absence is
/// reported honestly rather than assumed away.
pub(super) struct TurnCancellation {
    connection: Arc<SdkConnection>,
    turn: Arc<SdkActiveTurn>,
    receipts_advertised: bool,
    bounded: DeadlineBound,
    requested: AtomicBool,
}

impl TurnCancellation {
    pub(super) fn new(
        connection: Arc<SdkConnection>,
        turn: Arc<SdkActiveTurn>,
        receipts_advertised: bool,
        bounded: DeadlineBound,
    ) -> Self {
        Self {
            connection,
            turn,
            receipts_advertised,
            bounded,
            requested: AtomicBool::new(false),
        }
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    async fn interrupt(
        &self,
        kind: InterruptKind,
    ) -> Result<CancellationAcknowledgement, RuntimeFailure> {
        if self.requested.swap(true, Ordering::SeqCst) {
            return Ok(CancellationAcknowledgement::AlreadyRequested);
        }
        let id = self.connection.next_command_id("interrupt");
        // Cancellation is a request, never a claim of provider truth. Both
        // halves are bounded by the caller's turn deadline: the wire write
        // itself, because a stalled process write would otherwise hold this
        // public control forever, and then the receipt.
        let Some(response) = self
            .bounded
            .run(self.connection.interrupt(id, &self.turn, kind))
            .await
        else {
            return Ok(CancellationAcknowledgement::Requested);
        };
        let response = response.inspect_err(|error| {
            if error.diagnostic().code() == TURN_RELEASED {
                self.requested.store(false, Ordering::SeqCst);
            }
        })?;
        if !response.success {
            return Err(command_rejected(
                "swallowtail.claude-agent.sdk.interrupt_rejected",
                "Claude Agent SDK sidecar rejected the interrupt",
                response
                    .failure_code
                    .expect("a rejected response carries its fixed sidecar code"),
            ));
        }
        let receipt = response
            .data
            .as_ref()
            .and_then(|data| data.get("receipt"))
            .and_then(Value::as_bool);
        if receipt == Some(true) && !self.receipts_advertised {
            return Err(failure(
                "swallowtail.claude-agent.sdk.interrupt_receipt_unadvertised",
                "Claude Agent SDK sidecar reported an interrupt receipt the runtime never advertised",
            ));
        }
        if matches!(kind, InterruptKind::Request)
            && let Some(native_receipt) = receipt
            && response
                .data
                .as_ref()
                .and_then(|data| data.get("interrupted"))
                == Some(&Value::Bool(true))
        {
            self.turn
                .interruption()
                .record_acknowledgement(native_receipt);
        }
        Ok(CancellationAcknowledgement::Requested)
    }
}

impl CancellationControl for TurnCancellation {
    fn scope(&self) -> CancellationScope {
        CancellationScope::ActiveTurn
    }

    fn request(&self) -> BoxFuture<'_, Result<CancellationAcknowledgement, RuntimeFailure>> {
        Box::pin(self.interrupt(InterruptKind::Request))
    }
}

/// Session-scoped cancellation is a local request, and deliberately performs
/// no host call.
///
/// `CancellationControl::request` carries no caller deadline, so any host await
/// here would be an unbounded public control. Instead the request is recorded
/// and the live turn is marked cancelled; the descendant termination itself is
/// owned by `close`, which runs inside the caller's cleanup deadline. This
/// never claims the provider stopped, which cancellation may not claim anyway.
pub(super) struct SessionCancellation {
    active: ActiveSlot,
    requested: AtomicBool,
}

impl SessionCancellation {
    pub(super) fn new(active: ActiveSlot) -> Self {
        Self {
            active,
            requested: AtomicBool::new(false),
        }
    }

    /// Reports whether the consumer asked the session to cancel, so close can
    /// treat the session as already cancelled.
    pub(super) fn was_requested(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }
}

impl CancellationControl for SessionCancellation {
    fn scope(&self) -> CancellationScope {
        CancellationScope::InteractiveSession
    }

    fn request(&self) -> BoxFuture<'_, Result<CancellationAcknowledgement, RuntimeFailure>> {
        let already = self.requested.swap(true, Ordering::SeqCst);
        // No awaits at all: this returns inside any caller bound by construction.
        if let Some(active) = self.active.lock_unpoisoned().as_ref() {
            active.turn.mark_cancelled();
        }
        Box::pin(async move {
            if already {
                Ok(CancellationAcknowledgement::AlreadyRequested)
            } else {
                Ok(CancellationAcknowledgement::Requested)
            }
        })
    }
}

/// One turn on the prepared Claude SDK route, with route-local interruption evidence.
pub struct ClaudeAgentSdkTurnHandle {
    events: Option<BoxEventStream>,
    callbacks: Option<CallbackExchange>,
    terminal: Option<BoxFuture<'static, TerminalOutcome>>,
    cancellation: TurnCancellation,
    turn: Arc<SdkActiveTurn>,
    connection: Arc<SdkConnection>,
    active: ActiveSlot,
}

pub(super) struct TurnBinding {
    pub(super) connection: Arc<SdkConnection>,
    pub(super) turn: Arc<SdkActiveTurn>,
    pub(super) active: ActiveSlot,
    pub(super) receipts_advertised: bool,
    pub(super) bounded: DeadlineBound,
}

impl ClaudeAgentSdkTurnHandle {
    pub(super) fn new(
        events: BoxEventStream,
        callbacks: CallbackExchange,
        terminal: BoxFuture<'static, TerminalOutcome>,
        binding: TurnBinding,
    ) -> Self {
        Self {
            events: Some(events),
            callbacks: Some(callbacks),
            terminal: Some(terminal),
            cancellation: TurnCancellation::new(
                Arc::clone(&binding.connection),
                Arc::clone(&binding.turn),
                binding.receipts_advertised,
                binding.bounded.clone(),
            ),
            turn: binding.turn,
            connection: binding.connection,
            active: binding.active,
        }
    }

    /// Returns a read-only observation that can be retained through close.
    #[must_use]
    pub fn interruption(&self) -> ClaudeAgentSdkTurnInterruption {
        self.turn.interruption().clone()
    }
}

impl TurnHandle for ClaudeAgentSdkTurnHandle {
    fn turn_id(&self) -> &RuntimeTurnId {
        self.turn.runtime_id()
    }

    fn provider_turn_ref(&self) -> Option<&TurnRef> {
        None
    }

    fn take_events(&mut self) -> Option<BoxEventStream> {
        self.events.take()
    }

    fn take_callbacks(&mut self) -> Option<CallbackExchange> {
        self.callbacks.take()
    }

    fn schedule_harness_message(
        &mut self,
        message: HarnessScheduledMessage,
    ) -> BoxFuture<'_, Result<HarnessCommandResponse, RuntimeFailure>> {
        Box::pin(async move {
            Ok(HarnessCommandResponse::new(
                message.command_id().clone(),
                swallowtail_runtime::HarnessCommandAcknowledgement::Rejected,
            ))
        })
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        &self.cancellation
    }

    fn take_terminal_outcome(&mut self) -> Option<BoxFuture<'static, TerminalOutcome>> {
        self.terminal.take()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, CleanupOutcome> {
        Box::pin(async move {
            if !self.turn.is_finished() {
                let _ = self.cancellation.interrupt(InterruptKind::TurnClose).await;
            }
            self.turn
                .abandon_admissions(CallbackAbandonment::TurnTerminated);
            if !self.connection.clear_active_turn(&self.turn) {
                // The session still owns the native close. Retain the exact
                // timed-out turn to drain its one interruption terminal; the
                // session guardian (or next-turn reap) owns the slot/task.
                return CleanupOutcome::NotApplicable;
            }
            let mut slot = self.active.lock_unpoisoned();
            if slot
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(&active.turn, &self.turn))
            {
                slot.take();
            }
            CleanupOutcome::NotApplicable
        })
    }
}
