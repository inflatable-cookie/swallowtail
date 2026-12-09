use crate::failure::failure;
use std::future::{Future, poll_fn};
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;
use swallowtail_runtime::{
    Deadline, DeadlineBound, HostServices, ProcessHandle, ProcessRequest, RuntimeFailure, ScopeId,
};

pub(crate) mod cleanup;
#[cfg(test)]
pub(crate) mod close_tests;

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(crate) fn deadline_elapsed(deadline: Option<Deadline>, services: &HostServices) -> bool {
    deadline.is_some_and(|deadline| {
        services.time().expect("validated Pi time service").now() >= deadline.instant()
    })
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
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
    Ok(process)
}

/// Maximum wait for a native abort acknowledgement during deadline or close handling.
pub(crate) const ABORT_ACKNOWLEDGEMENT_GRACE: Duration = Duration::from_millis(500);

pub(crate) fn grace_deadline(services: &HostServices, grace: Duration) -> Option<Deadline> {
    services
        .time()
        .map(|time| Deadline::at(time.now().saturating_add_duration(grace)))
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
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
    let bound = DeadlineBound::new(
        services.time().expect("validated Pi time service").clone(),
        deadline,
    );
    if bound.expired() {
        return Err(failure(timeout_code, timeout_message));
    }
    bound
        .run(work)
        .await
        .unwrap_or_else(|| Err(failure(timeout_code, timeout_message)))
}
