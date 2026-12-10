use crate::registered_tool_fixture::FakeClock;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use swallowtail_core::{Diagnostic, EndpointAudience, ExecutionHostId, SafeDiagnostic};
use swallowtail_runtime::{
    ApprovedUrlRef, AttachmentDescriptor, AttachmentFileLease, AttachmentService,
    AuthorizedEndpoint, BlockingJob, BlockingWorkService, BoxFuture, CleanupOutcome,
    CredentialLease, CredentialRef, CredentialService, Deadline, DeadlineObservation,
    DebugObservation, DelegatedCredential, DeviceAuthorizationId, DeviceAuthorizationReceipt,
    DeviceCodeDisplayService, DeviceCodePrompt, DiagnosticObserver, EndpointRef, HostServices,
    JoinedTask, LoopbackCallbackId, LoopbackCallbackLease, LoopbackCallbackReceipt,
    LoopbackCallbackService, MaterializedFileRef, MaterializedResourceRef, MonotonicInstant,
    NetworkGrant, NetworkPolicyService, ProcessExit, ProcessHandle, ProcessInputChunk,
    ProcessOutputChunk, ProcessRequest, ProcessService, ResourceAccess, ResourceLease,
    ResourceLeaseIssuer, ResourceRepresentation, RuntimeFailure, SchemaDocument, SchemaFileLease,
    SchemaService, ScopeId, ScopedTaskService, TimeService, UrlOpenService, WorkingResourceRef,
    WorkingResourceService,
};

mod working_resource_io;

/// One host-service interaction recorded by [`RecordingHostServices`].
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RecordedHostCall {
    /// A scoped task was spawned.
    TaskSpawn,
    /// A scoped task handle was joined.
    TaskJoin,
    /// Blocking work was requested.
    BlockingWork,
    /// Monotonic time was observed.
    TimeNow,
    /// A deadline wait was requested.
    TimeWaitUntil,
    /// A child process was started.
    ProcessStart,
    /// Graceful process stop was requested.
    ProcessGracefulStop,
    /// Forced process stop was requested.
    ProcessForceStop,
    /// Process completion was awaited.
    ProcessWait,
    /// Network access was authorized.
    NetworkAuthorize,
    /// A credential lease was acquired.
    CredentialAcquire,
    /// A credential lease was released.
    CredentialRelease,
    /// A working resource was resolved.
    WorkingResourceResolve,
    /// A temporary working resource was created.
    WorkingResourceCreateTemporary,
    /// A working-resource lease was released.
    WorkingResourceRelease,
    /// Text was read through working-resource I/O.
    WorkingResourceReadText,
    /// Text was written through working-resource I/O.
    WorkingResourceWriteText,
    /// An attachment was materialized as a file.
    AttachmentMaterializeFile,
    /// A materialized attachment was released.
    AttachmentFileRelease,
    /// A schema was materialized as a file.
    SchemaMaterializeFile,
    /// A materialized schema was released.
    SchemaFileRelease,
    /// A safe diagnostic was observed.
    DiagnosticObserve,
    /// A structured debug observation was observed.
    DebugObserve,
    /// A host-approved sign-in URL was opened.
    UrlOpen,
    /// A sign-in loopback callback was bound.
    LoopbackBind,
    /// Sign-in loopback arrival was polled.
    LoopbackPoll,
    /// A credential reference was materialized from a loopback receipt.
    LoopbackMaterialize,
    /// A sign-in loopback lease was released.
    LoopbackRelease,
    /// A device code was displayed.
    DeviceCodeDisplay,
    /// Device authorization was polled.
    DevicePoll,
    /// A credential reference was materialized from a device receipt.
    DeviceMaterialize,
}

/// Configured result returned by recording host services.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecordingOutcome {
    /// Every fallible service interaction succeeds.
    Succeed,
    /// Every fallible service interaction returns this safe diagnostic.
    Fail(SafeDiagnostic),
}

