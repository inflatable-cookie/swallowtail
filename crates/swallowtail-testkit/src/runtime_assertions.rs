use crate::{RecordingHostServices, RuntimePreflightFixture, poll_immediate};
use std::future::poll_fn;
use std::sync::Arc;
use swallowtail_core::{
    DiscoveryOutcome, DiscoveryStatus, DriverRole, ExecutionHostId, PreflightPlan, SafeDiagnostic,
    SessionAccessPolicy,
};
use swallowtail_runtime::{
    BoxEventStream, BoxFuture, CleanupOutcome, DiscoveryDriver, DiscoveryRequest,
    DriverRegistration, HostServices, InteractiveSessionDriver, InteractiveSessionHandle,
    ModelCatalogDriver, ModelCatalogRequest, OpenSessionRequest, OperationContent, OperationPolicy,
    RequestId, ResumeSessionRequest, RunHandle, RuntimeEvent, RuntimeEventKind, RuntimeFailure,
    SessionPlanAgreement, StructuredRunDriver, StructuredRunRequest, TerminalOutcome,
    TerminalStatus, WorkingResourceRef,
};

pub(crate) struct RecordingRejectingDriver {
    pub(crate) calls: Arc<std::sync::atomic::AtomicUsize>,
}

impl RecordingRejectingDriver {
    fn reject<T>(&self) -> BoxFuture<'_, Result<T, RuntimeFailure>> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async {
            Err(RuntimeFailure::new(SafeDiagnostic::new(
                "fixture.role_rejected",
                "Fixture role rejected",
            )))
        })
    }
}

impl DiscoveryDriver for RecordingRejectingDriver {
    fn discover(
        &self,
        _request: DiscoveryRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<DiscoveryOutcome>, RuntimeFailure>> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async { Ok(vec![DiscoveryOutcome::new(DiscoveryStatus::Absent, None)]) })
    }
}

impl StructuredRunDriver for RecordingRejectingDriver {
    fn start_run(
        &self,
        _plan: PreflightPlan,
        _request: StructuredRunRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn RunHandle>, RuntimeFailure>> {
        self.reject()
    }
}

impl ModelCatalogDriver for RecordingRejectingDriver {
    fn list_models(
        &self,
        _plan: PreflightPlan,
        _request: ModelCatalogRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<swallowtail_core::ModelCatalogEntry>, RuntimeFailure>> {
        self.reject()
    }
}

impl InteractiveSessionDriver for RecordingRejectingDriver {
    fn open_session(
        &self,
        _plan: PreflightPlan,
        _request: OpenSessionRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        self.reject()
    }

