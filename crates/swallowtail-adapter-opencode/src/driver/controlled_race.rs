/// The control signal that interrupted a provider request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Interrupt {
    Cancelled,
    Deadline,
}

/// What a race does once a control signal fires.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OnInterrupt {
    /// Return at once. The caller reports the interrupt and drops the work,
    /// after the abort flag has told the transport to stop.
    Abandon,
    /// Set the abort flag and keep polling the work to completion, so the
    /// caller can still observe its result.
    Drain,
}

/// The outcome of one request raced against its controls.
pub(crate) struct Race<T> {
    /// The work's value, or `None` when an [`OnInterrupt::Abandon`] race
    /// was interrupted before the work completed.
    pub(crate) value: Option<T>,
    /// The first control signal that fired, if any.
    pub(crate) interrupt: Option<Interrupt>,
}

/// Polls `work` until it completes or a control signal fires.
///
/// Completed work always wins over a control observed on the same poll, so a
/// fast response is never reported as cancelled or timed out. Cancellation is
/// optional because some operations have only a deadline. The first interrupt
/// sets `abort`, which the transport reads to stop the request.
pub(crate) async fn race_controls<T, F>(
    work: F,
    cancellation: Option<&swallowtail_runtime::ImmediateCancellation>,
    deadline: Option<swallowtail_runtime::BoxFuture<'static, swallowtail_runtime::DeadlineObservation>>,
    abort: &AtomicBool,
    on_interrupt: OnInterrupt,
) -> Race<T>
where
    F: Future<Output = T>,
{
    race_with_wait(
        work,
        cancellation.map(swallowtail_runtime::ImmediateCancellation::wait_requested),
        deadline,
        abort,
        on_interrupt,
    )
    .await
}

pub(crate) async fn race_with_wait<T>(
    work: impl Future<Output = T>,
    mut cancellation_wait: Option<swallowtail_runtime::BoxFuture<'_, ()>>,
    mut deadline: Option<
        swallowtail_runtime::BoxFuture<'static, swallowtail_runtime::DeadlineObservation>,
    >,
    abort: &AtomicBool,
    on_interrupt: OnInterrupt,
) -> Race<T> {
    use swallowtail_runtime::{ControlPriority, Controlled, race_with_controls};

    let mut work = std::pin::pin!(work);
    match race_with_controls(
        work.as_mut(),
        cancellation_wait.as_mut(),
        deadline.as_mut(),
        ControlPriority::WorkFirst,
    )
    .await
    {
        Controlled::Completed(value) => Race {
            value: Some(value),
            interrupt: None,
        },
        control => {
            let interrupt = match control {
                Controlled::Cancelled => Interrupt::Cancelled,
                Controlled::Deadline => Interrupt::Deadline,
                Controlled::Completed(_) => unreachable!(),
            };
            abort.store(true, Ordering::SeqCst);
            let value = match on_interrupt {
                OnInterrupt::Abandon => None,
                OnInterrupt::Drain => Some(work.await),
            };
            Race {
                value,
                interrupt: Some(interrupt),
            }
        }
    }
}

#[cfg(test)]
mod controlled_race_tests {
    use super::{Interrupt, OnInterrupt, race_controls};
    use std::future::{Future, pending, poll_fn, ready};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::{Context, Poll, Waker};
    use swallowtail_runtime::{BoxFuture, Deadline, DeadlineObservation, MonotonicInstant};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        for _ in 0..128 {
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
        panic!("fixture future did not resolve within bounded polls");
    }

    fn deadline_reached() -> BoxFuture<'static, DeadlineObservation> {
        Box::pin(ready(DeadlineObservation::new(
            Deadline::at(MonotonicInstant::from_ticks(1)),
            MonotonicInstant::from_ticks(2),
        )))
    }

    fn deadline_not_reached() -> BoxFuture<'static, DeadlineObservation> {
        Box::pin(pending())
    }

    #[test]
    fn completed_work_wins_over_a_deadline_observed_on_the_same_poll() {
        let abort = AtomicBool::new(false);

        let race = block_on(race_controls(
            ready(7_u8),
            None,
            Some(deadline_reached()),
            &abort,
            OnInterrupt::Abandon,
        ));

        assert_eq!(race.value, Some(7));
        assert_eq!(race.interrupt, None);
        assert!(!abort.load(Ordering::SeqCst));
    }

    #[test]
    fn abandon_returns_at_the_deadline_and_sets_the_abort_flag() {
        let abort = AtomicBool::new(false);

        let race = block_on(race_controls(
            pending::<u8>(),
            None,
            Some(deadline_reached()),
            &abort,
            OnInterrupt::Abandon,
        ));

        assert_eq!(race.value, None);
        assert_eq!(race.interrupt, Some(Interrupt::Deadline));
        assert!(abort.load(Ordering::SeqCst));
    }

    #[test]
    fn drain_keeps_the_work_result_and_reports_the_interrupt() {
        let mut yielded = false;
        let work = poll_fn(move |_| {
            if yielded {
                Poll::Ready(9_u8)
            } else {
                yielded = true;
                Poll::Pending
            }
        });
        let abort = AtomicBool::new(false);

        let race = block_on(race_controls(
            work,
            None,
            Some(deadline_reached()),
            &abort,
            OnInterrupt::Drain,
        ));

        assert_eq!(race.value, Some(9));
        assert_eq!(race.interrupt, Some(Interrupt::Deadline));
        assert!(abort.load(Ordering::SeqCst));
    }

    #[test]
    fn an_undisturbed_race_never_sets_the_abort_flag() {
        let abort = AtomicBool::new(false);

        let race = block_on(race_controls(
            ready(1_u8),
            None,
            Some(deadline_not_reached()),
            &abort,
            OnInterrupt::Drain,
        ));

        assert_eq!(race.value, Some(1));
        assert_eq!(race.interrupt, None);
        assert!(!abort.load(Ordering::SeqCst));
    }
}
