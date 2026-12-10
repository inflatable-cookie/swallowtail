//! Host-owned cleanup guardians that make termination and release unskippable.
//!
//! A caller's deadline bounds the public future. Dropping that future at
//! expiry must not strand a lease, a process or a pump, so the work that must
//! still happen lives in a host task rather than in the future the caller is
//! waiting on. The task is started under a reap reservation taken *before* the
//! operation acquires anything, which is what makes handing it to its owning
//! host non-fallible while it still runs.
//!
//! `JoinedTask::join` may be a blocking observation: a local host's handle owns
//! its worker thread, so joining or dropping an unfinished handle can park the
//! calling thread. Racing that join against a deadline is therefore no bound at
//! all. Every wait here uses [`JoinedTask::is_finished`] with
//! [`JoinedTask::register_waker`] instead, and calls `join` only once the task
//! reports finished.
//!
//! A task still running when a caller's bound expires is handed back through
//! [`ScopedTaskService::relinquish`], with the exact execution host the
//! operation selected and the exact [`ScopeId`] the task was spawned under.
//! [`TaskRelinquishOutcome::AcceptedForReap`] is ownership-transfer evidence
//! only: it is never reported as a join and never strengthens a cleanup
//! outcome.

#![deny(missing_docs)]

use crate::{
    BoxFuture, DeadlineBound, HostServices, JoinedTask, RuntimeFailure, ScopeId, ScopedTaskService,
    TaskReapReservation, TaskRelinquishOutcome,
};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{ExecutionHostId, SafeDiagnostic};

#[derive(Default)]
struct SignalState {
    triggered: bool,
    last_waiter: u64,
    waiters: BTreeMap<u64, Waker>,
}

/// One-shot cross-task signal, so a guardian can be released early without
/// waiting for a deadline it also watches.
#[derive(Default)]
pub struct OneShotSignal {
    state: Mutex<SignalState>,
}

impl OneShotSignal {
    /// Creates a signal that has not been triggered.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Triggers the signal and wakes every waiter. Triggering again is a no-op.
    pub fn trigger(&self) {
        let waiters = {
            let mut state = self.state.lock_unpoisoned();
            state.triggered = true;
            std::mem::take(&mut state.waiters)
        };
        // Woken outside the lock: a waker may poll its future inline.
        for waiter in waiters.into_values() {
            waiter.wake();
        }
    }

    /// Returns a future that resolves once the signal is triggered.
    ///
    /// Any number of futures may wait on one signal at once.
    #[must_use]
    pub fn future(self: &Arc<Self>) -> SignalFuture {
        SignalFuture {
            signal: Arc::clone(self),
            waiter: None,
        }
    }
}

/// Future that resolves when its [`OneShotSignal`] is triggered.
pub struct SignalFuture {
    signal: Arc<OneShotSignal>,
    /// This future's registration, once it has had to wait.
    waiter: Option<u64>,
}

impl Future for SignalFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let signal = Arc::clone(&self.signal);
        let mut state = signal.state.lock_unpoisoned();
        if state.triggered {
            return Poll::Ready(());
        }
        let waiter = *self.waiter.get_or_insert_with(|| {
            state.last_waiter += 1;
            state.last_waiter
        });
        state.waiters.insert(waiter, context.waker().clone());
        Poll::Pending
    }
}

impl Drop for SignalFuture {
    fn drop(&mut self) {
        if let Some(waiter) = self.waiter {
            self.signal.state.lock_unpoisoned().waiters.remove(&waiter);
        }
    }
}

/// What actually happened to one scoped task, kept distinct on purpose.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskEvidence {
    /// The task finished and was joined. The only join evidence here.
    Joined,
    /// The owning host accepted the unfinished task for its own reaping. Not a
    /// join, and never a stronger cleanup outcome.
    Relinquished,
    /// Neither happened: ordinary join-and-drop ownership stayed in place.
    Unresolved,
}

/// The exact host authority one scoped task was created under.
pub struct TaskOwner<'a> {
    services: &'a HostServices,
    expected_host: &'a ExecutionHostId,
    scope: &'a ScopeId,
}

impl<'a> TaskOwner<'a> {
    /// Names the host and scope an unfinished task may be handed back through.
    #[must_use]
    pub const fn new(
        services: &'a HostServices,
        expected_host: &'a ExecutionHostId,
        scope: &'a ScopeId,
    ) -> Self {
        Self {
            services,
            expected_host,
            scope,
        }
    }

