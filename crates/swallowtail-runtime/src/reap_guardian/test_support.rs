use crate::{
    BoxFuture, JoinedTask, RuntimeFailure, ScopeId, ScopedTaskService, TaskReapReservation,
    TaskRelinquishOutcome,
};
use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Waker};

#[derive(Debug)]
pub(crate) struct Grant;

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
pub(crate) struct ManualTasks(Arc<Inner>);

impl ManualTasks {
    pub(crate) fn drive(&self) {
        let mut context = Context::from_waker(Waker::noop());
        let mut running = self.0.running.lock().expect("running lock");
        for (done, future) in running.iter_mut() {
            if !done.load(Ordering::SeqCst) && future.as_mut().poll(&mut context).is_ready() {
                done.store(true, Ordering::SeqCst);
            }
        }
    }

    pub(crate) fn relinquished(&self) -> usize {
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
        self.spawn(ScopeId::new("manual-task").expect("test scope"), task)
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