impl RecordingOutcome {
    fn result(&self) -> Result<(), RuntimeFailure> {
        match self {
            Self::Succeed => Ok(()),
            Self::Fail(diagnostic) => Err(RuntimeFailure::new(diagnostic.clone())),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum RecordedProcessIoCall {
    WriteStdin,
    CloseStdin,
    ReadOutput,
}

#[derive(Default)]
struct RecordingState {
    resource_lease_issuer: ResourceLeaseIssuer,
    calls: Mutex<Vec<RecordedHostCall>>,
    process_io_calls: Mutex<Vec<RecordedProcessIoCall>>,
}

impl RecordingState {
    fn record(&self, call: RecordedHostCall) {
        self.calls
            .lock()
            .expect("recording host call lock poisoned")
            .push(call);
    }

    fn calls(&self) -> Vec<RecordedHostCall> {
        self.calls
            .lock()
            .expect("recording host call lock poisoned")
            .clone()
    }

    fn record_process_io(&self, call: RecordedProcessIoCall) {
        self.process_io_calls
            .lock()
            .expect("recording host process IO lock poisoned")
            .push(call);
    }

    fn process_io_calls(&self) -> Vec<RecordedProcessIoCall> {
        self.process_io_calls
            .lock()
            .expect("recording host process IO lock poisoned")
            .clone()
    }
}

#[derive(Clone)]
struct RecordingService {
    state: Arc<RecordingState>,
    outcome: RecordingOutcome,
    clock: Arc<FakeClock>,
    authorized_endpoint: String,
}

impl RecordingService {
    fn record(&self, call: RecordedHostCall) -> Result<(), RuntimeFailure> {
        self.state.record(call);
        self.outcome.result()
    }

    fn record_process_io(&self, call: RecordedProcessIoCall) -> Result<(), RuntimeFailure> {
        self.state.record_process_io(call);
        self.outcome.result()
    }

    fn cleanup(&self, call: RecordedHostCall) -> CleanupOutcome {
        self.state.record(call);
        match &self.outcome {
            RecordingOutcome::Succeed => CleanupOutcome::Clean,
            RecordingOutcome::Fail(diagnostic) => CleanupOutcome::Failed(diagnostic.clone()),
        }
    }
}

struct RecordingJoinedTask {
    service: RecordingService,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl JoinedTask for RecordingJoinedTask {
    fn join(self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let Self { service, thread } = *self;
        Box::pin(async move {
            let result = service.record(RecordedHostCall::TaskJoin);
            if let Some(handle) = thread {
                handle.join().map_err(|_| {
                    RuntimeFailure::new(SafeDiagnostic::new(
                        "swallowtail.testkit.recording_task_panicked",
                        "RecordingHostServices task panicked",
                    ))
                })?;
            }
            result
        })
    }
}

impl ScopedTaskService for RecordingService {
    fn spawn(
        &self,
        _scope: ScopeId,
        mut task: BoxFuture<'static, ()>,
    ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
        self.record(RecordedHostCall::TaskSpawn)?;
        let mut context = Context::from_waker(Waker::noop());
        let thread = match Pin::as_mut(&mut task).poll(&mut context) {
            Poll::Ready(()) => None,
            Poll::Pending => Some(std::thread::spawn(move || {
                crate::block_on_fixture(task);
            })),
        };
        Ok(Box::new(RecordingJoinedTask {
            service: self.clone(),
            thread,
        }))
    }
}

impl BlockingWorkService for RecordingService {
    fn run(
        &self,
        _scope: ScopeId,
        _job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let result = self.record(RecordedHostCall::BlockingWork);
        Box::pin(async move { result })
    }
}

impl TimeService for RecordingService {
    fn now(&self) -> MonotonicInstant {
        self.state.record(RecordedHostCall::TimeNow);
        self.clock.now()
    }

    fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
        self.state.record(RecordedHostCall::TimeWaitUntil);
        self.clock.wait_until(deadline)
    }
}

struct RecordingProcessHandle(RecordingService);

impl ProcessHandle for RecordingProcessHandle {
    fn write_stdin(&self, _chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let result = self.0.record_process_io(RecordedProcessIoCall::WriteStdin);
        Box::pin(async move { result })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let result = self.0.record_process_io(RecordedProcessIoCall::CloseStdin);
        Box::pin(async move { result })
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        let result = self
            .0
            .record_process_io(RecordedProcessIoCall::ReadOutput)
            .map(|()| None);
        Box::pin(async move { result })
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let result = self.0.record(RecordedHostCall::ProcessGracefulStop);
        Box::pin(async move { result })
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let result = self.0.record(RecordedHostCall::ProcessForceStop);
        Box::pin(async move { result })
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        let result = self.0.record(RecordedHostCall::ProcessWait);
        Box::pin(async move { result.map(|()| ProcessExit::new(true, Some(0))) })
    }
}

impl ProcessService for RecordingService {
    fn start(
        &self,
        _scope: ScopeId,
        _request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        let result = self
            .record(RecordedHostCall::ProcessStart)
            .map(|()| Box::new(RecordingProcessHandle(self.clone())) as Box<dyn ProcessHandle>);
        Box::pin(async move { result })
    }
}

impl NetworkPolicyService for RecordingService {
    fn authorize(
        &self,
        scope: ScopeId,
        endpoint: EndpointRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<NetworkGrant, RuntimeFailure>> {
        let authorized = AuthorizedEndpoint::new(self.authorized_endpoint.clone())
            .expect("recording endpoint is valid");
        let result = self
            .record(RecordedHostCall::NetworkAuthorize)
            .map(|()| NetworkGrant::new(scope, endpoint, audience, authorized));
        Box::pin(async move { result })
    }
}

impl CredentialService for RecordingService {
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        let result = self.record(RecordedHostCall::CredentialAcquire).map(|()| {
            CredentialLease::Delegated(DelegatedCredential::new(scope, reference, audience))
        });
        Box::pin(async move { result })
    }

    fn release(&self, _lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        let outcome = self.cleanup(RecordedHostCall::CredentialRelease);
        Box::pin(async move { outcome })
    }
}

impl WorkingResourceService for RecordingService {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        let result = self
            .record(RecordedHostCall::WorkingResourceResolve)
            .map(|()| {
                ResourceLease::consumer_owned(scope, reference, access, representation)
                    .with_issuer(&self.state.resource_lease_issuer)
            })
            .and_then(|lease| recording_resource_lease(lease, representation));
        Box::pin(async move { result })
    }

    fn create_temporary(
        &self,
        scope: ScopeId,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        let result = self
            .record(RecordedHostCall::WorkingResourceCreateTemporary)
            .map(|()| {
                ResourceLease::operation_scoped(
                    scope,
                    WorkingResourceRef::new("recording.temporary-resource")
                        .expect("recording reference is valid"),
                    access,
                    representation,
                )
                .with_issuer(&self.state.resource_lease_issuer)
            })
            .and_then(|lease| recording_resource_lease(lease, representation));
        Box::pin(async move { result })
    }

    fn release(&self, lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        let outcome =
            if lease.cleanup_authority() == swallowtail_runtime::LeaseCleanupAuthority::Consumer {
                self.state.record(RecordedHostCall::WorkingResourceRelease);
                CleanupOutcome::NotApplicable
            } else if let Err(error) = self.check_resource_issuer(&lease) {
                CleanupOutcome::Failed(error.diagnostic().clone())
            } else {
                self.cleanup(RecordedHostCall::WorkingResourceRelease)
            };
        Box::pin(async move { outcome })
    }
}

fn recording_resource_lease(
    lease: ResourceLease,
    representation: ResourceRepresentation,
) -> Result<ResourceLease, RuntimeFailure> {
    if representation == ResourceRepresentation::Filesystem {
        Ok(lease.with_filesystem(
            MaterializedResourceRef::new("/private/recording/workspace")
                .expect("recording filesystem root is valid"),
        ))
    } else {
        Ok(lease)
    }
}

impl AttachmentService for RecordingService {
    fn materialize_file(
        &self,
        scope: ScopeId,
        descriptor: AttachmentDescriptor,
    ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
        let reference = descriptor.reference().clone();
        let result = self
            .record(RecordedHostCall::AttachmentMaterializeFile)
            .map(|()| {
                AttachmentFileLease::operation_scoped(
                    scope,
                    reference,
                    MaterializedFileRef::new("/private/recording/attachment.png")
                        .expect("recording file is valid"),
                )
            });
        Box::pin(async move { result })
    }

    fn release_file(&self, _lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
        let outcome = self.cleanup(RecordedHostCall::AttachmentFileRelease);
        Box::pin(async move { outcome })
    }
}

impl SchemaService for RecordingService {
    fn materialize_file(
        &self,
        scope: ScopeId,
        _document: SchemaDocument,
    ) -> BoxFuture<'static, Result<SchemaFileLease, RuntimeFailure>> {
        let result = self
            .record(RecordedHostCall::SchemaMaterializeFile)
            .map(|()| {
                SchemaFileLease::operation_scoped(
                    scope,
                    MaterializedFileRef::new("/private/recording/schema.json")
                        .expect("recording file is valid"),
                )
            });
        Box::pin(async move { result })
    }

    fn release_file(&self, _lease: SchemaFileLease) -> BoxFuture<'static, CleanupOutcome> {
        let outcome = self.cleanup(RecordedHostCall::SchemaFileRelease);
        Box::pin(async move { outcome })
    }
}

