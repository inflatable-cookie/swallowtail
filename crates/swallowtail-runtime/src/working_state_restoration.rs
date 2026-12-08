#![deny(missing_docs)]

use crate::{
    BoxFuture, HostServices, InteractiveSessionDriver, InteractiveSessionHandle,
    OpenSessionRequest, ProviderSessionReconciliationOutcome, RuntimeFailure, RuntimeTurnId,
};

/// Route-qualified operation used by the common restart facade.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkingStateRestorationMethod {
    /// Read-only observation of an interrupted provider session turn.
    ProviderSessionReconciliation,
    /// New interactive session with explicit provider-context loss.
    FreshSessionReplacement,
}

/// A new usable session which carries no provider context from the lost one.
pub struct FreshSessionReplacementOutcome {
    interrupted_turn_id: RuntimeTurnId,
    session: Box<dyn InteractiveSessionHandle>,
}

impl FreshSessionReplacementOutcome {
    /// Creates a context-losing replacement outcome.
    #[must_use]
    pub const fn new(
        interrupted_turn_id: RuntimeTurnId,
        session: Box<dyn InteractiveSessionHandle>,
    ) -> Self {
        Self {
            interrupted_turn_id,
            session,
        }
    }

    #[must_use]
    /// Returns the unresolved interrupted consumer turn.
    pub const fn interrupted_turn_id(&self) -> &RuntimeTurnId {
        &self.interrupted_turn_id
    }

    #[must_use]
    /// Separates the interrupted turn identity from the new live session.
    pub fn into_parts(self) -> (RuntimeTurnId, Box<dyn InteractiveSessionHandle>) {
        (self.interrupted_turn_id, self.session)
    }
}

/// Truth-preserving result of the route-selected restoration method.
pub enum WorkingStateRestorationOutcome {
    /// Read-only provider-session observation.
    SessionReconciled(ProviderSessionReconciliationOutcome),
    /// Fresh interactive session with context loss.
    SessionReplaced(FreshSessionReplacementOutcome),
}

impl WorkingStateRestorationOutcome {
    /// Returns the exact route-selected method that produced this outcome.
    #[must_use]
    pub const fn method(&self) -> WorkingStateRestorationMethod {
        match self {
            Self::SessionReconciled(_) => {
                WorkingStateRestorationMethod::ProviderSessionReconciliation
            }
            Self::SessionReplaced(_) => WorkingStateRestorationMethod::FreshSessionReplacement,
        }
    }
}

/// One already prepared, route-qualified restoration operation.
///
/// The consuming receiver makes the common facade exact-once. Implementations
/// must not widen authority or select another method after execution begins.
pub trait WorkingStateRestorationOperation: Send + Sync {
    /// Returns the prepared method without starting provider work.
    fn method(&self) -> WorkingStateRestorationMethod;

    /// Consumes and executes the single prepared restoration method.
    fn restore(
        self: Box<Self>,
        services: HostServices,
    ) -> BoxFuture<'static, Result<WorkingStateRestorationOutcome, RuntimeFailure>>;
}

/// Consumer-facing facade over one route-selected restoration operation.
pub struct PreparedWorkingStateRestoration {
    operation: Box<dyn WorkingStateRestorationOperation>,
}

impl PreparedWorkingStateRestoration {
    /// Wraps one already prepared route-qualified restoration operation.
    #[must_use]
    pub fn new(operation: impl WorkingStateRestorationOperation + 'static) -> Self {
        Self {
            operation: Box::new(operation),
        }
    }

    #[must_use]
    /// Prepares a fresh interactive session with explicit context loss.
    pub fn fresh_session_replacement(
        interrupted_turn_id: RuntimeTurnId,
        driver: impl InteractiveSessionDriver + 'static,
        plan: swallowtail_core::PreflightPlan,
        request: OpenSessionRequest,
    ) -> Self {
        Self::new(FreshSessionReplacementOperation {
            interrupted_turn_id,
            driver: Box::new(driver),
            plan,
            request,
        })
    }

    #[must_use]
    /// Returns the selected method without executing it.
    pub fn method(&self) -> WorkingStateRestorationMethod {
        self.operation.method()
    }

    /// Consumes and executes the prepared restoration operation.
    pub fn restore(
        self,
        services: HostServices,
    ) -> BoxFuture<'static, Result<WorkingStateRestorationOutcome, RuntimeFailure>> {
        self.operation.restore(services)
    }
}

struct FreshSessionReplacementOperation {
    interrupted_turn_id: RuntimeTurnId,
    driver: Box<dyn InteractiveSessionDriver>,
    plan: swallowtail_core::PreflightPlan,
    request: OpenSessionRequest,
}

impl WorkingStateRestorationOperation for FreshSessionReplacementOperation {
    fn method(&self) -> WorkingStateRestorationMethod {
        WorkingStateRestorationMethod::FreshSessionReplacement
    }

    fn restore(
        self: Box<Self>,
        services: HostServices,
    ) -> BoxFuture<'static, Result<WorkingStateRestorationOutcome, RuntimeFailure>> {
        Box::pin(async move {
            let session = self
                .driver
                .open_session(self.plan, self.request, services)
                .await?;
            Ok(WorkingStateRestorationOutcome::SessionReplaced(
                FreshSessionReplacementOutcome::new(self.interrupted_turn_id, session),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PreparedWorkingStateRestoration, WorkingStateRestorationMethod,
        WorkingStateRestorationOperation, WorkingStateRestorationOutcome,
    };
    use crate::{BoxFuture, HostServices, RuntimeFailure};
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, Waker};
    use swallowtail_core::ExecutionHostId;

    struct FailedSessionReconciliation;

    impl WorkingStateRestorationOperation for FailedSessionReconciliation {
        fn method(&self) -> WorkingStateRestorationMethod {
            WorkingStateRestorationMethod::ProviderSessionReconciliation
        }

        fn restore(
            self: Box<Self>,
            _services: HostServices,
        ) -> BoxFuture<'static, Result<WorkingStateRestorationOutcome, RuntimeFailure>> {
            Box::pin(async {
                Err(RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
                    "fixture.reconciliation_failed",
                    "Fixture reconciliation failed without fallback",
                )))
            })
        }
    }

    #[test]
    fn prepared_method_is_visible_and_failure_is_returned_without_fallback() {
        let prepared = PreparedWorkingStateRestoration::new(FailedSessionReconciliation);
        assert_eq!(
            prepared.method(),
            WorkingStateRestorationMethod::ProviderSessionReconciliation
        );
        let services = HostServices::new(
            ExecutionHostId::new("fixture.host").expect("fixture host id is valid"),
        );
        let mut future = prepared.restore(services);
        let mut context = Context::from_waker(Waker::noop());
        let result = match Pin::new(&mut future).poll(&mut context) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("fixture restoration must resolve immediately"),
        };
        let error = match result {
            Ok(_) => panic!("fixture must fail"),
            Err(error) => error,
        };
        assert_eq!(error.diagnostic().code(), "fixture.reconciliation_failed");
    }
}
