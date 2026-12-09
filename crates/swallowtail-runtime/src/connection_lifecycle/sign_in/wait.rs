use super::{SignInFailure, SignInFailureKind};
use crate::{BoxFuture, Deadline, HostServices, RuntimeFailure};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use swallowtail_core::HostServiceKind;

#[derive(Clone, Copy)]
pub(super) enum WaitMode {
    Immediate,
    Async,
}

impl WaitMode {
    pub(super) async fn start<T>(
        self,
        future: impl Future<Output = Result<T, RuntimeFailure>>,
        pending_message: &'static str,
    ) -> Result<T, SignInFailure> {
        let result = match self {
            Self::Immediate => {
                poll_now_or_pending(future).ok_or_else(|| pending_failure(pending_message))?
            }
            Self::Async => future.await,
        };
        result.map_err(SignInFailure::from_port)
    }

    pub(super) async fn poll<T>(
        self,
        future: impl Future<Output = T>,
        deadline: Option<Deadline>,
        services: &HostServices,
    ) -> Result<DeadlineRace<T>, SignInFailure> {
        match self {
            Self::Immediate => Ok(match poll_now_or_pending(future) {
                Some(value) => DeadlineRace::Completed(value),
                None => DeadlineRace::Pending,
            }),
            Self::Async => await_with_deadline(future, deadline, services).await,
        }
    }

    pub(super) async fn cleanup<T>(
        self,
        future: impl Future<Output = T>,
        services: &HostServices,
    ) -> DeadlineRace<T> {
        match self {
            Self::Immediate => match poll_now_or_pending(future) {
                Some(value) => DeadlineRace::Completed(value),
                None => DeadlineRace::Pending,
            },
            Self::Async => match await_cleanup_budget(future, services).await {
                Some(value) => DeadlineRace::Completed(value),
                None => DeadlineRace::TimedOut,
            },
        }
    }
}

pub(super) fn pending_failure(message: &'static str) -> SignInFailure {
    SignInFailure::new(
        SignInFailureKind::HostPort,
        "swallowtail.sign_in.host_port_pending",
        message,
    )
}

pub(super) fn run_immediately<T>(future: impl Future<Output = T>) -> T {
    match poll_now_or_pending(future) {
        Some(value) => value,
        // Immediate mode converts pending at each port boundary before returning.
        None => unreachable!("immediate sign-in core suspended"),
    }
}

/// Upper bound on each async sign-in teardown step so a wedged helper or lease
/// release cannot hang cancellation, completion, or timeout forever.
const CLEANUP_TEARDOWN_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

/// Bounds consecutive synchronous early timer completions within a single poll
/// so a non-advancing mock clock cannot spin forever while real clocks stay armed
/// across repeated early wakes.
const MAX_SYNCHRONOUS_EARLY_TIMER_REARMS: usize = 8;

async fn await_cleanup_budget<T>(
    future: impl Future<Output = T>,
    services: &HostServices,
) -> Option<T> {
    let Some(time) = services.time() else {
        return Some(future.await);
    };
    let deadline = Deadline::at(time.now().saturating_add_duration(CLEANUP_TEARDOWN_BUDGET));
    let mut budget: Option<BoxFuture<'static, crate::DeadlineObservation>> = None;
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|context| {
        if let Poll::Ready(value) = future.as_mut().poll(context) {
            return Poll::Ready(Some(value));
        }
        if time.now() >= deadline.instant() {
            return Poll::Ready(None);
        }
        let mut synchronous_rearms = 0;
        loop {
            let active_budget = budget.get_or_insert_with(|| time.wait_until(deadline));
            if active_budget.as_mut().poll(context).is_pending() {
                return Poll::Pending;
            }
            // Drop the completed timer immediately so it is never polled again.
            budget = None;
            if time.now() >= deadline.instant() {
                return Poll::Ready(None);
            }
            synchronous_rearms += 1;
            if synchronous_rearms >= MAX_SYNCHRONOUS_EARLY_TIMER_REARMS {
                // Yield to the executor with a live wake so a non-waking cleanup
                // future still re-arms on the next poll without spinning in one poll.
                context.waker().wake_by_ref();
                return Poll::Pending;
            }
        }
    })
    .await
}

pub(super) enum DeadlineRace<T> {
    Pending,
    Completed(T),
    TimedOut,
}

async fn await_with_deadline<T>(
    future: impl Future<Output = T>,
    deadline: Option<Deadline>,
    services: &HostServices,
) -> Result<DeadlineRace<T>, SignInFailure> {
    let Some(deadline) = deadline else {
        return Ok(DeadlineRace::Completed(future.await));
    };
    let time = services
        .time()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::Time))?;
    if time.now() >= deadline.instant() {
        return Ok(DeadlineRace::TimedOut);
    }
    let mut future = std::pin::pin!(future);
    let mut timer = None;
    let outcome = std::future::poll_fn(|context| {
        if let Poll::Ready(value) = future.as_mut().poll(context) {
            return Poll::Ready(DeadlineRace::Completed(value));
        }
        if time.now() >= deadline.instant() {
            return Poll::Ready(DeadlineRace::TimedOut);
        }
        let timer = timer.get_or_insert_with(|| time.wait_until(deadline));
        if timer.as_mut().poll(context).is_ready() {
            Poll::Ready(DeadlineRace::TimedOut)
        } else {
            Poll::Pending
        }
    })
    .await;
    Ok(outcome)
}

fn poll_now_or_pending<T>(future: impl Future<Output = T>) -> Option<T> {
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    match Pin::as_mut(&mut future).poll(&mut context) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}