    /// Transfers an unfinished task to its owning host, through the exact
    /// selected host and the exact scope it was spawned under.
    ///
    /// # Errors
    ///
    /// A refusal hands the task back: ownership is unchanged, and ordinary
    /// join-and-drop rules still apply to it.
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub fn transfer(
        &self,
        task: Box<dyn JoinedTask>,
    ) -> Result<TaskRelinquishOutcome, Box<dyn JoinedTask>> {
        let mut held = Some(task);
        if self
            .services
            .require_execution_host(self.expected_host)
            .is_err()
        {
            return Err(held.take().expect("task was not transferred"));
        }
        let Some(service) = self.services.task() else {
            return Err(held.take().expect("task was not transferred"));
        };
        match ScopedTaskService::relinquish(service.as_ref(), self.scope, &mut held) {
            Ok(outcome) => Ok(outcome),
            Err(_) => Err(held.take().expect("a refused transfer returns the task")),
        }
    }
}

type Slot = Arc<Mutex<Option<Box<dyn JoinedTask>>>>;

/// Resolves when the task in the slot reports finished, using only the trait's
/// non-blocking observation. Dropping this future leaves the handle in the
/// slot, so an expired wait never joins by dropping.
struct TaskFinished(Slot);

impl Future for TaskFinished {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let slot = self.0.lock_unpoisoned();
        let Some(task) = slot.as_ref() else {
            return Poll::Ready(());
        };
        if task.is_finished() {
            return Poll::Ready(());
        }
        task.register_waker(context.waker());
        // Registering can race the task's own final notification; the second
        // observation closes that race without sleeping or blocking.
        if task.is_finished() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

/// Hands an unfinished reservation-backed task to its owning host.
///
/// A refusal is not answered by dropping the handle. Under the pre-admitted
/// reservation the host cannot refuse work that is still running, so every
/// reachable refusal means the worker already ended; the ordinary join that
/// follows therefore observes a finished worker and cannot block the caller.
/// Only that join is reported as join evidence.
async fn transfer_or_join(owner: &TaskOwner<'_>, task: Box<dyn JoinedTask>) -> TaskEvidence {
    match owner.transfer(task) {
        Ok(TaskRelinquishOutcome::AcceptedForReap) => TaskEvidence::Relinquished,
        Err(task) => {
            if task.join().await.is_ok() {
                TaskEvidence::Joined
            } else {
                TaskEvidence::Unresolved
            }
        }
    }
}

/// One reservation-backed task and the exact host authority it runs under.
///
/// Dropping the owner hands an unfinished task back to its host. It is never a
/// synchronous join.
pub struct ReapedTask {
    scope: ScopeId,
    execution_host_id: ExecutionHostId,
    services: HostServices,
    slot: Slot,
}

impl ReapedTask {
    /// Takes ownership of a task spawned under `scope` through a reservation,
    /// on the host the services belong to.
    #[must_use]
    pub fn new(services: &HostServices, scope: ScopeId, task: Box<dyn JoinedTask>) -> Self {
        Self::for_host(services, services.execution_host_id().clone(), scope, task)
    }

    /// Takes ownership of a task spawned under `scope`, to be handed back only
    /// through the exact `execution_host_id` the operation selected.
    #[must_use]
    pub fn for_host(
        services: &HostServices,
        execution_host_id: ExecutionHostId,
        scope: ScopeId,
        task: Box<dyn JoinedTask>,
    ) -> Self {
        Self {
            scope,
            execution_host_id,
            services: services.clone(),
            slot: Arc::new(Mutex::new(Some(task))),
        }
    }

    /// Joins the task inside `bound`, or hands it to its owning host if the
    /// bound arrives first. Afterwards the owner holds nothing.
    ///
    /// The task stays in this owner until the wait settles, so dropping the
    /// returned future mid-wait leaves the drop path able to hand a live task
    /// to its host instead of joining it on the dropping thread. `None` means
    /// the owner no longer held a task.
    pub async fn join_within(&self, bound: &DeadlineBound) -> Option<TaskEvidence> {
        let waited = bound.run(TaskFinished(Arc::clone(&self.slot))).await;
        let task = self.slot.lock_unpoisoned().take()?;
        if waited.is_none() {
            let owner = TaskOwner::new(&self.services, &self.execution_host_id, &self.scope);
            return Some(transfer_or_join(&owner, task).await);
        }
        // Finished: this join cannot block on task work.
        Some(if task.join().await.is_ok() {
            TaskEvidence::Joined
        } else {
            TaskEvidence::Unresolved
        })
    }

