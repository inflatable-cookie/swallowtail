#![deny(missing_docs)]

use crate::{
    BoxEventStream, BoxFuture, CallbackExchange, CancellationControl, CleanupOutcome,
    HarnessCommandResponse, HarnessScheduledMessage, HostServices, NegotiatedSessionModelOptions,
    OperationDetachmentControl, ProviderSessionManagementBinding, RequestId, RuntimeFailure,
    RuntimeRunId, RuntimeSessionId, RuntimeTurnId, SessionCleanupRequest, SessionResumeBinding,
    TerminalOutcome, TurnRequest,
};
use swallowtail_core::{ReasoningMode, SessionRef, TurnRef};

/// Reasoning effort selection observed on an open interactive session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionReasoningEffort {
    /// Requested by the caller, with no separate provider confirmation yet.
    Requested(ReasoningMode),
    /// Confirmed by provider evidence for the active session.
    Confirmed(ReasoningMode),
}

impl SessionReasoningEffort {
    /// Returns the selected portable reasoning mode.
    #[must_use]
    pub const fn mode(&self) -> &ReasoningMode {
        match self {
            Self::Requested(mode) | Self::Confirmed(mode) => mode,
        }
    }

    /// Returns whether provider evidence confirmed the selected reasoning mode.
    #[must_use]
    pub const fn is_confirmed(&self) -> bool {
        matches!(self, Self::Confirmed(_))
    }
}

/// Owns one in-flight structured run and its operation-scoped resources.
///
/// Event, callback, management, and terminal receivers are take-once views.
/// Call [`RunHandle::close`] after terminal observation to join scoped work and
/// release host leases.
pub trait RunHandle: Send {
    /// Returns the caller-assigned request identity.
    fn request_id(&self) -> &RequestId;
    /// Returns the runtime identity assigned to this run.
    fn run_id(&self) -> &RuntimeRunId;
    /// Takes the ordered portable event stream, if it has not already been taken.
    fn take_events(&mut self) -> Option<BoxEventStream>;
    /// Takes the provider-callback exchange when this run supports callbacks.
    fn take_callbacks(&mut self) -> Option<CallbackExchange> {
        None
    }
    /// Takes inactive-session management authority produced by this run.
    fn take_management_binding(&mut self) -> Option<ProviderSessionManagementBinding> {
        None
    }
    /// Returns the run's cancellation control.
    fn cancellation(&self) -> &dyn CancellationControl;
    /// Returns explicit detachment control when the provider can outlive the observer.
    fn detachment(&self) -> Option<&dyn OperationDetachmentControl> {
        None
    }
    /// Takes the future that resolves exactly once with the terminal outcome.
    fn take_terminal_outcome(&mut self) -> Option<BoxFuture<'static, TerminalOutcome>>;
    /// Joins scoped work and releases operation-owned resources.
    fn close(self: Box<Self>) -> BoxFuture<'static, CleanupOutcome>;
}

/// Owns one in-flight turn within an interactive session.
///
/// A turn handle borrows no session state after creation. Consumers must close
/// it before starting another turn when the driver requires serialized turns.
pub trait TurnHandle: Send {
    /// Returns the caller-assigned runtime turn identity.
    fn turn_id(&self) -> &RuntimeTurnId;
    /// Returns the provider's opaque turn reference when available.
    fn provider_turn_ref(&self) -> Option<&TurnRef>;
    /// Takes the ordered portable event stream, if not already taken.
    fn take_events(&mut self) -> Option<BoxEventStream>;
    /// Takes the provider-callback exchange when this turn supports callbacks.
    fn take_callbacks(&mut self) -> Option<CallbackExchange> {
        None
    }
    /// Schedules a provider-harness message during the live turn.
    ///
    /// The default implementation reports that scheduling is unsupported.
    fn schedule_harness_message(
        &mut self,
        _message: HarnessScheduledMessage,
    ) -> BoxFuture<'_, Result<HarnessCommandResponse, RuntimeFailure>> {
        Box::pin(async {
            Err(RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
                "swallowtail.harness_message_scheduling_unsupported",
                "Turn does not support harness message scheduling",
            )))
        })
    }
    /// Returns the turn's cancellation control.
    fn cancellation(&self) -> &dyn CancellationControl;
    /// Returns explicit detachment control when the provider can outlive the observer.
    fn detachment(&self) -> Option<&dyn OperationDetachmentControl> {
        None
    }
    /// Takes the future that resolves exactly once with the terminal outcome.
    fn take_terminal_outcome(&mut self) -> Option<BoxFuture<'static, TerminalOutcome>>;
    /// Joins scoped work and releases turn-owned resources.
    fn close(self: Box<Self>) -> BoxFuture<'static, CleanupOutcome>;
}

/// Owns a reusable interactive provider session.
///
/// The handle exposes only authority established while opening, loading,
/// resuming, or recovering this exact session.
pub trait InteractiveSessionHandle: Send {
    /// Returns the request that created this runtime handle.
    fn request_id(&self) -> &RequestId;
    /// Returns the runtime identity assigned to the session.
    fn session_id(&self) -> &RuntimeSessionId;
    /// Returns the provider's opaque session reference when available.
    fn provider_session_ref(&self) -> Option<&SessionRef>;
    /// Returns persistable ordinary resume authority when the route supplies it.
    fn resume_binding(&self) -> Option<&SessionResumeBinding>;
    /// Returns inactive-session management authority when separately granted.
    fn management_binding(&self) -> Option<&ProviderSessionManagementBinding> {
        None
    }
    /// Model selectors advertised while opening or attaching this session.
    ///
    /// This must not be treated as a side-effect-free pre-session catalogue.
    fn negotiated_model_options(&self) -> Option<&NegotiatedSessionModelOptions> {
        None
    }
    /// Returns the reasoning effort selection active on this session, when
    /// requested and supported by the route.
    fn reasoning_effort(&self) -> Option<SessionReasoningEffort> {
        None
    }
    /// Selects or updates the reasoning effort for subsequent turns on this
    /// session, returning the active effort state.
    ///
    /// The default implementation reports that mid-session reasoning effort
    /// selection is unsupported on this route.
    fn set_reasoning_effort(
        &mut self,
        _effort: ReasoningMode,
    ) -> BoxFuture<'_, Result<SessionReasoningEffort, RuntimeFailure>> {
        Box::pin(async {
            Err(RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
                "swallowtail.reasoning_effort_selection_unsupported",
                "Interactive session does not support changing reasoning effort",
            )))
        })
    }
    /// Starts one ordinary turn using the supplied host services.
    fn start_turn<'a>(
        &'a mut self,
        request: TurnRequest,
        services: HostServices,
    ) -> BoxFuture<'a, Result<Box<dyn TurnHandle>, RuntimeFailure>>;
    /// Returns session-wide cancellation control.
    fn cancellation(&self) -> &dyn CancellationControl;
    /// Closes the session within the caller's host-monotonic cleanup boundary.
    fn close(
        self: Box<Self>,
        request: SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome>;
}
