use std::sync::{Arc, Mutex};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::RuntimeTurnId;

/// Bounded evidence from the explicit Claude SDK turn cancellation control.
///
/// This evidence is independent of provider terminal status and tool effects.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClaudeAgentSdkTurnInterruptionState {
    /// The explicit Stop control has not claimed this turn.
    NotRequested,
    /// Stop claimed the turn. No acknowledgement has been observed.
    Requested,
    /// The correlated sidecar response acknowledged the interrupt.
    Acknowledged {
        /// The sidecar also reported the capability-gated native receipt.
        native_receipt: bool,
    },
}

/// A read-only interruption observation that can outlive the Claude SDK turn
/// and session handles. It retains only the turn id and the interruption state.
#[derive(Clone, Debug)]
pub struct ClaudeAgentSdkTurnInterruption {
    turn_id: RuntimeTurnId,
    state: Arc<Mutex<ClaudeAgentSdkTurnInterruptionState>>,
}

impl ClaudeAgentSdkTurnInterruption {
    pub(super) fn new(turn_id: RuntimeTurnId) -> Self {
        Self {
            turn_id,
            state: Arc::new(Mutex::new(
                ClaudeAgentSdkTurnInterruptionState::NotRequested,
            )),
        }
    }

    /// Returns the exact caller-assigned turn identity.
    #[must_use]
    pub const fn turn_id(&self) -> &RuntimeTurnId {
        &self.turn_id
    }

    /// Returns the latest proven interruption fact. Acknowledgement can arrive
    /// after the terminal outcome while the cancellation request is pending.
    #[must_use]
    pub fn state(&self) -> ClaudeAgentSdkTurnInterruptionState {
        *self.state.lock_unpoisoned()
    }

    pub(in crate::sdk) fn record_request(&self) {
        *self.state.lock_unpoisoned() = ClaudeAgentSdkTurnInterruptionState::Requested;
    }

    pub(in crate::sdk) fn record_acknowledgement(&self, native_receipt: bool) {
        *self.state.lock_unpoisoned() =
            ClaudeAgentSdkTurnInterruptionState::Acknowledged { native_receipt };
    }
}
