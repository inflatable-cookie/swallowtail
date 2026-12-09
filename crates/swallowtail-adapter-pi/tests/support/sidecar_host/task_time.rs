use super::{Shared, SidecarFixtureHost, fixture_failure};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use swallowtail_host_local::LocalScopedTaskService;
use swallowtail_runtime::{
    BoxFuture, Deadline, DeadlineObservation, JoinedTask, MonotonicInstant, RuntimeFailure,
    ScopeId, ScopedTaskService, TaskReapReservation, TaskRelinquishOutcome, TimeService,
};

impl TimeService for SidecarFixtureHost {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant::from_ticks(
            self.shared
                .time
                .lock()
                .expect("sidecar fixture time lock poisoned")
                .now,
        )
    }

    fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
        Box::pin(DeadlineFuture {
            shared: Arc::clone(&self.shared),
            deadline,
        })
    }
}

impl SidecarFixtureHost {
    pub fn advance_time(&self, ticks: u64) {
        let waiters = {
            let mut time = self
                .shared
                .time
                .lock()
                .expect("sidecar fixture time lock poisoned");
            time.now = ticks;
            time.fire_through = Some(ticks);
            std::mem::take(&mut time.waiters)
        };
        for waiter in waiters {
            waiter.wake();
        }
    }
}

struct DeadlineFuture {
    shared: Arc<Shared>,
    deadline: Deadline,
}

impl std::future::Future for DeadlineFuture {
    type Output = DeadlineObservation;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let mut time = self
            .shared
            .time
            .lock()
            .expect("sidecar fixture time lock poisoned");
        if time
            .fire_through
            .is_some_and(|maximum| self.deadline.instant().ticks() <= maximum)
        {
            std::task::Poll::Ready(DeadlineObservation::new(
                self.deadline,
                MonotonicInstant::from_ticks(time.now),
            ))
        } else {
            time.waiters.push(context.waker().clone());
            std::task::Poll::Pending
        }
    }
}

pub(super) struct FixtureTaskService {
    pub(super) local: Arc<LocalScopedTaskService>,
    pub(super) shared: Arc<Shared>,
    pub(super) reject_deadline_spawn: bool,
}

impl ScopedTaskService for FixtureTaskService {
    fn spawn(
        &self,
        scope: ScopeId,
        task: BoxFuture<'static, ()>,
    ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
        let spawn = self.shared.task_spawns.fetch_add(1, Ordering::SeqCst) + 1;
        if self.reject_deadline_spawn && spawn == 2 {
            return Err(fixture_failure());
        }
        self.local.spawn(scope, task)
    }

    fn reserve_reap(&self, scope: ScopeId) -> Result<Box<dyn TaskReapReservation>, RuntimeFailure> {
        self.local.reserve_reap(scope)
    }

    fn spawn_reapable(
        &self,
        reservation: Box<dyn TaskReapReservation>,
        task: BoxFuture<'static, ()>,
    ) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
        self.local.spawn_reapable(reservation, task)
    }

    fn relinquish(
        &self,
        scope: &ScopeId,
        task: &mut Option<Box<dyn JoinedTask>>,
    ) -> Result<TaskRelinquishOutcome, RuntimeFailure> {
        let outcome = self.local.relinquish(scope, task)?;
        self.shared
            .guardian_transfers
            .fetch_add(1, Ordering::SeqCst);
        Ok(outcome)
    }
}