impl DiagnosticObserver for RecordingService {
    fn observe(&self, _diagnostic: &Diagnostic) {
        self.state.record(RecordedHostCall::DiagnosticObserve);
    }

    fn observe_debug(&self, _observation: &DebugObservation) {
        self.state.record(RecordedHostCall::DebugObserve);
    }
}

impl UrlOpenService for RecordingService {
    fn open(
        &self,
        _scope: ScopeId,
        _url: ApprovedUrlRef,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let result = self.record(RecordedHostCall::UrlOpen);
        Box::pin(async move { result })
    }
}

impl LoopbackCallbackService for RecordingService {
    fn bind(
        &self,
        scope: ScopeId,
    ) -> BoxFuture<'static, Result<LoopbackCallbackLease, RuntimeFailure>> {
        let result = self.record(RecordedHostCall::LoopbackBind).map(|()| {
            LoopbackCallbackLease::new(
                scope,
                LoopbackCallbackId::new("recording.loopback").expect("callback id is valid"),
            )
        });
        Box::pin(async move { result })
    }

    fn poll(
        &self,
        lease: &LoopbackCallbackLease,
    ) -> BoxFuture<'static, Result<Option<LoopbackCallbackReceipt>, RuntimeFailure>> {
        let result = self
            .record(RecordedHostCall::LoopbackPoll)
            .map(|()| Some(LoopbackCallbackReceipt::new(lease.callback_id().clone())));
        Box::pin(async move { result })
    }

    fn materialize_credential(
        &self,
        _receipt: &LoopbackCallbackReceipt,
        _audience: &EndpointAudience,
    ) -> Result<CredentialRef, RuntimeFailure> {
        self.record(RecordedHostCall::LoopbackMaterialize)?;
        Ok(CredentialRef::new("recording.sign-in.credential")
            .expect("recording credential is valid"))
    }

    fn release(&self, _lease: LoopbackCallbackLease) -> BoxFuture<'static, CleanupOutcome> {
        let outcome = self.cleanup(RecordedHostCall::LoopbackRelease);
        Box::pin(async move { outcome })
    }
}