    /// Joins the task once it reports finished, with no time bound.
    ///
    /// The task stays owned until it finished, so cancelling this wait still
    /// leaves the drop path able to hand it to its host.
    ///
    /// # Errors
    ///
    /// Returns the host's join failure, or a failure when the owner already
    /// gave the task up.
    pub async fn join_when_finished(&self) -> Result<(), RuntimeFailure> {
        TaskFinished(Arc::clone(&self.slot)).await;
        let task = self.slot.lock_unpoisoned().take();
        match task {
            Some(task) => task.join().await,
            None => Err(RuntimeFailure::new(SafeDiagnostic::new(
                "swallowtail.task.already_released",
                "The reaped task was already joined or handed to its host",
            ))),
        }
    }
}

impl Drop for ReapedTask {
    fn drop(&mut self) {
        let mut task = self.slot.lock_unpoisoned();
        if task.is_none() {
            return;
        }
        if let Some(service) = self.services.task() {
            // An exact-scope reservation guarantees transfer of live work. A
            // completed task keeps its ordinary join-on-drop ownership.
            let _ = ScopedTaskService::relinquish(service.as_ref(), &self.scope, &mut task);
        }
    }
}

struct GuardianShared<W, R> {
    work: Mutex<Option<W>>,
    started: Arc<OneShotSignal>,
    cleaned: Arc<OneShotSignal>,
    report: Mutex<Option<R>>,
}

/// Triggers a signal when dropped, so a guardian task that ends early, even by
/// unwinding, still wakes whoever waits on its continuation.
struct TriggerOnDrop(Arc<OneShotSignal>);

impl Drop for TriggerOnDrop {
    fn drop(&mut self) {
        self.0.trigger();
    }
}

/// A host task that owns everything a closing operation still holds.
///
/// The task starts before the operation takes effect, under a reap reservation
/// already granted. Activation later is infallible: it moves the owned work
/// into a slot and triggers a signal. A guardian dropped without activation
/// ends its task without running anything, so its reservation still settles.
pub struct ReapGuardian<W, R> {
    shared: Arc<GuardianShared<W, R>>,
    task: ReapedTask,
}

impl<W: Send + 'static, R: Send + 'static> ReapGuardian<W, R> {
    /// Starts the guardian task under `reservation`. Only this call can fail,
    /// and it fails while the operation still owns nothing.
    ///
    /// # Errors
    ///
    /// Returns the host's refusal to start a reservation-backed task.
    pub fn arm(
        services: &HostServices,
        reservation: Box<dyn TaskReapReservation>,
        scope: ScopeId,
        run: impl FnOnce(W) -> BoxFuture<'static, R> + Send + 'static,
    ) -> Result<Self, RuntimeFailure> {
        let Some(tasks) = services.task() else {
            return Err(RuntimeFailure::new(SafeDiagnostic::new(
                "swallowtail.task.service_missing",
                "A cleanup guardian requires a host task service",
            )));
        };
        let shared = Arc::new(GuardianShared {
            work: Mutex::new(None),
            started: OneShotSignal::new(),
            cleaned: OneShotSignal::new(),
            report: Mutex::new(None),
        });
        let task_shared = Arc::clone(&shared);
        let task = tasks.spawn_reapable(
            reservation,
            Box::pin(async move {
                let _settled = TriggerOnDrop(Arc::clone(&task_shared.cleaned));
                task_shared.started.future().await;
                let Some(work) = task_shared.work.lock_unpoisoned().take() else {
                    // Abandoned before activation: nothing was ever handed
                    // over, so the task ends and its reservation settles.
                    return;
                };
                let report = run(work).await;
                *task_shared.report.lock_unpoisoned() = Some(report);
            }),
        )?;
        Ok(Self {
            shared,
            task: ReapedTask::new(services, scope, task),
        })
    }

    /// Hands the guardian the work it must run. Infallible by construction.
    pub fn activate(&self, work: W) {
        *self.shared.work.lock_unpoisoned() = Some(work);
        self.shared.started.trigger();
    }

    /// Waits for the continuation inside `bound`.
    ///
    /// `Some(report)` means the continuation ran to its end. `None` means it
    /// did not report: the bound arrived first and the task was handed to its
    /// owning host, or the task ended without a report.
    pub async fn settle(&self, bound: &DeadlineBound) -> Option<R> {
        let completed = bound.run(self.shared.cleaned.future()).await.is_some();
        let _ = self.task.join_within(bound).await;
        self.take_report(completed)
    }