    fn resume_session(
        &self,
        _plan: PreflightPlan,
        _request: ResumeSessionRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        self.reject()
    }
}

/// Verifies dynamic host-role registration and routed service calls.
pub fn assert_dynamic_role_registration_and_calls() {
    let fixture = RuntimePreflightFixture::canonical();
    let driver = Arc::new(RecordingRejectingDriver {
        calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    });
    let calls = Arc::clone(&driver.calls);
    let descriptor = fixture.driver_descriptor().clone().with_roles([
        DriverRole::Discovery,
        DriverRole::ModelCatalog,
        DriverRole::StructuredRun,
        DriverRole::InteractiveSession,
    ]);
    let registration = DriverRegistration::new(descriptor)
        .with_discovery(driver.clone())
        .expect("descriptor declares discovery")
        .with_model_catalog(driver.clone())
        .expect("descriptor declares model catalog")
        .with_structured_run(driver.clone())
        .expect("descriptor declares structured run")
        .with_interactive_session(driver)
        .expect("descriptor declares interactive session");
    let services = RecordingHostServices::default().services().clone();
    let host_id = ExecutionHostId::new("fixture.host.local").expect("host id is valid");

    let discovered = poll_immediate(
        registration
            .discovery()
            .expect("discovery role is registered")
            .discover(DiscoveryRequest::new(host_id), services.clone()),
    )
    .expect("discovery fixture succeeds");
    assert_eq!(discovered[0].status(), DiscoveryStatus::Absent);

    let plan = fixture.preflight().expect("fixture preflight succeeds");
    let catalog_result = poll_immediate(
        registration
            .model_catalog()
            .expect("model catalog role is registered")
            .list_models(
                plan.clone(),
                ModelCatalogRequest::new(valid_request("request-catalog")),
                services.clone(),
            ),
    );
    assert!(catalog_result.is_err());
    let run_result = poll_immediate(
        registration
            .structured_run()
            .expect("run role is registered")
            .start_run(
                plan.clone(),
                StructuredRunRequest::new(
                    valid_request("request-run"),
                    OperationContent::new("fixture prompt").expect("content is valid"),
                    OperationPolicy::offline(),
                )
                .with_working_resource(
                    WorkingResourceRef::new("fixture-resource").expect("resource is valid"),
                ),
                services.clone(),
            ),
    );
    assert!(run_result.is_err());
    let session_result = poll_immediate(
        registration
            .interactive_session()
            .expect("session role is registered")
            .open_session(
                plan.clone(),
                OpenSessionRequest::new(
                    valid_request("request-session"),
                    WorkingResourceRef::new("fixture-resource").expect("resource is valid"),
                    None,
                    SessionPlanAgreement::explicit(SessionAccessPolicy::read_only(), None, None),
                ),
                services.clone(),
            ),
    );
    assert!(session_result.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 4);
}

/// Verifies that calls to unregistered host roles fail explicitly.
pub fn assert_missing_roles_are_explicit() {
    let fixture = RuntimePreflightFixture::canonical();
    let registration = DriverRegistration::new(fixture.driver_descriptor().clone());

    assert!(registration.discovery().is_none());
    assert!(registration.model_catalog().is_none());
    assert!(registration.structured_run().is_none());
    assert!(registration.interactive_session().is_none());

    let driver = Arc::new(RecordingRejectingDriver {
        calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    });
    let undeclared =
        DriverRegistration::new(fixture.driver_descriptor().clone()).with_discovery(driver);
    assert!(matches!(
        undeclared,
        Err(failure) if failure.role() == DriverRole::Discovery
    ));
}

/// Verifies cleanup outcomes preserve their distinct terminal states.
pub fn assert_cleanup_states_remain_distinct() {
    let failure = SafeDiagnostic::new("fixture.cleanup", "Cleanup failed");
    assert_ne!(CleanupOutcome::Clean, CleanupOutcome::Failed(failure));
    assert_ne!(CleanupOutcome::NotApplicable, CleanupOutcome::Clean);
}

/// Observed evidence from [`assert_semantic_event_overflow_conformance`].
#[derive(Debug)]
pub struct SemanticOverflowObservation {
    delivered: Vec<RuntimeEvent>,
    stream_error: RuntimeFailure,
    terminal: TerminalOutcome,
    close_cleanup: CleanupOutcome,
}

impl SemanticOverflowObservation {
    /// Returns every already-accepted event delivered before the overflow error.
    #[must_use]
    pub fn delivered(&self) -> &[RuntimeEvent] {
        &self.delivered
    }

    /// Returns the safe stream error surfaced when overflow occurred.
    #[must_use]
    pub const fn stream_error(&self) -> &RuntimeFailure {
        &self.stream_error
    }

    /// Returns the terminal outcome published for the overflowed operation.
    #[must_use]
    pub const fn terminal(&self) -> &TerminalOutcome {
        &self.terminal
    }