impl DeviceCodeDisplayService for RecordingService {
    fn display(
        &self,
        _scope: ScopeId,
        _prompt: DeviceCodePrompt,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let result = self.record(RecordedHostCall::DeviceCodeDisplay);
        Box::pin(async move { result })
    }

    fn poll_authorization(
        &self,
        _scope: &ScopeId,
    ) -> BoxFuture<'static, Result<Option<DeviceAuthorizationReceipt>, RuntimeFailure>> {
        let result = self.record(RecordedHostCall::DevicePoll).map(|()| {
            Some(DeviceAuthorizationReceipt::new(
                DeviceAuthorizationId::new("recording.device").expect("authorization id is valid"),
            ))
        });
        Box::pin(async move { result })
    }

    fn materialize_credential(
        &self,
        _receipt: &DeviceAuthorizationReceipt,
        _audience: &EndpointAudience,
    ) -> Result<CredentialRef, RuntimeFailure> {
        self.record(RecordedHostCall::DeviceMaterialize)?;
        Ok(CredentialRef::new("recording.sign-in.credential")
            .expect("recording credential is valid"))
    }
}

/// Complete in-memory host service registry that records every interaction.
pub struct RecordingHostServices {
    state: Arc<RecordingState>,
    outcome: RecordingOutcome,
    clock: Arc<FakeClock>,
    authorized_endpoint: String,
    sign_in_ports: bool,
    services: HostServices,
}

