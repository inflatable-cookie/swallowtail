//! Small prelude of runtime types imported across Swallowtail adapters.

pub use crate::{
    BoxEventStream, BoxFuture, CancellationControl, CleanupOutcome, Deadline, DeadlineObservation,
    HostServices, InteractiveSessionDriver, InteractiveSessionHandle, JoinedTask, MonotonicInstant,
    OperationContent, PreparationFailure, PreparationProbe, PreparationStage, RequestId,
    RuntimeEventKind, RuntimeFailure, RuntimeSessionId, RuntimeTurnId, ScopeId,
    SessionReasoningEffort, TerminalOutcome, TerminalStatus, TimeService, TurnHandle, TurnRequest,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prelude_exposes_core_adapter_types() {
        let _: fn(ScopeId) -> ScopeId = |scope| scope;
        let _: fn(RequestId) -> RequestId = |request| request;
        let _: fn(Deadline) -> Deadline = |deadline| deadline;
        let _: fn(RuntimeFailure) -> RuntimeFailure = |failure| failure;
        let _: fn(PreparationProbe) -> PreparationProbe = |probe| probe;
        let _: fn(SessionReasoningEffort) -> SessionReasoningEffort = |effort| effort;
        let _ = CleanupOutcome::NotApplicable;
        let _ = PreparationStage::TargetSelection;
    }
}