    /// Waits for the continuation with no time bound, then joins the task.
    ///
    /// `None` means the task ended without a report or did not join cleanly.
    /// The task stays owned until then, so cancelling this wait still takes
    /// the reserved reap path.
    pub async fn finish(&self) -> Option<R> {
        self.shared.cleaned.future().await;
        let joined = self.task.join_when_finished().await;
        let report = self.take_report(true);
        joined.ok().and(report)
    }

    fn take_report(&self, completed: bool) -> Option<R> {
        if completed {
            self.shared.report.lock_unpoisoned().take()
        } else {
            None
        }
    }
}

impl<W, R> Drop for ReapGuardian<W, R> {
    fn drop(&mut self) {
        // A guardian that was never activated must still be released, or its
        // reservation would never settle and outer shutdown would wait forever.
        // The task field then hands the task itself to the host.
        self.shared.started.trigger();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Deadline, DeadlineObservation, MonotonicInstant, TimeService};
    use std::any::Any;
    use std::future::{pending, ready};
    use std::pin::pin;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[derive(Debug)]
    struct Grant;

    impl TaskReapReservation for Grant {
        fn into_any(self: Box<Self>) -> Box<dyn Any + Send> {
            self
        }
    }

    struct FlagTask(Arc<AtomicBool>);

