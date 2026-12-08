use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use swallowtail_runtime::{Deadline, TimeService};

/// Assigns ordinals at the only forwarding boundary of one submitted prompt.
pub(crate) struct PromptBudget {
    maximum: NonZeroU32,
    state: Mutex<State>,
    deadline: Option<Deadline>,
    clock: Arc<dyn TimeService>,
}

#[derive(Default)]
struct State {
    sent: u32,
    refused: bool,
    stopped: bool,
    in_flight: Option<Arc<AtomicBool>>,
    pending_failure: Option<(u32, u32)>,
    idle_waiter: Option<Waker>,
}

pub(crate) struct RequestPermit<'a> {
    budget: &'a PromptBudget,
    cancelled: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Refusal {
    Stopped,
    Exhausted,
    RetryUnverified,
}

impl PromptBudget {
    pub(crate) fn new(
        maximum: NonZeroU32,
        deadline: Option<Deadline>,
        clock: Arc<dyn TimeService>,
    ) -> Self {
        Self {
            maximum,
            state: Mutex::new(State::default()),
            deadline,
            clock,
        }
    }

    pub(crate) fn admit(&self) -> Result<RequestPermit<'_>, Refusal> {
        let mut state = self.state.lock().expect("prompt budget lock poisoned");
        if state.stopped || state.in_flight.is_some() || self.deadline_reached() {
            return Err(Refusal::Stopped);
        }
        if state.pending_failure.is_some() {
            state.stopped = true;
            return Err(Refusal::RetryUnverified);
        }
        if state.sent == self.maximum.get() {
            state.refused = true;
            return Err(Refusal::Exhausted);
        }
        state.sent += 1;
        let cancelled = Arc::new(AtomicBool::new(false));
        state.in_flight = Some(Arc::clone(&cancelled));
        Ok(RequestPermit {
            budget: self,
            cancelled,
        })
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.state
            .lock()
            .expect("prompt budget lock poisoned")
            .stopped
            || self.deadline_reached()
    }

    fn deadline_reached(&self) -> bool {
        self.deadline
            .is_some_and(|deadline| self.clock.now() >= deadline.instant())
    }

    pub(crate) fn maximum(&self) -> u32 {
        self.maximum.get()
    }

    pub(crate) fn confirm_retry(&self, status: u32) -> Option<u32> {
        let mut state = self.state.lock().expect("prompt budget lock poisoned");
        let (ordinal, observed_status) = state.pending_failure?;
        if observed_status != status {
            return None;
        }
        state.pending_failure = None;
        Some(ordinal)
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.state
            .lock()
            .expect("prompt budget lock poisoned")
            .refused
    }

    pub(crate) fn close(&self) {
        let mut state = self.state.lock().expect("prompt budget lock poisoned");
        state.stopped = true;
        if let Some(cancelled) = state.in_flight.as_ref() {
            cancelled.store(true, Ordering::SeqCst);
        }
    }

    pub(crate) async fn join(&self) {
        std::future::poll_fn(|cx| {
            let mut state = self.state.lock().expect("prompt budget lock poisoned");
            if state.in_flight.is_none() {
                return Poll::Ready(());
            }
            state.idle_waiter = Some(cx.waker().clone());
            Poll::Pending
        })
        .await;
    }
}

impl RequestPermit<'_> {
    pub(crate) fn cancellation(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    pub(crate) fn failed(&self, status: u32) {
        let mut state = self
            .budget
            .state
            .lock()
            .expect("prompt budget lock poisoned");
        state.pending_failure = Some((state.sent, status));
    }
}

impl Drop for RequestPermit<'_> {
    fn drop(&mut self) {
        let wake = {
            let mut state = self
                .budget
                .state
                .lock()
                .expect("prompt budget lock poisoned");
            state.in_flight = None;
            state.idle_waiter.take()
        };
        if let Some(waker) = wake {
            waker.wake();
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use futures_executor::block_on;
    use std::sync::atomic::AtomicU64;
    use swallowtail_runtime::{BoxFuture, DeadlineObservation, MonotonicInstant};

    #[derive(Default)]
    pub(crate) struct Clock(AtomicU64);

    impl TimeService for Clock {
        fn now(&self) -> MonotonicInstant {
            MonotonicInstant::from_ticks(self.0.load(Ordering::SeqCst))
        }

        fn wait_until(&self, _deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
            Box::pin(std::future::pending())
        }
    }

    #[test]
    fn refusal_is_at_admission_and_counts_every_model_step() {
        let budget = PromptBudget::new(
            NonZeroU32::new(3).unwrap(),
            None,
            Arc::new(Clock::default()),
        );
        drop(budget.admit().unwrap());
        let request = budget.admit().unwrap();
        request.failed(500);
        drop(request);
        assert_eq!(budget.confirm_retry(429), None);
        assert_eq!(budget.confirm_retry(500), Some(2));
        drop(budget.admit().unwrap());
        assert_eq!(budget.admit().err(), Some(Refusal::Exhausted));
        assert!(budget.exhausted());
    }

    #[test]
    fn cancellation_fences_dispatch_and_joins_the_current_request() {
        let budget = PromptBudget::new(
            NonZeroU32::new(3).unwrap(),
            None,
            Arc::new(Clock::default()),
        );
        let request = budget.admit().unwrap();
        let abort = request.cancellation();
        budget.close();
        assert!(abort.load(Ordering::SeqCst));
        assert_eq!(budget.admit().err(), Some(Refusal::Stopped));
        drop(request);
        block_on(budget.join());
    }

    #[test]
    fn next_retry_cannot_cross_the_original_deadline() {
        let clock = Arc::new(Clock::default());
        let deadline = Deadline::at(MonotonicInstant::from_ticks(10));
        let budget = PromptBudget::new(NonZeroU32::new(3).unwrap(), Some(deadline), clock.clone());
        let request = budget.admit().unwrap();
        request.failed(500);
        drop(request);
        assert_eq!(budget.confirm_retry(500), Some(1));
        clock.0.store(10, Ordering::SeqCst);
        assert_eq!(budget.admit().err(), Some(Refusal::Stopped));
    }
}