impl RecordingHostServices {
    /// Creates recording services under the canonical fixture host identity.
    #[must_use]
    pub fn new(outcome: RecordingOutcome) -> Self {
        Self::for_host(
            ExecutionHostId::new("fixture.host.local").expect("fixture host id is valid"),
            outcome,
        )
    }

    /// Creates recording services under an explicit execution host identity.
    #[must_use]
    pub fn for_host(execution_host_id: ExecutionHostId, outcome: RecordingOutcome) -> Self {
        let state = Arc::new(RecordingState::default());
        let clock = Arc::new(FakeClock::at(17));
        let authorized_endpoint = "https://recording.invalid/v1".to_owned();
        let services = build_recording_services(
            execution_host_id,
            Arc::clone(&state),
            outcome.clone(),
            Arc::clone(&clock),
            authorized_endpoint.clone(),
            false,
        );
        Self {
            state,
            outcome,
            clock,
            authorized_endpoint,
            sign_in_ports: false,
            services,
        }
    }

    /// Replaces the recording host clock with an explicit [`FakeClock`].
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<FakeClock>) -> Self {
        self.clock = clock;
        self.rebuild_services();
        self
    }

    /// Sets the endpoint value returned by [`NetworkPolicyService::authorize`].
    #[must_use]
    pub fn with_authorized_endpoint(mut self, endpoint: AuthorizedEndpoint) -> Self {
        self.authorized_endpoint = endpoint.as_driver_value().to_owned();
        self.rebuild_services();
        self
    }

    /// Registers interactive sign-in ports. Registration does not start sign-in.
    #[must_use]
    pub fn with_sign_in_ports(mut self) -> Self {
        self.sign_in_ports = true;
        self.rebuild_services();
        self
    }

    fn rebuild_services(&mut self) {
        let host_id = self.services.execution_host_id().clone();
        self.services = build_recording_services(
            host_id,
            Arc::clone(&self.state),
            self.outcome.clone(),
            Arc::clone(&self.clock),
            self.authorized_endpoint.clone(),
            self.sign_in_ports,
        );
    }

    /// Returns the recording host clock.
    #[must_use]
    pub const fn clock(&self) -> &Arc<FakeClock> {
        &self.clock
    }

    /// Advances the recording host clock by an exact number of ticks.
    pub fn advance_time(&self, ticks: u64) {
        self.clock.advance(ticks);
    }

    /// Returns the provider-neutral host service registry.
    #[must_use]
    pub const fn services(&self) -> &HostServices {
        &self.services
    }

    /// Returns an ordered snapshot of all recorded calls.
    #[must_use]
    pub fn calls(&self) -> Vec<RecordedHostCall> {
        self.state.calls()
    }

    pub(crate) fn process_io_calls(&self) -> Vec<RecordedProcessIoCall> {
        self.state.process_io_calls()
    }

    /// Counts occurrences of one host-service interaction.
    #[must_use]
    pub fn count(&self, call: RecordedHostCall) -> usize {
        self.calls().iter().filter(|seen| **seen == call).count()
    }
}

