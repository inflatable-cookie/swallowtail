//! Runnable in-memory fake host services for adapter tests.
//!
//! Built on [`FakeClock`] and [`OneShotSignal`] so adapter tests can run real
//! async tasks, blocking work, credentials, network grants, and scripted
//! processes without duplicating `TimeService`, `ScopedTaskService`,
//! `CredentialService`, or `NetworkPolicyService` stubs.

use crate::{FakeClock, ScriptedProcessService};
use std::any::Any;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, JoinHandle, Thread};
use swallowtail_core::{EndpointAudience, ExecutionHostId, SafeDiagnostic};
use swallowtail_runtime::{
    AuthorizedEndpoint, BlockingJob, BlockingWorkService, BoxFuture, CleanupOutcome,
    CredentialLease, CredentialRef, CredentialService, DelegatedCredential, EndpointRef,
    HostServices, JoinedTask, NetworkGrant, NetworkPolicyService, OneShotSignal, RuntimeFailure,
    ScopeId, ScopedTaskService, SecretLease, TaskReapReservation, TaskRelinquishOutcome,
};

mod task_reaper;

use task_reaper::{ReapWork, TaskReaper, TaskReapers, task_failure};

struct ThreadWake(Thread);

impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// Blocks the current thread on a single future using standard thread parking.
pub fn block_on_fixture<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => thread::park(),
        }
    }
}

enum TaskMode {
    Threaded,
    Inline,
    Failing(RuntimeFailure),
    FailAfter {
        remaining: AtomicUsize,
        error: RuntimeFailure,
    },
}

struct FakeReapReservation {
    reaper: TaskReaper,
    reapers: Arc<TaskReapers>,
    host_id: ExecutionHostId,
    scope: ScopeId,
}

impl std::fmt::Debug for FakeReapReservation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FakeReapReservation")
            .finish_non_exhaustive()
    }
}

impl TaskReapReservation for FakeReapReservation {
    fn into_any(self: Box<Self>) -> Box<dyn Any + Send> {
        self
    }
}

