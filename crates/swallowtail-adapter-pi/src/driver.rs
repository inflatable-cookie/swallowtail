use crate::failure::failure;
use std::future::{Future, poll_fn};
use std::sync::Arc;
use std::task::Poll;
use swallowtail_runtime::{
    Deadline, HostServices, ProcessHandle, ProcessRequest, RuntimeFailure, ScopeId,
};

pub(crate) mod cleanup;
#[cfg(test)]
pub(crate) mod close_tests;

pub(crate) fn deadline_elapsed(deadline: Option<Deadline>, services: &HostServices) -> bool {
    deadline.is_some_and(|deadline| {
        services.time().expect("validated Pi time service").now() >= deadline.instant()
    })
}

pub(crate) async fn start_process_before_deadline(
    scope: ScopeId,
    process_request: ProcessRequest,
    deadline: Option<Deadline>,
    services: &HostServices,
    timeout_code: &'static str,
    timeout_message: &'static str,
) -> Result<Arc<dyn ProcessHandle>, RuntimeFailure> {
    if deadline_elapsed(deadline, services) {
        return Err(failure(timeout_code, timeout_message));
    }
    let mut start_future = services
        .process()
        .expect("validated Pi process service")
        .start(scope, process_request);
    let process: Arc<dyn ProcessHandle> = match deadline {
        None => Arc::from(start_future.await?),
        Some(deadline) => {
            let time = services.time().expect("validated Pi time service");
            let mut wait = time.wait_until(deadline);
            let started = poll_fn(|context| {
                // Poll `start_future` first so a synchronous `ProcessService::start`
                // that already spawned a child and returned a ready handle is
                // extracted and explicitly reaped if the deadline elapsed during
                // launch, rather than dropped without waiting.
                if let Poll::Ready(result) = start_future.as_mut().poll(context) {
                    return Poll::Ready(Ok(result));
                }
                if time.now() >= deadline.instant() || wait.as_mut().poll(context).is_ready() {
                    return Poll::Ready(Err(failure(timeout_code, timeout_message)));
                }
                Poll::Pending
            })
            .await??;
            Arc::from(started)
        }
    };
    if deadline_elapsed(deadline, services) {
        let _ = process.force_stop().await;
        let _ = process.wait().await;
        return Err(failure(timeout_code, timeout_message));
    }
    Ok(process)
}

/// Maximum wait for a native abort acknowledgement during deadline or close handling.
pub(crate) const ABORT_ACKNOWLEDGEMENT_GRACE_TICKS: u64 = 500;

pub(crate) fn grace_deadline(services: &HostServices, ticks: u64) -> Option<Deadline> {
    services.time().map(|time| {
        Deadline::at(swallowtail_runtime::MonotonicInstant::from_ticks(
            time.now().ticks().saturating_add(ticks),
        ))
    })
}

pub(crate) async fn run_before_deadline<T, F>(
    work: F,
    deadline: Option<Deadline>,
    services: &HostServices,
    timeout_code: &'static str,
    timeout_message: &'static str,
) -> Result<T, RuntimeFailure>
where
    F: Future<Output = Result<T, RuntimeFailure>>,
{
    let Some(deadline) = deadline else {
        return work.await;
    };
    let time = services.time().expect("validated Pi time service");
    if time.now() >= deadline.instant() {
        return Err(failure(timeout_code, timeout_message));
    }
    let mut wait = time.wait_until(deadline);
    let mut work = Box::pin(work);
    poll_fn(|context| {
        if let Poll::Ready(result) = work.as_mut().poll(context) {
            return Poll::Ready(result);
        }
        if wait.as_mut().poll(context).is_ready() {
            return Poll::Ready(Err(failure(timeout_code, timeout_message)));
        }
        Poll::Pending
    })
    .await
}