    /// Returns the cleanup outcome returned by joined handle or session close.
    #[must_use]
    pub const fn close_cleanup(&self) -> &CleanupOutcome {
        &self.close_cleanup
    }
}

/// Verifies Contract 009's semantic event-buffer overflow outcome on an
/// operation whose bounded semantic queue has been filled to `expected_capacity`
/// and overflowed by one additional semantic event before the consumer drains
/// the stream.
///
/// Asserts that:
/// - the terminal outcome resolves without polling the stream first and reports
///   [`TerminalStatus::RuntimeFailed`] (never `Completed` or `ProviderFailed`);
/// - every already-accepted event (exactly `expected_capacity`, starting with
///   `Started`, with strictly increasing sequence numbers) is delivered in order
///   before the stream surfaces `swallowtail.event_buffer_rejected` and closes;
/// - joined cleanup still runs and completes cleanly without failing.
pub async fn assert_semantic_event_overflow_conformance(
    mut events: BoxEventStream,
    terminal: BoxFuture<'static, TerminalOutcome>,
    close: BoxFuture<'static, CleanupOutcome>,
    expected_capacity: usize,
) -> SemanticOverflowObservation {
    assert!(
        expected_capacity > 0,
        "semantic event buffer capacity must be positive"
    );

    let terminal = terminal.await;
    assert!(
        matches!(terminal.status(), TerminalStatus::RuntimeFailed(_)),
        "Contract 009 requires semantic event overflow to terminate with RuntimeFailed, got: {:?}",
        terminal.status()
    );
    assert!(
        !matches!(terminal.cleanup(), CleanupOutcome::Failed(_)),
        "semantic event overflow must not fail terminal cleanup: {:?}",
        terminal.cleanup()
    );

    let mut delivered = Vec::with_capacity(expected_capacity);
    let mut stream_error = None;
    while let Some(item) = poll_fn(|context| events.as_mut().poll_next(context)).await {
        match item {
            Ok(event) => {
                assert!(
                    stream_error.is_none(),
                    "no event may follow the overflow stream error"
                );
                delivered.push(event);
            }
            Err(error) => {
                assert!(
                    stream_error.is_none(),
                    "overflow stream must surface at most one error"
                );
                stream_error = Some(error);
            }
        }
    }

    let stream_error = stream_error.expect(
        "Contract 009 requires the event stream to surface the semantic overflow error before closing",
    );
    assert_eq!(
        stream_error.diagnostic().code(),
        "swallowtail.event_buffer_rejected",
        "overflow stream error must report swallowtail.event_buffer_rejected"
    );
    assert_eq!(
        delivered.len(),
        expected_capacity,
        "all {expected_capacity} already-accepted events must be delivered before overflow"
    );
    assert_eq!(
        delivered[0].kind(),
        &RuntimeEventKind::Started,
        "first delivered event must be Started"
    );
    for pair in delivered.windows(2) {
        assert!(
            pair[1].sequence() > pair[0].sequence(),
            "delivered event sequences must increase monotonically ({} -> {})",
            pair[0].sequence(),
            pair[1].sequence()
        );
    }

    let close_cleanup = close.await;
    assert!(
        !matches!(close_cleanup, CleanupOutcome::Failed(_)),
        "joined close cleanup must not fail on semantic overflow: {close_cleanup:?}"
    );
    assert!(
        matches!(
            terminal.cleanup(),
            CleanupOutcome::Clean | CleanupOutcome::Degraded(_)
        ) || matches!(
            close_cleanup,
            CleanupOutcome::Clean | CleanupOutcome::Degraded(_)
        ),
        "joined cleanup must run (terminal: {:?}, close: {:?})",
        terminal.cleanup(),
        close_cleanup
    );

    SemanticOverflowObservation {
        delivered,
        stream_error,
        terminal,
        close_cleanup,
    }
}

fn valid_request(value: &str) -> RequestId {
    RequestId::new(value).expect("fixture request id is valid")
}

#[cfg(test)]
mod tests {
    use super::assert_semantic_event_overflow_conformance;
    use crate::block_on_fixture;
    use swallowtail_runtime::{
        CleanupOutcome, RuntimeEvent, RuntimeEventKind, TerminalOutcome, TerminalStatus,
        runtime_event_channel, terminal_outcome_channel,
    };

    #[test]
    fn semantic_event_overflow_conformance_verifies_exact_capacity_and_cleanup() {
        const CAPACITY: usize = 4;
        let (events, stream) = runtime_event_channel(CAPACITY).expect("capacity is valid");
        let (terminal, terminal_future) = terminal_outcome_channel();

        events
            .send(RuntimeEvent::new(0, RuntimeEventKind::Started))
            .expect("start accepted");
        for sequence in 1..CAPACITY as u64 {
            events
                .send(RuntimeEvent::new(sequence, RuntimeEventKind::Progress))
                .expect("semantic event within capacity accepted");
        }
        let overflow = events
            .send(RuntimeEvent::new(
                CAPACITY as u64,
                RuntimeEventKind::OutputAvailable,
            ))
            .expect_err("exact capacity + 1 overflows");
        let _ = terminal.complete(TerminalOutcome::new(
            TerminalStatus::RuntimeFailed(overflow.diagnostic().clone()),
            CleanupOutcome::Clean,
        ));
        events.mark_terminal();

        let observed = block_on_fixture(assert_semantic_event_overflow_conformance(
            Box::pin(stream),
            Box::pin(terminal_future),
            Box::pin(async { CleanupOutcome::Clean }),
            CAPACITY,
        ));
        assert_eq!(observed.delivered().len(), CAPACITY);
        assert_eq!(
            observed.stream_error().diagnostic().code(),
            "swallowtail.event_buffer_rejected"
        );
        assert!(matches!(
            observed.terminal().status(),
            TerminalStatus::RuntimeFailed(diagnostic)
                if diagnostic.code() == "swallowtail.event_buffer_rejected"
        ));
        assert_eq!(observed.close_cleanup(), &CleanupOutcome::Clean);
    }
}