struct ThreadedTaskState {
    finished: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

struct WorkerCompletion {
    state: Arc<ThreadedTaskState>,
    _release: ReleaseUnusedReaper,
}

struct ReleaseUnusedReaper(Option<TaskReaper>);

impl Drop for ReleaseUnusedReaper {
    fn drop(&mut self) {
        if let Some(reaper) = &self.0 {
            reaper.release();
        }
    }
}

impl Drop for WorkerCompletion {
    fn drop(&mut self) {
        self.state.finished.store(true, Ordering::SeqCst);
        let waker = self
            .state
            .waker
            .lock()
            .expect("task waker lock poisoned")
            .take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

struct ThreadedJoinedTask {
    handle: Option<JoinHandle<()>>,
    state: Arc<ThreadedTaskState>,
    host_id: ExecutionHostId,
    scope: ScopeId,
    reaper: Option<TaskReaper>,
    join_on_drop: bool,
    reapers: Arc<TaskReapers>,
    joined_count: Arc<AtomicUsize>,
}

impl JoinedTask for ThreadedJoinedTask {
    fn join(mut self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let worker = self.handle.take().expect("joined task owns a worker");
        let completion = ReapWork::observe(worker, self.reaper.as_ref(), &self.reapers);
        let joined_count = Arc::clone(&self.joined_count);
        Box::pin(async move {
            completion.await.map_err(|_| {
                task_failure(
                    "swallowtail.testkit.task_join_unavailable",
                    "FakeTaskService task reaper stopped before reporting its result",
                )
            })??;
            joined_count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }

    fn is_finished(&self) -> bool {
        self.state.finished.load(Ordering::SeqCst)
    }

    fn register_waker(&self, waker: &Waker) {
        {
            let mut slot = self.state.waker.lock().expect("task waker lock poisoned");
            if !self.is_finished() {
                *slot = Some(waker.clone());
                return;
            }
        }
        waker.wake_by_ref();
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

impl ThreadedJoinedTask {
    fn relinquish(
        &mut self,
        service: &FakeTaskService,
        scope: &ScopeId,
    ) -> Result<(), RuntimeFailure> {
        let reaper = self.reaper.as_ref().ok_or_else(|| {
            task_failure(
                "swallowtail.task.relinquish_unsupported",
                "Task was not started under a FakeTaskService reap reservation",
            )
        })?;
        if !Arc::ptr_eq(&self.reapers, &service.reapers)
            || self.host_id != service.host_id
            || &self.scope != scope
        {
            return Err(task_failure(
                "swallowtail.task.relinquish_scope_mismatch",
                "Task lifecycle, host or scope did not match the reap reservation",
            ));
        }
        if self.is_finished() {
            return Err(finished_task());
        }
        let worker = self.handle.take().expect("reserved task owns a worker");
        if let Err(work) = reaper.accept(ReapWork::relinquished(worker)) {
            self.handle = Some(work.worker);
            return Err(finished_task());
        }
        Ok(())
    }
}

fn finished_task() -> RuntimeFailure {
    task_failure(
        "swallowtail.task.relinquish_finished",
        "Finished FakeTaskService tasks must use ordinary join",
    )
}

impl Drop for ThreadedJoinedTask {
    fn drop(&mut self) {
        if (self.join_on_drop || self.reaper.is_some())
            && let Some(handle) = self.handle.take()
        {
            let _ = handle.join();
        }
    }
}

struct InlineJoinedTask {
    task: Option<BoxFuture<'static, ()>>,
    joined_count: Arc<AtomicUsize>,
}

impl JoinedTask for InlineJoinedTask {
    fn join(mut self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let task = self.task.take();
        let joined_count = Arc::clone(&self.joined_count);
        Box::pin(async move {
            if let Some(task) = task {
                task.await;
            }
            joined_count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

/// Runnable [`ScopedTaskService`] supporting threaded, inline, and failing modes
/// as well as reap-reservation handoff.
pub struct FakeTaskService {
    mode: TaskMode,
    host_id: ExecutionHostId,
    join_on_drop: bool,
    spawn_count: AtomicUsize,
    joined_count: Arc<AtomicUsize>,
    relinquished_count: AtomicUsize,
    reapers: Arc<TaskReapers>,
}

impl Default for FakeTaskService {
    fn default() -> Self {
        Self::threaded()
    }
}

impl FakeTaskService {
    /// Creates a task service that runs each spawned future on an OS thread.
    #[must_use]
    pub fn threaded() -> Self {
        Self::with_mode(TaskMode::Threaded)
    }

    /// Creates a task service that runs each spawned future inline when joined.
    #[must_use]
    pub fn inline() -> Self {
        Self::with_mode(TaskMode::Inline)
    }

    /// Creates a task service that rejects every spawn with `error`.
    #[must_use]
    pub fn failing(error: RuntimeFailure) -> Self {
        Self::with_mode(TaskMode::Failing(error))
    }

    /// Creates a threaded task service that succeeds for `allowed` spawns and
    /// fails every subsequent spawn with `error`.
    #[must_use]
    pub fn fail_after(allowed: usize, error: RuntimeFailure) -> Self {
        Self::with_mode(TaskMode::FailAfter {
            remaining: AtomicUsize::new(allowed),
            error,
        })
    }

    fn with_mode(mode: TaskMode) -> Self {
        Self {
            mode,
            host_id: ExecutionHostId::new("fixture.host.local").expect("fixture host id is valid"),
            join_on_drop: false,
            spawn_count: AtomicUsize::new(0),
            joined_count: Arc::new(AtomicUsize::new(0)),
            relinquished_count: AtomicUsize::new(0),
            reapers: Arc::new(TaskReapers::default()),
        }
    }

    /// Makes unreserved threaded handles join on drop, as reserved handles do.
    #[must_use]
    pub const fn with_join_on_drop(mut self) -> Self {
        self.join_on_drop = true;
        self
    }

    /// Binds reap reservations and relinquish checks to `host_id`.
    #[must_use]
    pub fn with_execution_host(mut self, host_id: ExecutionHostId) -> Self {
        self.host_id = host_id;
        self
    }

    /// Returns the number of [`ScopedTaskService::spawn`] / `spawn_reapable` calls.
    #[must_use]
    pub fn spawn_count(&self) -> usize {
        self.spawn_count.load(Ordering::SeqCst)
    }

    /// Returns the number of tasks completed through [`JoinedTask::join`].
    #[must_use]
    pub fn joined_count(&self) -> usize {
        self.joined_count.load(Ordering::SeqCst)
    }

    /// Returns the number of unfinished tasks handed back through [`ScopedTaskService::relinquish`].
    #[must_use]
    pub fn relinquished_count(&self) -> usize {
        self.relinquished_count.load(Ordering::SeqCst)
    }

    /// Waits for issued reservations to settle and joins their host-owned reapers.
    ///
    /// Call after operation work, outside the task tree. Unused reservations must
    /// be dropped and live reserved tasks must be able to finish.
    pub fn reap_wait_all(&self) {
        self.reapers.join_all();
    }

    fn spawn_threaded(
        &self,
        scope: ScopeId,
        task: BoxFuture<'static, ()>,
        reaper: Option<TaskReaper>,
    ) -> Box<dyn JoinedTask> {
        let state = Arc::new(ThreadedTaskState {
            finished: AtomicBool::new(false),
            waker: Mutex::new(None),
        });
        let completion = WorkerCompletion {
            state: Arc::clone(&state),
            _release: ReleaseUnusedReaper(reaper.clone()),
        };
        let handle = thread::spawn(move || {
            let _completion = completion;
            block_on_fixture(task);
        });
        Box::new(ThreadedJoinedTask {
            handle: Some(handle),
            state,
            host_id: self.host_id.clone(),
            scope,
            reaper,
            join_on_drop: self.join_on_drop,
            reapers: Arc::clone(&self.reapers),
            joined_count: Arc::clone(&self.joined_count),
        })
    }

    fn admit_spawn(&self) -> Result<bool, RuntimeFailure> {
        self.spawn_count.fetch_add(1, Ordering::SeqCst);
        match &self.mode {
            TaskMode::Threaded => Ok(true),
            TaskMode::Inline => Ok(false),
            TaskMode::Failing(error) => Err(error.clone()),
            TaskMode::FailAfter { remaining, error } => {
                let mut current = remaining.load(Ordering::SeqCst);
                loop {
                    if current == 0 {
                        return Err(error.clone());
                    }
                    match remaining.compare_exchange_weak(
                        current,
                        current - 1,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    ) {
                        Ok(_) => return Ok(true),
                        Err(next) => current = next,
                    }
                }
            }
        }
    }
}

impl ScopedTaskService for FakeTaskService {
    fn spawn(
        &self,
        scope: ScopeId,
        task: BoxFuture<'static, ()>,
    ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
        let threaded = self.admit_spawn()?;
        if threaded {
            Ok(self.spawn_threaded(scope, task, None))
        } else {
            Ok(Box::new(InlineJoinedTask {
                task: Some(task),
                joined_count: Arc::clone(&self.joined_count),
            }))
        }
    }

    fn reserve_reap(&self, scope: ScopeId) -> Result<Box<dyn TaskReapReservation>, RuntimeFailure> {
        match &self.mode {
            TaskMode::Failing(error) => Err(error.clone()),
            TaskMode::Inline => Err(RuntimeFailure::new(SafeDiagnostic::new(
                "swallowtail.task.reap_reservation_unsupported",
                "Inline FakeTaskService does not support autonomous reaping",
            ))),
            TaskMode::Threaded | TaskMode::FailAfter { .. } => Ok(Box::new(FakeReapReservation {
                reaper: self.reapers.reserve()?,
                reapers: Arc::clone(&self.reapers),
                host_id: self.host_id.clone(),
                scope,
            })),
        }
    }

    fn spawn_reapable(
        &self,
        reservation: Box<dyn TaskReapReservation>,
        task: BoxFuture<'static, ()>,
    ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
        let Ok(reservation) = reservation.into_any().downcast::<FakeReapReservation>() else {
            return Err(RuntimeFailure::new(SafeDiagnostic::new(
                "swallowtail.task.reap_reservation_foreign",
                "Reservation did not belong to this FakeTaskService",
            )));
        };
        if !Arc::ptr_eq(&reservation.reapers, &self.reapers) || reservation.host_id != self.host_id
        {
            return Err(RuntimeFailure::new(SafeDiagnostic::new(
                "swallowtail.task.reap_reservation_foreign",
                "Reservation did not match this FakeTaskService host",
            )));
        }
        let threaded = self.admit_spawn()?;
        if threaded {
            Ok(self.spawn_threaded(reservation.scope, task, Some(reservation.reaper)))
        } else {
            Err(RuntimeFailure::new(SafeDiagnostic::new(
                "swallowtail.task.reap_reservation_unsupported",
                "Inline FakeTaskService does not support reapable tasks",
            )))
        }
    }

    fn relinquish(
        &self,
        scope: &ScopeId,
        task: &mut Option<Box<dyn JoinedTask>>,
    ) -> Result<TaskRelinquishOutcome, RuntimeFailure> {
        let Some(handle) = task.as_mut() else {
            return Err(RuntimeFailure::new(SafeDiagnostic::new(
                "swallowtail.task.relinquish_empty",
                "No task was present to relinquish",
            )));
        };
        let handle = handle
            .as_any_mut()
            .and_then(|handle| handle.downcast_mut::<ThreadedJoinedTask>())
            .ok_or_else(|| {
                task_failure(
                    "swallowtail.task.relinquish_unsupported",
                    "FakeTaskService cannot take custody of a foreign task",
                )
            })?;
        handle.relinquish(self, scope)?;
        *task = None;
        self.relinquished_count.fetch_add(1, Ordering::SeqCst);
        Ok(TaskRelinquishOutcome::AcceptedForReap)
    }
}

enum CredentialMode {
    Delegated,
    Secret(Vec<u8>),
    Failing(RuntimeFailure),
    Pending,
}

/// Configurable [`CredentialService`] that tracks lease acquisition and release.
pub struct FakeCredentialService {
    mode: CredentialMode,
    audience_override: Option<EndpointAudience>,
    release_outcome: CleanupOutcome,
    acquire_gate: Option<Arc<OneShotSignal>>,
    acquired: Arc<AtomicUsize>,
    released: Arc<AtomicUsize>,
}

impl Default for FakeCredentialService {
    fn default() -> Self {
        Self::delegated()
    }
}

impl FakeCredentialService {
    /// Issues [`CredentialLease::Delegated`] for every acquisition.
    #[must_use]
    pub fn delegated() -> Self {
        Self::with_mode(CredentialMode::Delegated)
    }

    /// Issues [`CredentialLease::Secret`] containing `bytes` for every acquisition.
    #[must_use]
    pub fn secret(bytes: impl Into<Vec<u8>>) -> Self {
        Self::with_mode(CredentialMode::Secret(bytes.into()))
    }

    /// Fails every [`CredentialService::acquire`] call with `error`.
    #[must_use]
    pub fn failing(error: RuntimeFailure) -> Self {
        Self::with_mode(CredentialMode::Failing(error))
    }

    /// Leaves every [`CredentialService::acquire`] call pending forever.
    #[must_use]
    pub fn pending() -> Self {
        Self::with_mode(CredentialMode::Pending)
    }

    fn with_mode(mode: CredentialMode) -> Self {
        Self {
            mode,
            audience_override: None,
            release_outcome: CleanupOutcome::Clean,
            acquire_gate: None,
            acquired: Arc::new(AtomicUsize::new(0)),
            released: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Overrides the audience placed on returned leases (useful for mismatch tests).
    #[must_use]
    pub fn with_audience_override(mut self, audience: EndpointAudience) -> Self {
        self.audience_override = Some(audience);
        self
    }

    /// Sets the [`CleanupOutcome`] returned by [`CredentialService::release`].
    #[must_use]
    pub fn with_release_outcome(mut self, outcome: CleanupOutcome) -> Self {
        self.release_outcome = outcome;
        self
    }

    /// Delays [`CredentialService::acquire`] completion until `gate` is triggered.
    #[must_use]
    pub fn with_acquire_gate(mut self, gate: Arc<OneShotSignal>) -> Self {
        self.acquire_gate = Some(gate);
        self
    }

    /// Returns how many leases were acquired.
    #[must_use]
    pub fn acquire_count(&self) -> usize {
        self.acquired.load(Ordering::SeqCst)
    }

    /// Returns how many leases were released.
    #[must_use]
    pub fn release_count(&self) -> usize {
        self.released.load(Ordering::SeqCst)
    }

    /// Asserts that exactly `expected` leases were acquired and every one was released.
    ///
    /// # Panics
    ///
    /// Panics if the acquired or released counts differ from `expected`.
    pub fn assert_settled(&self, expected: usize) {
        assert_eq!(self.acquire_count(), expected, "credential acquire count");
        assert_eq!(self.release_count(), expected, "credential release count");
    }
}

impl CredentialService for FakeCredentialService {
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        let audience = self.audience_override.clone().unwrap_or(audience);
        let gate = self.acquire_gate.clone();
        let acquired = Arc::clone(&self.acquired);
        match &self.mode {
            CredentialMode::Pending => Box::pin(std::future::pending()),
            CredentialMode::Failing(error) => {
                let error = error.clone();
                Box::pin(async move {
                    if let Some(gate) = gate {
                        gate.future().await;
                    }
                    Err(error)
                })
            }
            CredentialMode::Delegated => Box::pin(async move {
                if let Some(gate) = gate {
                    gate.future().await;
                }
                acquired.fetch_add(1, Ordering::SeqCst);
                Ok(CredentialLease::Delegated(DelegatedCredential::new(
                    scope, reference, audience,
                )))
            }),
            CredentialMode::Secret(bytes) => {
                let bytes = bytes.clone();
                Box::pin(async move {
                    if let Some(gate) = gate {
                        gate.future().await;
                    }
                    acquired.fetch_add(1, Ordering::SeqCst);
                    Ok(CredentialLease::Secret(SecretLease::new(
                        scope, reference, bytes, audience,
                    )))
                })
            }
        }
    }

    fn release(&self, _lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        self.released.fetch_add(1, Ordering::SeqCst);
        let outcome = self.release_outcome.clone();
        Box::pin(async move { outcome })
    }
}

enum NetworkMode {
    Authorize(String),
    Failing(RuntimeFailure),
    Pending,
}

/// Configurable [`NetworkPolicyService`] with explicit endpoint authorization.
pub struct FakeNetworkService {
    mode: NetworkMode,
    authorize_gate: Option<Arc<OneShotSignal>>,
    authorize_count: Arc<AtomicUsize>,
}

impl FakeNetworkService {
    /// Authorizes every request with `endpoint`.
    #[must_use]
    pub fn authorizing(endpoint: AuthorizedEndpoint) -> Self {
        Self {
            mode: NetworkMode::Authorize(endpoint.as_driver_value().to_owned()),
            authorize_gate: None,
            authorize_count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Fails every [`NetworkPolicyService::authorize`] call with `error`.
    #[must_use]
    pub fn failing(error: RuntimeFailure) -> Self {
        Self {
            mode: NetworkMode::Failing(error),
            authorize_gate: None,
            authorize_count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Leaves every [`NetworkPolicyService::authorize`] call pending forever.
    #[must_use]
    pub fn pending() -> Self {
        Self {
            mode: NetworkMode::Pending,
            authorize_gate: None,
            authorize_count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Delays [`NetworkPolicyService::authorize`] completion until `gate` is triggered.
    #[must_use]
    pub fn with_authorize_gate(mut self, gate: Arc<OneShotSignal>) -> Self {
        self.authorize_gate = Some(gate);
        self
    }

    /// Returns how many times [`NetworkPolicyService::authorize`] was called.
    #[must_use]
    pub fn authorize_count(&self) -> usize {
        self.authorize_count.load(Ordering::SeqCst)
    }
}

impl NetworkPolicyService for FakeNetworkService {
    fn authorize(
        &self,
        scope: ScopeId,
        endpoint: EndpointRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<NetworkGrant, RuntimeFailure>> {
        let gate = self.authorize_gate.clone();
        let count = Arc::clone(&self.authorize_count);
        match &self.mode {
            NetworkMode::Pending => Box::pin(std::future::pending()),
            NetworkMode::Failing(error) => {
                let error = error.clone();
                Box::pin(async move {
                    if let Some(gate) = gate {
                        gate.future().await;
                    }
                    count.fetch_add(1, Ordering::SeqCst);
                    Err(error)
                })
            }
            NetworkMode::Authorize(authorized) => {
                let authorized = authorized.clone();
                Box::pin(async move {
                    if let Some(gate) = gate {
                        gate.future().await;
                    }
                    count.fetch_add(1, Ordering::SeqCst);
                    let authorized =
                        AuthorizedEndpoint::new(authorized).expect("validated authorized endpoint");
                    Ok(NetworkGrant::new(scope, endpoint, audience, authorized))
                })
            }
        }
    }
}

/// Runnable [`BlockingWorkService`] executing blocking jobs either on a worker
/// thread or inline.
pub struct FakeBlockingWorkService {
    threaded: bool,
}

impl Default for FakeBlockingWorkService {
    fn default() -> Self {
        Self::threaded()
    }
}

impl FakeBlockingWorkService {
    /// Runs each blocking job on a dedicated OS thread.
    #[must_use]
    pub const fn threaded() -> Self {
        Self { threaded: true }
    }

    /// Runs each blocking job inline when the returned future is polled.
    #[must_use]
    pub const fn inline() -> Self {
        Self { threaded: false }
    }
}

impl BlockingWorkService for FakeBlockingWorkService {
    fn run(
        &self,
        _scope: ScopeId,
        job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        if !self.threaded {
            return Box::pin(async move { job() });
        }
        let signal = OneShotSignal::new();
        let slot: Arc<Mutex<Option<Result<(), RuntimeFailure>>>> = Arc::new(Mutex::new(None));
        let worker_signal = Arc::clone(&signal);
        let worker_slot = Arc::clone(&slot);
        thread::spawn(move || {
            let result = job();
            *worker_slot
                .lock()
                .expect("blocking work slot lock poisoned") = Some(result);
            worker_signal.trigger();
        });
        Box::pin(async move {
            signal.future().await;
            slot.lock()
                .expect("blocking work slot lock poisoned")
                .take()
                .expect("blocking work produced a result before signaling")
        })
    }
}

/// Runnable in-memory fake host composing deterministic clock, tasks,
/// processes, credentials, network authorization, and blocking work.
pub struct FakeHost {
    host_id: ExecutionHostId,
    clock: Arc<FakeClock>,
    tasks: Arc<FakeTaskService>,
    processes: Arc<ScriptedProcessService>,
    durable_store: Option<Arc<crate::FakeDurableStore>>,
    credentials: Arc<FakeCredentialService>,
    network: Arc<FakeNetworkService>,
    blocking: Arc<FakeBlockingWorkService>,
}

impl Default for FakeHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeHost {
    /// Creates a runnable fake host under the canonical `fixture.host.local` identity.
    #[must_use]
    pub fn new() -> Self {
        Self::for_host(
            ExecutionHostId::new("fixture.host.local").expect("fixture host id is valid"),
        )
    }

    /// Creates a runnable fake host under an explicit execution host identity.
    #[must_use]
    pub fn for_host(host_id: ExecutionHostId) -> Self {
        let tasks = Arc::new(FakeTaskService::threaded().with_execution_host(host_id.clone()));
        Self {
            host_id,
            clock: Arc::new(FakeClock::default()),
            tasks,
            processes: Arc::new(ScriptedProcessService::new()),
            durable_store: None,
            credentials: Arc::new(FakeCredentialService::delegated()),
            network: Arc::new(FakeNetworkService::authorizing(
                AuthorizedEndpoint::new("https://fixture.example/v1")
                    .expect("fixture endpoint is valid"),
            )),
            blocking: Arc::new(FakeBlockingWorkService::threaded()),
        }
    }

    /// Replaces the host clock.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<FakeClock>) -> Self {
        self.clock = clock;
        self
    }

    /// Replaces the task service.
    #[must_use]
    pub fn with_task_service(mut self, tasks: Arc<FakeTaskService>) -> Self {
        self.tasks = tasks;
        self
    }

    /// Replaces the process service.
    #[must_use]
    pub fn with_process_service(mut self, processes: Arc<ScriptedProcessService>) -> Self {
        self.processes = processes;
        self
    }

    /// Opts into durable-store launches without granting deletion authority.
    #[must_use]
    pub fn with_durable_store(mut self, durable_store: Arc<crate::FakeDurableStore>) -> Self {
        self.durable_store = Some(durable_store);
        self
    }

    /// Replaces the credential service.
    #[must_use]
    pub fn with_credential_service(mut self, credentials: Arc<FakeCredentialService>) -> Self {
        self.credentials = credentials;
        self
    }

    /// Replaces the network policy service.
    #[must_use]
    pub fn with_network_service(mut self, network: Arc<FakeNetworkService>) -> Self {
        self.network = network;
        self
    }

    /// Sets the authorized endpoint returned by the default network service.
    #[must_use]
    pub fn with_authorized_endpoint(mut self, endpoint: AuthorizedEndpoint) -> Self {
        self.network = Arc::new(FakeNetworkService::authorizing(endpoint));
        self
    }

    /// Replaces the blocking work service.
    #[must_use]
    pub fn with_blocking_work(mut self, blocking: Arc<FakeBlockingWorkService>) -> Self {
        self.blocking = blocking;
        self
    }

    /// Returns the host's [`FakeClock`].
    #[must_use]
    pub const fn clock(&self) -> &Arc<FakeClock> {
        &self.clock
    }

    /// Advances the host's [`FakeClock`] by `ticks`.
    pub fn advance_time(&self, ticks: u64) {
        self.clock.advance(ticks);
    }

    /// Returns the host's [`FakeTaskService`].
    #[must_use]
    pub const fn tasks(&self) -> &Arc<FakeTaskService> {
        &self.tasks
    }

    /// Returns the host's [`ScriptedProcessService`].
    #[must_use]
    pub const fn processes(&self) -> &Arc<ScriptedProcessService> {
        &self.processes
    }

    /// Returns the host's [`FakeCredentialService`].
    #[must_use]
    pub const fn credentials(&self) -> &Arc<FakeCredentialService> {
        &self.credentials
    }

    /// Returns the host's [`FakeNetworkService`].
    #[must_use]
    pub const fn network(&self) -> &Arc<FakeNetworkService> {
        &self.network
    }

    /// Builds a [`HostServices`] registry wired to every configured fake service.
    #[must_use]
    pub fn services(&self) -> HostServices {
        let services = HostServices::new(self.host_id.clone())
            .with_time(self.clock.clone())
            .with_task(self.tasks.clone())
            .with_process(self.processes.clone())
            .with_credential(self.credentials.clone())
            .with_network(self.network.clone())
            .with_blocking_work(self.blocking.clone());
        match &self.durable_store {
            Some(store) => services.with_durable_store(store.clone()),
            None => services,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FakeBlockingWorkService, FakeCredentialService, FakeHost, FakeNetworkService,
        FakeTaskService, block_on_fixture,
    };
    use crate::{FakeClock, ScriptedProcess, ScriptedProcessService};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use swallowtail_core::{EndpointAudience, SafeDiagnostic};
    use swallowtail_runtime::{
        AuthorizedEndpoint, CredentialLease, CredentialRef, CredentialService, Deadline,
        EndpointRef, ExecutableRef, MonotonicInstant, NetworkPolicyService, OneShotSignal,
        ProcessExit, ProcessInputChunk, ProcessRequest, RuntimeFailure, ScopeId, ScopedTaskService,
        TaskRelinquishOutcome, TimeService,
    };

    #[test]
    fn scripted_process_drives_stdin_callback_output_and_stop_exit() {
        let process = ScriptedProcess::new()
            .with_open_output()
            .with_close_output_on_stop()
            .with_exit_on_request_stop(ProcessExit::new(true, Some(0)))
            .with_on_write_stdin(|bytes, handle| {
                handle.push_stdout(bytes.to_vec());
                Ok(())
            });
        let service = ScriptedProcessService::with_process(process.clone());
        let host = FakeHost::new().with_process_service(Arc::new(service));
        let services = host.services();
        let scope = ScopeId::new("scripted-proc").expect("scope is valid");

        block_on_fixture(async {
            let handle = services
                .process()
                .expect("process registered")
                .start(
                    scope,
                    ProcessRequest::new(ExecutableRef::new("fake-cli").expect("exe")),
                )
                .await
                .expect("start succeeds");
            handle
                .write_stdin(ProcessInputChunk::new(b"hello\n".to_vec()))
                .await
                .expect("write succeeds");
            let chunk = handle
                .read_output()
                .await
                .expect("read succeeds")
                .expect("chunk present");
            assert_eq!(chunk.bytes(), b"hello\n");
            handle.request_stop().await.expect("stop succeeds");
            assert!(handle.read_output().await.expect("eof").is_none());
            let exit = handle.wait().await.expect("wait succeeds");
            assert!(exit.success());
        });

        assert_eq!(process.written_stdin_bytes(), b"hello\n");
        assert_eq!(process.request_stop_calls(), 1);
        assert_eq!(host.processes().start_count(), 1);
    }

    #[test]
    fn fake_host_runs_reapable_tasks_and_tracks_credentials_and_network() {
        let gate = OneShotSignal::new();
        let tasks = Arc::new(FakeTaskService::threaded());
        let credentials = Arc::new(FakeCredentialService::secret(b"top-secret".to_vec()));
        let network = Arc::new(FakeNetworkService::authorizing(
            AuthorizedEndpoint::new("https://api.fixture.example/v1").expect("valid endpoint"),
        ));
        let _host = FakeHost::new()
            .with_clock(Arc::new(FakeClock::at(10)))
            .with_task_service(Arc::clone(&tasks))
            .with_credential_service(Arc::clone(&credentials))
            .with_network_service(Arc::clone(&network))
            .with_blocking_work(Arc::new(FakeBlockingWorkService::threaded()));
        let scope = ScopeId::new("reap-scope").expect("scope");

        let reservation = tasks.reserve_reap(scope.clone()).expect("reserve");
        let task_gate = Arc::clone(&gate);
        let finished = Arc::new(AtomicBool::new(false));
        let task_finished = Arc::clone(&finished);
        let mut handle = Some(
            tasks
                .spawn_reapable(
                    reservation,
                    Box::pin(async move {
                        task_gate.future().await;
                        task_finished.store(true, Ordering::SeqCst);
                    }),
                )
                .expect("spawn_reapable"),
        );
        assert_eq!(
            tasks.relinquish(&scope, &mut handle).expect("relinquish"),
            TaskRelinquishOutcome::AcceptedForReap
        );
        assert!(handle.is_none());
        assert_eq!(tasks.relinquished_count(), 1);
        gate.trigger();
        tasks.reap_wait_all();
        assert!(finished.load(Ordering::SeqCst));

        block_on_fixture(async {
            let audience = EndpointAudience::new("api.fixture.example").expect("audience");
            let grant = network
                .authorize(
                    scope.clone(),
                    EndpointRef::new("ep").expect("ep"),
                    audience.clone(),
                )
                .await
                .expect("authorize");
            assert_eq!(
                grant.authorized().as_driver_value(),
                "https://api.fixture.example/v1"
            );
            let lease = credentials
                .acquire(
                    scope.clone(),
                    CredentialRef::new("cred").expect("cred"),
                    audience,
                )
                .await
                .expect("acquire");
            assert!(matches!(lease, CredentialLease::Secret(_)));
            assert_eq!(
                credentials.release(lease).await,
                swallowtail_runtime::CleanupOutcome::Clean
            );
        });
        credentials.assert_settled(1);
        assert_eq!(network.authorize_count(), 1);

        let immediate = FakeClock::immediate_at(5);
        let obs =
            block_on_fixture(immediate.wait_until(Deadline::at(MonotonicInstant::from_ticks(100))));
        assert_eq!(obs.observed_at(), MonotonicInstant::from_ticks(100));

        let failing_tasks = FakeTaskService::fail_after(
            1,
            RuntimeFailure::new(SafeDiagnostic::new("test.limit", "limit")),
        );
        let first = failing_tasks
            .spawn(scope.clone(), Box::pin(async {}))
            .expect("first succeeds");
        block_on_fixture(first.join()).expect("first joins");
        assert!(failing_tasks.spawn(scope, Box::pin(async {})).is_err());
    }
}
