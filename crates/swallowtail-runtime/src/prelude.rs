//! Small prelude of runtime types imported across Swallowtail adapters.

pub use crate::{
    BoxEventStream, BoxFuture, CancellationControl, CleanupOutcome, Deadline, DeadlineObservation,
    HostServices, InteractiveSessionDriver, InteractiveSessionHandle, JoinedTask, MonotonicInstant,
    OperationContent, PreparationFailure, PreparationProbe, PreparationStage, RequestId,
    RuntimeEventKind, RuntimeFailure, RuntimeSessionId, RuntimeTurnId, ScopeId,
    SessionReasoningEffort, TerminalOutcome, TerminalStatus, TimeService, TurnHandle, TurnRequest,
};