fn build_recording_services(
    execution_host_id: ExecutionHostId,
    state: Arc<RecordingState>,
    outcome: RecordingOutcome,
    clock: Arc<FakeClock>,
    authorized_endpoint: String,
    sign_in_ports: bool,
) -> HostServices {
    let service = Arc::new(RecordingService {
        state,
        outcome,
        clock,
        authorized_endpoint,
    });
    let mut services = HostServices::new(execution_host_id)
        .with_task(service.clone())
        .with_blocking_work(service.clone())
        .with_time(service.clone())
        .with_process(service.clone())
        .with_network(service.clone())
        .with_credential(service.clone())
        .with_working_resource(service.clone())
        .with_working_resource_io(service.clone())
        .with_attachment(service.clone())
        .with_schema(service.clone())
        .with_diagnostic_observer(service.clone());
    if sign_in_ports {
        services = services
            .with_url_open(service.clone())
            .with_loopback_callback(service.clone())
            .with_device_code_display(service);
    }
    services
}

impl Default for RecordingHostServices {
    fn default() -> Self {
        Self::new(RecordingOutcome::Succeed)
    }
}

/// Resolves a fixture future that is required to be immediately ready.
pub fn poll_immediate<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let mut context = Context::from_waker(Waker::noop());
    match Pin::as_mut(&mut future).poll(&mut context) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("recording fixture future was not immediately ready"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RecordedHostCall, RecordedProcessIoCall, RecordingHostServices, RecordingOutcome,
        RecordingProcessHandle, RecordingService, RecordingState, poll_immediate,
    };
    use std::sync::Arc;
    use swallowtail_core::{HostServiceKind, SafeDiagnostic};
    use swallowtail_runtime::{
        ExecutableRef, ProcessHandle, ProcessInputChunk, ProcessRequest, ScopeId,
    };

    #[test]
    fn sign_in_ports_are_opt_in_and_registration_records_no_calls() {
        let default_host = RecordingHostServices::default();
        assert!(
            !default_host
                .services()
                .available_kinds()
                .contains(&HostServiceKind::UrlOpen)
        );

        let recording = RecordingHostServices::default().with_sign_in_ports();
        assert!(
            recording
                .services()
                .available_kinds()
                .contains(&HostServiceKind::UrlOpen)
        );
        assert!(
            recording
                .services()
                .available_kinds()
                .contains(&HostServiceKind::LoopbackCallback)
        );
        assert!(
            recording
                .services()
                .available_kinds()
                .contains(&HostServiceKind::DeviceCodeDisplay)
        );
        assert_eq!(recording.count(RecordedHostCall::UrlOpen), 0);
        assert_eq!(recording.count(RecordedHostCall::LoopbackBind), 0);
        assert_eq!(recording.count(RecordedHostCall::DeviceCodeDisplay), 0);
    }

    #[test]
    fn recording_process_io_records_calls_and_honors_fail_outcome() {
        let recording = RecordingHostServices::default();
        let process = poll_immediate(
            recording
                .services()
                .process()
                .expect("process service is registered")
                .start(
                    ScopeId::new("io-ok").expect("scope is valid"),
                    ProcessRequest::new(
                        ExecutableRef::new("fixture-executable").expect("reference is valid"),
                    ),
                ),
        )
        .expect("process start succeeds");
        poll_immediate(process.write_stdin(ProcessInputChunk::new(b"x".to_vec())))
            .expect("write_stdin succeeds");
        poll_immediate(process.close_stdin()).expect("close_stdin succeeds");
        assert!(
            poll_immediate(process.read_output())
                .expect("read_output succeeds")
                .is_none()
        );
        assert_eq!(
            recording.process_io_calls(),
            [
                RecordedProcessIoCall::WriteStdin,
                RecordedProcessIoCall::CloseStdin,
                RecordedProcessIoCall::ReadOutput,
            ]
        );

        let state = Arc::new(RecordingState::default());
        let clock = Arc::new(crate::registered_tool_fixture::FakeClock::at(17));
        let handle = RecordingProcessHandle(RecordingService {
            state: Arc::clone(&state),
            outcome: RecordingOutcome::Fail(SafeDiagnostic::new(
                "fixture.process_io_failed",
                "Process IO rejected",
            )),
            clock,
            authorized_endpoint: "https://recording.invalid/v1".to_owned(),
        });

        let write_err = poll_immediate(handle.write_stdin(ProcessInputChunk::new(b"x".to_vec())))
            .expect_err("write_stdin honors Fail");
        assert_eq!(write_err.diagnostic().code(), "fixture.process_io_failed");

        let close_err = poll_immediate(handle.close_stdin()).expect_err("close_stdin honors Fail");
        assert_eq!(close_err.diagnostic().code(), "fixture.process_io_failed");

        let read_err = poll_immediate(handle.read_output()).expect_err("read_output honors Fail");
        assert_eq!(read_err.diagnostic().code(), "fixture.process_io_failed");

        assert_eq!(
            state.process_io_calls(),
            [
                RecordedProcessIoCall::WriteStdin,
                RecordedProcessIoCall::CloseStdin,
                RecordedProcessIoCall::ReadOutput,
            ]
        );
    }

    #[test]
    fn recording_spawn_runs_task_on_join_and_honors_clock_and_endpoint_overrides() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use swallowtail_core::EndpointAudience;
        use swallowtail_runtime::{AuthorizedEndpoint, EndpointRef, MonotonicInstant};

        let clock = Arc::new(crate::FakeClock::at(99));
        let endpoint = AuthorizedEndpoint::new("https://custom.fixture.example/v1")
            .expect("custom endpoint is valid");
        let recording = RecordingHostServices::default()
            .with_clock(Arc::clone(&clock))
            .with_authorized_endpoint(endpoint);
        let ran = Arc::new(AtomicBool::new(false));
        let task_ran = Arc::clone(&ran);
        let task = recording
            .services()
            .task()
            .expect("task service is registered")
            .spawn(
                ScopeId::new("run-task").expect("scope is valid"),
                Box::pin(async move {
                    task_ran.store(true, Ordering::SeqCst);
                }),
            )
            .expect("spawn succeeds");
        poll_immediate(task.join()).expect("join succeeds");
        assert!(ran.load(Ordering::SeqCst));

        assert_eq!(
            recording.services().time().expect("time registered").now(),
            MonotonicInstant::from_ticks(99)
        );
        clock.advance(5);
        assert_eq!(
            recording.services().time().expect("time registered").now(),
            MonotonicInstant::from_ticks(104)
        );

        let grant = poll_immediate(
            recording
                .services()
                .network()
                .expect("network registered")
                .authorize(
                    ScopeId::new("net-scope").expect("scope is valid"),
                    EndpointRef::new("custom-endpoint").expect("endpoint ref is valid"),
                    EndpointAudience::new("custom.fixture.example").expect("audience is valid"),
                ),
        )
        .expect("authorize succeeds");
        assert_eq!(
            grant.authorized().as_driver_value(),
            "https://custom.fixture.example/v1"
        );
    }

    #[test]
    fn recording_spawn_offloads_pending_task_to_worker_thread_and_awaits_join() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use swallowtail_runtime::OneShotSignal;

        let recording = RecordingHostServices::default();
        let gate = OneShotSignal::new();
        let started = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));

        let task_gate = Arc::clone(&gate);
        let task_started = Arc::clone(&started);
        let task_completed = Arc::clone(&completed);
        let task = recording
            .services()
            .task()
            .expect("task service is registered")
            .spawn(
                ScopeId::new("offload-pending-task").expect("scope is valid"),
                Box::pin(async move {
                    task_started.store(true, Ordering::SeqCst);
                    task_gate.future().await;
                    task_completed.store(true, Ordering::SeqCst);
                }),
            )
            .expect("spawn succeeds");

        assert!(
            started.load(Ordering::SeqCst),
            "first poll runs synchronously before offloading"
        );
        assert!(
            !completed.load(Ordering::SeqCst),
            "pending task must remain parked until signalled"
        );

        gate.trigger();
        crate::block_on_fixture(task.join()).expect("offloaded worker task joins cleanly");
        assert!(
            completed.load(Ordering::SeqCst),
            "join must await completion of the offloaded worker thread"
        );
    }
}
