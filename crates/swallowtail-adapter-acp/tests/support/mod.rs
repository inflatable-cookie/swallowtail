use super::{AcpDriver, AcpHarness};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use swallowtail_core::{
    AccessProfileId, AccessRequirement, AccessStatus, Capability, CapabilityConstraint,
    CapabilityProfile, CapabilityRequirement, ConfiguredInstanceId, CredentialState, DriverRole,
    EndpointAuthorization, EntitlementState, ExecutionHostId, ExecutionLayer,
    HarnessConfigurationPosture, HarnessIsolation, InstanceOwnership, InstancePolicyId,
    InstanceRevision, InstanceTargetRef, OperationRequirements, OperationShape, PreflightContext,
    PreflightPlan, ProtocolFacadeId, ResourceAccess, ResourceRepresentation, RuntimeReadiness,
    SessionAccessPolicy, SessionProviderStatePolicy, preflight,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, Deadline, HostServices, InteractiveSessionHandle, MonotonicInstant,
    ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream,
    ProcessRequest, ProcessService, ResourceLease, RuntimeFailure, ScopeId, SessionCleanupRequest,
    WorkingResourceRef, WorkingResourceService,
};
use swallowtail_testkit::{FakeClock, FakeCredentialService, FakeTaskService};

pub(super) mod discovery;

include!("agent.rs");

#[derive(Clone)]
pub(super) struct FixtureHost {
    agent: Arc<SharedAgent>,
    process: Arc<Mutex<Option<ObservedProcess>>>,
    releases: Arc<AtomicUsize>,
    credentials: Arc<FakeCredentialService>,
    tasks: Arc<FakeTaskService>,
    resource_access: Arc<Mutex<Option<ResourceAccess>>>,
    lease_scope_override: Arc<Mutex<Option<ScopeId>>>,
}

impl FixtureHost {
    pub(super) fn new(harness: &'static AcpHarness, scenario: Scenario) -> Self {
        Self::with_version(
            harness,
            scenario,
            harness
                .latest_qualified_release()
                .expect("fixture harness has a qualified release"),
        )
    }

    pub(super) fn with_version(
        harness: &'static AcpHarness,
        scenario: Scenario,
        version: &str,
    ) -> Self {
        Self {
            agent: Arc::new(SharedAgent {
                state: Mutex::new(AgentState::default()),
                changed: Condvar::new(),
                harness,
                scenario,
                version: version.to_owned(),
            }),
            process: Arc::new(Mutex::new(None)),
            releases: Arc::new(AtomicUsize::new(0)),
            credentials: Arc::new(FakeCredentialService::delegated()),
            tasks: Arc::new(FakeTaskService::threaded()),
            resource_access: Arc::new(Mutex::new(None)),
            lease_scope_override: Arc::new(Mutex::new(None)),
        }
    }

    pub(super) fn services(&self, host: ExecutionHostId) -> HostServices {
        HostServices::new(host)
            .with_time(Arc::new(FakeClock::default()))
            .with_task(self.tasks.clone())
            .with_process(Arc::new(self.clone()))
            .with_credential(self.credentials.clone())
            .with_working_resource(Arc::new(self.clone()))
    }

    pub(super) fn observed_process(&self) -> ObservedProcess {
        self.process
            .lock()
            .expect("fixture process lock poisoned")
            .clone()
            .expect("process was observed")
    }

    pub(super) fn process_started(&self) -> bool {
        self.process
            .lock()
            .expect("fixture process lock poisoned")
            .is_some()
    }

    pub(super) fn releases(&self) -> usize {
        self.releases.load(Ordering::SeqCst)
    }

    pub(super) fn credential_acquires(&self) -> usize {
        self.credentials.acquire_count()
    }

    pub(super) fn credential_releases(&self) -> usize {
        self.credentials.release_count()
    }

    pub(super) fn joins(&self) -> usize {
        self.tasks.joined_count()
    }

    pub(super) fn process_waits(&self) -> usize {
        self.agent.state.lock().expect("fixture agent").waits
    }

    pub(super) fn hold_process_wait(&self) {
        self.agent.state.lock().expect("fixture agent").hold_wait = true;
    }

    pub(super) fn release_process_wait(&self) {
        let mut state = self.agent.state.lock().expect("fixture agent");
        state.hold_wait = false;
        self.agent.changed.notify_all();
    }

    pub(super) fn wait_entered(&self) -> bool {
        self.agent.state.lock().expect("fixture agent").wait_entered
    }

    pub(super) fn inject_session_update(&self, update: Value) {
        let mut state = self
            .agent
            .state
            .lock()
            .expect("fixture agent lock poisoned");
        SharedAgent::enqueue(
            &mut state,
            json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": "opaque-fixture-session",
                    "update": update
                }
            }),
        );
        self.agent.changed.notify_all();
    }

    /// Mints resolved leases under `scope` instead of the operation scope the
    /// driver asked for, as a host that confuses two operations would.
    pub(super) fn override_resource_lease_scope(&self, scope: ScopeId) {
        *self
            .lease_scope_override
            .lock()
            .expect("fixture lease scope") = Some(scope);
    }

    pub(super) fn resource_access(&self) -> Option<ResourceAccess> {
        *self
            .resource_access
            .lock()
            .expect("fixture working resource")
    }

    pub(super) fn writes(&self) -> Vec<Value> {
        self.agent
            .state
            .lock()
            .expect("fixture agent lock poisoned")
            .writes
            .clone()
    }
}

pub(super) fn close_session(
    session: Box<dyn InteractiveSessionHandle>,
    services: HostServices,
) -> BoxFuture<'static, CleanupOutcome> {
    session.close(
        SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(10_000))),
        services,
    )
}

impl ProcessService for FixtureHost {
    fn start(
        &self,
        _scope: ScopeId,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        *self.process.lock().expect("fixture process lock poisoned") = Some(ObservedProcess {
            arguments: request.arguments().map(str::to_owned).collect(),
            executable: request.executable().clone(),
            environment: request.environment().cloned().collect(),
            working_resource: request.working_resource().cloned(),
        });
        let handle =
            Box::new(FixtureProcessHandle(Arc::clone(&self.agent))) as Box<dyn ProcessHandle>;
        Box::pin(async move { Ok(handle) })
    }
}

impl WorkingResourceService for FixtureHost {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        *self
            .resource_access
            .lock()
            .expect("fixture working resource") = Some(access);
        let scope = self
            .lease_scope_override
            .lock()
            .expect("fixture lease scope")
            .take()
            .unwrap_or(scope);
        let lease = ResourceLease::consumer_owned(scope, reference, access, representation)
            .with_filesystem(
                swallowtail_runtime::MaterializedResourceRef::new("/private/fixture")
                    .expect("fixture path is valid"),
            );
        Box::pin(async move { Ok(lease) })
    }

    fn create_temporary(
        &self,
        _scope: ScopeId,
        _access: ResourceAccess,
        _representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        Box::pin(async { Err(fixture_failure()) })
    }

    fn release(&self, _lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        self.releases.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { CleanupOutcome::NotApplicable })
    }
}

include!("selection.rs");

fn fixture_failure() -> RuntimeFailure {
    RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
        "fixture.acp.failed",
        "ACP fixture failed",
    ))
}
