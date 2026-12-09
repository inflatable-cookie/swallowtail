//! Cancellation, deadline and work races shared by every adapter.
//!
//! Adapters wait on provider work that a caller can cancel and that a host
//! deadline can cut short. This module owns the one polling loop that decides
//! which of the three settles first, so no adapter re-derives the ordering.

#![deny(missing_docs)]

use crate::{BoxFuture, Deadline, DeadlineObservation, ImmediateCancellation, TimeService};
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;

/// How one raced piece of work ended.
#[derive(Debug, Eq, PartialEq)]
pub enum Controlled<T> {
    /// The work finished before any control signal was observed.
    Completed(T),
    /// The caller's cancellation was observed first.
    Cancelled,
    /// The host deadline was observed first.
    Deadline,
}

/// Which side a race polls first when more than one is ready on the same poll.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlPriority {
    /// Finished work wins, so a fast result is never reported as cancelled or
    /// timed out. Cancellation outranks the deadline.
    WorkFirst,
    /// A control signal wins over work that is also ready. Cancellation
    /// outranks the deadline.
    ControlsFirst,
}

/// Polls `work` until it completes or a control signal fires.
///
/// Both controls are optional because some operations carry only a deadline.
/// The control futures are borrowed, so one deadline can bound several
/// consecutive races, and a control that already fired stays fired.
pub async fn race_with_controls<T>(
    work: impl Future<Output = T>,
    mut cancelled: Option<&mut BoxFuture<'_, ()>>,
    mut deadline: Option<&mut BoxFuture<'_, DeadlineObservation>>,
    priority: ControlPriority,
) -> Controlled<T> {
    let mut work = pin!(work);
    poll_fn(|context| {
        if priority == ControlPriority::WorkFirst
            && let Poll::Ready(value) = work.as_mut().poll(context)
        {
            return Poll::Ready(Controlled::Completed(value));
        }
        if cancelled
            .as_mut()
            .is_some_and(|wait| wait.as_mut().poll(context).is_ready())
        {
            return Poll::Ready(Controlled::Cancelled);
        }
        if deadline
            .as_mut()
            .is_some_and(|wait| wait.as_mut().poll(context).is_ready())
        {
            return Poll::Ready(Controlled::Deadline);
        }
        if priority == ControlPriority::ControlsFirst {
            return work.as_mut().poll(context).map(Controlled::Completed);
        }
        Poll::Pending
    })
    .await
}

/// Races `work` against an optional cancellation and an optional host
/// deadline, finished work first.
pub async fn race_controls<T>(
    work: impl Future<Output = T>,
    cancellation: Option<&ImmediateCancellation>,
    deadline: Option<BoxFuture<'_, DeadlineObservation>>,
) -> Controlled<T> {
    let mut cancelled = cancellation.map(ImmediateCancellation::wait_requested);
    let mut deadline = deadline;
    race_with_controls(
        work,
        cancelled.as_mut(),
        deadline.as_mut(),
        ControlPriority::WorkFirst,
    )
    .await
}

/// One absolute host deadline that awaits race against.
///
/// Nothing here invents a duration: the bound is a [`Deadline`] the caller
/// already supplied, and expiry is observed through the host [`TimeService`],
/// never a local timer.
#[derive(Clone)]
pub struct DeadlineBound {
    time: Arc<dyn TimeService>,
    deadline: Deadline,
}

impl DeadlineBound {
    /// Binds an absolute host deadline.
    #[must_use]
    pub fn new(time: Arc<dyn TimeService>, deadline: Deadline) -> Self {
        Self { time, deadline }
    }

    /// Returns the bound's host deadline.
    #[must_use]
    pub const fn deadline(&self) -> Deadline {
        self.deadline
    }

    /// Reports whether the host clock already passed the bound.
    #[must_use]
    pub fn expired(&self) -> bool {
        self.time.now() >= self.deadline.instant()
    }

    /// Runs `future` against the bound. `None` means the bound expired first,
    /// which is never evidence about what the future would have produced.
    pub async fn run<F: Future>(&self, future: F) -> Option<F::Output> {
        let mut expiry = self.time.wait_until(self.deadline);
        match race_with_controls(future, None, Some(&mut expiry), ControlPriority::WorkFirst).await
        {
            Controlled::Completed(output) => Some(output),
            Controlled::Cancelled | Controlled::Deadline => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MonotonicInstant;
    use std::future::{pending, ready};
    use std::task::{Context, Waker};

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

    fn reached() -> BoxFuture<'static, DeadlineObservation> {
        Box::pin(ready(DeadlineObservation::new(
            Deadline::at(MonotonicInstant::from_ticks(1)),
            MonotonicInstant::from_ticks(2),
        )))
    }

    fn never() -> BoxFuture<'static, DeadlineObservation> {
        Box::pin(pending())
    }

    fn cancelled_now() -> BoxFuture<'static, ()> {
        Box::pin(ready(()))
    }

    #[test]
    fn finished_work_wins_over_a_deadline_ready_on_the_same_poll() {
        let mut deadline = reached();
        let outcome = block_on(race_with_controls(
            ready(7),
            None,
            Some(&mut deadline),
            ControlPriority::WorkFirst,
        ));
        assert_eq!(outcome, Controlled::Completed(7));
    }

    #[test]
    fn controls_first_reports_the_control_over_ready_work() {
        let mut cancelled = cancelled_now();
        let mut deadline = reached();
        let outcome = block_on(race_with_controls(
            ready(7),
            Some(&mut cancelled),
            Some(&mut deadline),
            ControlPriority::ControlsFirst,
        ));
        assert_eq!(outcome, Controlled::Cancelled);
    }

    #[test]
    fn cancellation_outranks_the_deadline() {
        let mut cancelled = cancelled_now();
        let mut deadline = reached();
        let outcome = block_on(race_with_controls(
            pending::<()>(),
            Some(&mut cancelled),
            Some(&mut deadline),
            ControlPriority::WorkFirst,
        ));
        assert_eq!(outcome, Controlled::Cancelled);
    }

    #[test]
    fn a_deadline_ends_pending_work() {
        let mut deadline = reached();
        let outcome = block_on(race_with_controls(
            pending::<()>(),
            None,
            Some(&mut deadline),
            ControlPriority::WorkFirst,
        ));
        assert_eq!(outcome, Controlled::Deadline);
    }

    #[test]
    fn controls_first_still_completes_when_no_control_fires() {
        let mut deadline = never();
        let outcome = block_on(race_with_controls(
            ready(3),
            None,
            Some(&mut deadline),
            ControlPriority::ControlsFirst,
        ));
        assert_eq!(outcome, Controlled::Completed(3));
    }

    #[test]
    fn work_without_controls_waits_on_the_work_alone() {
        let outcome = block_on(race_controls(ready(5), None, None));
        assert_eq!(outcome, Controlled::Completed(5));
    }
}