    impl JoinedTask for FlagTask {
        fn join(self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn is_finished(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }

    #[derive(Default)]
    struct Inner {
        running: Mutex<Vec<(Arc<AtomicBool>, BoxFuture<'static, ()>)>>,
        relinquished: AtomicUsize,
    }

    /// Task service that only runs a task when the test drives it.
    #[derive(Clone, Default)]
    struct ManualTasks(Arc<Inner>);

    impl ManualTasks {
        fn drive(&self) {
            let mut context = Context::from_waker(Waker::noop());
            let mut running = self.0.running.lock().expect("running lock");
            for (done, future) in running.iter_mut() {
                if !done.load(Ordering::SeqCst) && future.as_mut().poll(&mut context).is_ready() {
                    done.store(true, Ordering::SeqCst);
                }
            }
        }

        fn relinquished(&self) -> usize {
            self.0.relinquished.load(Ordering::SeqCst)
        }
    }

    impl ScopedTaskService for ManualTasks {
        fn spawn(
            &self,
            _: ScopeId,
            task: BoxFuture<'static, ()>,
        ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
            let done = Arc::new(AtomicBool::new(false));
            self.0
                .running
                .lock()
                .expect("running lock")
                .push((Arc::clone(&done), task));
            Ok(Box::new(FlagTask(done)))
        }

        fn reserve_reap(&self, _: ScopeId) -> Result<Box<dyn TaskReapReservation>, RuntimeFailure> {
            Ok(Box::new(Grant))
        }

        fn spawn_reapable(
            &self,
            _: Box<dyn TaskReapReservation>,
            task: BoxFuture<'static, ()>,
        ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
            self.spawn(scope(), task)
        }

        fn relinquish(
            &self,
            _: &ScopeId,
            task: &mut Option<Box<dyn JoinedTask>>,
        ) -> Result<TaskRelinquishOutcome, RuntimeFailure> {
            task.take();
            self.0.relinquished.fetch_add(1, Ordering::SeqCst);
            Ok(TaskRelinquishOutcome::AcceptedForReap)
        }
    }

    struct Clock {
        expired: bool,
    }

    impl TimeService for Clock {
        fn now(&self) -> MonotonicInstant {
            MonotonicInstant::from_ticks(0)
        }

        fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
            if self.expired {
                Box::pin(ready(DeadlineObservation::new(
                    deadline,
                    MonotonicInstant::from_ticks(u64::MAX),
                )))
            } else {
                Box::pin(pending())
            }
        }
    }

    fn scope() -> ScopeId {
        ScopeId::new("reap-guardian-test").expect("scope")
    }

    fn services(tasks: &ManualTasks) -> HostServices {
        HostServices::new(ExecutionHostId::new("reap-guardian.test").expect("host id"))
            .with_task(Arc::new(tasks.clone()))
    }

    fn bound(expired: bool) -> DeadlineBound {
        DeadlineBound::new(
            Arc::new(Clock { expired }),
            Deadline::at(MonotonicInstant::from_ticks(1)),
        )
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        for _ in 0..128 {
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
        panic!("fixture future did not resolve within bounded polls");
    }

    fn arm(
        tasks: &ManualTasks,
        run: impl FnOnce(u32) -> BoxFuture<'static, u32> + Send + 'static,
    ) -> ReapGuardian<u32, u32> {
        ReapGuardian::arm(&services(tasks), Box::new(Grant), scope(), run).expect("guardian arms")
    }

    #[derive(Default)]
    struct CountingWake(AtomicUsize);

    impl std::task::Wake for CountingWake {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_trigger_wakes_every_future_waiting_on_the_signal() {
        let signal = OneShotSignal::new();
        let first_wake = Arc::new(CountingWake::default());
        let second_wake = Arc::new(CountingWake::default());
        let first_waker = Waker::from(Arc::clone(&first_wake));
        let second_waker = Waker::from(Arc::clone(&second_wake));
        let mut first = pin!(signal.future());
        let mut second = pin!(signal.future());
        let mut first_context = Context::from_waker(&first_waker);
        let mut second_context = Context::from_waker(&second_waker);
        assert!(first.as_mut().poll(&mut first_context).is_pending());
        assert!(second.as_mut().poll(&mut second_context).is_pending());

        signal.trigger();

        assert_eq!(first_wake.0.load(Ordering::SeqCst), 1);
        assert_eq!(second_wake.0.load(Ordering::SeqCst), 1);
        assert!(first.as_mut().poll(&mut first_context).is_ready());
        assert!(second.as_mut().poll(&mut second_context).is_ready());
    }

    #[test]
    fn a_dropped_wait_leaves_no_waker_behind() {
        let signal = OneShotSignal::new();
        let wake = Arc::new(CountingWake::default());
        let waker = Waker::from(Arc::clone(&wake));
        {
            let mut abandoned = pin!(signal.future());
            assert!(
                abandoned
                    .as_mut()
                    .poll(&mut Context::from_waker(&waker))
                    .is_pending()
            );
        }

        signal.trigger();

        assert_eq!(wake.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn an_activated_guardian_reports_what_its_work_produced() {
        let tasks = ManualTasks::default();
        let guardian = arm(&tasks, |value| Box::pin(async move { value + 1 }));
        guardian.activate(41);
        tasks.drive();
        assert_eq!(block_on(guardian.settle(&bound(false))), Some(42));
        assert_eq!(
            tasks.relinquished(),
            0,
            "a finished task is joined, never handed to the host"
        );
    }

    #[test]
    fn finish_waits_for_the_work_then_joins_the_task() {
        let tasks = ManualTasks::default();
        let guardian = arm(&tasks, |value| Box::pin(async move { value * 2 }));
        guardian.activate(21);
        tasks.drive();
        assert_eq!(block_on(guardian.finish()), Some(42));
    }

    #[test]
    fn a_guardian_dropped_before_activation_runs_nothing_and_hands_its_task_over() {
        let tasks = ManualTasks::default();
        let ran = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&ran);
        let guardian = arm(&tasks, move |value| {
            observed.store(true, Ordering::SeqCst);
            Box::pin(async move { value })
        });
        drop(guardian);
        tasks.drive();
        assert!(
            !ran.load(Ordering::SeqCst),
            "nothing was handed over to run"
        );
        assert_eq!(tasks.relinquished(), 1);
    }

    #[test]
    fn a_continuation_still_running_at_the_bound_is_handed_to_its_host() {
        let tasks = ManualTasks::default();
        let guardian = arm(&tasks, |_| Box::pin(pending()));
        guardian.activate(1);
        tasks.drive();
        assert_eq!(block_on(guardian.settle(&bound(true))), None);
        assert_eq!(
            tasks.relinquished(),
            1,
            "an unfinished continuation moves to its owning host"
        );
    }

    #[test]
    fn dropping_a_pending_join_leaves_the_live_task_with_its_owner() {
        let tasks = ManualTasks::default();
        let service: Arc<dyn ScopedTaskService> = Arc::new(tasks.clone());
        let live = service
            .spawn_reapable(Box::new(Grant), Box::pin(pending()))
            .expect("task spawns");
        tasks.drive();
        let owned = ReapedTask::new(&services(&tasks), scope(), live);

        let bound = bound(false);
        {
            let mut join = pin!(owned.join_within(&bound));
            let mut context = Context::from_waker(Waker::noop());
            assert!(join.as_mut().poll(&mut context).is_pending());
        }
        assert_eq!(
            tasks.relinquished(),
            0,
            "dropping the wait must not consume the task"
        );

        drop(owned);
        assert_eq!(
            tasks.relinquished(),
            1,
            "the owner hands the still-running task to its host"
        );
    }
}
