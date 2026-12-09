//! One shared budget for the steps of a child-process teardown.
//!
//! Teardown steps (stop, force-stop, reap, join) are host futures that a
//! refusing or hung host can leave pending forever. A [`TeardownTimer`] gives
//! a whole sequence of such steps one shared budget measured on the host
//! clock, so the first step that overruns it ends the sequence rather than the
//! caller.
//!
//! A host without a [`TimeService`] still gets a bounded teardown: the fallback
//! is a parked thread that wakes the waiting task once the grace elapses. It
//! never spins the polling thread and never depends on the blocking pool, so a
//! saturated pool cannot delay it.

#![deny(missing_docs)]

use crate::{BoxFuture, Deadline, DeadlineObservation, HostServices, TimeService};
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

/// Wall-clock grace a host with no [`TimeService`] gives one teardown.
const FALLBACK_GRACE: Duration = Duration::from_millis(100);

/// Shared lazy budget for a sequence of teardown steps.
///
/// The budget starts when the first step is found pending, not when the timer
/// is built. Once it is spent, every later step still gets one poll, so an
/// already-complete step is observed, and is then reported as timed out.
pub struct TeardownTimer {
    time: Option<Arc<dyn TimeService>>,
    budget: Duration,
    cap: Option<Deadline>,
    wait: Option<BoxFuture<'static, DeadlineObservation>>,
    fallback: Option<ParkedTimer>,
    exhausted: bool,
}

impl TeardownTimer {
    /// Creates a timer with `budget` on the host clock, if the host has one.
    #[must_use]
    pub fn new(time: Option<Arc<dyn TimeService>>, budget: Duration) -> Self {
        Self {
            time,
            budget,
            cap: None,
            wait: None,
            fallback: None,
            exhausted: false,
        }
    }

    /// Creates a timer from the host services' clock.
    #[must_use]
    pub fn from_services(services: &HostServices, budget: Duration) -> Self {
        Self::new(services.time().cloned(), budget)
    }

    /// Ends the budget no later than `cap`, whichever of the two comes first.
    #[must_use]
    pub fn capped_by(mut self, cap: Option<Deadline>) -> Self {
        self.cap = cap;
        self
    }

    /// Reports whether the host supplied a clock to measure the budget.
    #[must_use]
    pub fn has_clock(&self) -> bool {
        self.time.is_some()
    }

    /// Runs one teardown step against the shared budget. `None` means the
    /// budget ran out first, which is never evidence about the step's result.
    pub async fn race<T>(&mut self, step: impl Future<Output = T>) -> Option<T> {
        let mut step = pin!(step);
        poll_fn(|context| {
            if let Poll::Ready(value) = step.as_mut().poll(context) {
                return Poll::Ready(Some(value));
            }
            if self.poll_exhausted(context) {
                Poll::Ready(None)
            } else {
                Poll::Pending
            }
        })
        .await
    }

    fn poll_exhausted(&mut self, context: &mut Context<'_>) -> bool {
        if self.exhausted {
            return true;
        }
        if let Some(time) = self.time.as_deref() {
            let (budget, cap) = (self.budget, self.cap);
            let wait = self.wait.get_or_insert_with(|| {
                let budget_at = time.now().saturating_add_duration(budget);
                let target = cap.map_or(budget_at, |cap| cap.instant().min(budget_at));
                time.wait_until(Deadline::at(target))
            });
            if wait.as_mut().poll(context).is_ready() {
                self.wait = None;
                self.exhausted = true;
            }
            return self.exhausted;
        }
        let fallback = self
            .fallback
            .get_or_insert_with(|| ParkedTimer::start(FALLBACK_GRACE));
        if fallback.poll_elapsed(context) {
            self.exhausted = true;
        }
        self.exhausted
    }
}

/// A one-shot wall-clock timer that waits on a parked thread.
///
/// Spawning the thread can fail; a timer that cannot start counts as already
/// elapsed, so a teardown never waits without a bound.
struct ParkedTimer {
    shared: Arc<ParkedShared>,
    thread: Option<Thread>,
}

#[derive(Default)]
struct ParkedShared {
    elapsed: AtomicBool,
    released: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl ParkedTimer {
    fn start(grace: Duration) -> Self {
        let shared = Arc::new(ParkedShared::default());
        let worker = Arc::clone(&shared);
        let spawned = thread::Builder::new()
            .name("swallowtail-teardown-timer".to_owned())
            .spawn(move || {
                let end = Instant::now() + grace;
                loop {
                    if worker.released.load(Ordering::SeqCst) {
                        return;
                    }
                    let now = Instant::now();
                    if now >= end {
                        break;
                    }
                    thread::park_timeout(end - now);
                }
                worker.elapsed.store(true, Ordering::SeqCst);
                if let Some(waker) = worker
                    .waker
                    .lock()
                    .expect("teardown timer waker lock poisoned")
                    .take()
                {
                    waker.wake();
                }
            });
        match spawned {
            Ok(handle) => Self {
                shared,
                thread: Some(handle.thread().clone()),
            },
            Err(_) => {
                shared.elapsed.store(true, Ordering::SeqCst);
                Self {
                    shared,
                    thread: None,
                }
            }
        }
    }

    fn poll_elapsed(&mut self, context: &mut Context<'_>) -> bool {
        if self.shared.elapsed.load(Ordering::SeqCst) {
            return true;
        }
        *self
            .shared
            .waker
            .lock()
            .expect("teardown timer waker lock poisoned") = Some(context.waker().clone());
        // The thread can finish between the first check and the registration.
        self.shared.elapsed.load(Ordering::SeqCst)
    }
}

impl Drop for ParkedTimer {
    fn drop(&mut self) {
        self.shared.released.store(true, Ordering::SeqCst);
        if let Some(thread) = &self.thread {
            thread.unpark();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MonotonicInstant;
    use std::future::{pending, ready};

    /// Clock whose every wait has already been reached.
    struct PastClock;

    impl TimeService for PastClock {
        fn now(&self) -> MonotonicInstant {
            MonotonicInstant::from_ticks(0)
        }

        fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
            Box::pin(ready(DeadlineObservation::new(
                deadline,
                MonotonicInstant::from_ticks(u64::MAX),
            )))
        }
    }

    /// Clock that records the wait it was asked for and never reaches it.
    #[derive(Default)]
    struct RecordingClock {
        waited: Mutex<Vec<Deadline>>,
    }

    impl TimeService for RecordingClock {
        fn now(&self) -> MonotonicInstant {
            MonotonicInstant::from_ticks(1_000)
        }

        fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
            self.waited.lock().expect("waited lock").push(deadline);
            Box::pin(pending())
        }
    }

    /// Blocks the test thread on `future`, waking through thread unpark.
    fn block_on<F: Future>(future: F) -> F::Output {
        struct Unpark(Thread);
        impl std::task::Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Unpark(thread::current())));
        let mut context = Context::from_waker(&waker);
        let mut future = pin!(future);
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
            thread::park();
        }
    }

    #[test]
    fn a_ready_step_is_returned_without_arming_the_budget() {
        let clock = Arc::new(RecordingClock::default());
        let mut timer = TeardownTimer::new(Some(clock.clone()), Duration::from_millis(500));
        assert_eq!(block_on(timer.race(ready(9))), Some(9));
        assert!(clock.waited.lock().expect("waited lock").is_empty());
    }

    #[test]
    fn a_pending_step_times_out_on_the_host_clock() {
        let mut timer = TeardownTimer::new(Some(Arc::new(PastClock)), Duration::from_millis(500));
        assert_eq!(block_on(timer.race(pending::<()>())), None);
    }

    #[test]
    fn a_spent_budget_still_observes_an_already_complete_step() {
        let mut timer = TeardownTimer::new(Some(Arc::new(PastClock)), Duration::from_millis(500));
        assert_eq!(block_on(timer.race(pending::<()>())), None);
        assert_eq!(block_on(timer.race(ready(4))), Some(4));
        assert_eq!(block_on(timer.race(pending::<()>())), None);
    }

    #[test]
    fn the_cap_shortens_the_budget() {
        let clock = Arc::new(RecordingClock::default());
        let cap = Deadline::at(MonotonicInstant::from_ticks(1_200));
        let mut timer =
            TeardownTimer::new(Some(clock.clone()), Duration::from_secs(1)).capped_by(Some(cap));
        let mut step = pin!(timer.race(pending::<()>()));
        let mut context = Context::from_waker(Waker::noop());
        assert!(step.as_mut().poll(&mut context).is_pending());
        assert_eq!(*clock.waited.lock().expect("waited lock"), vec![cap]);
    }

    #[test]
    fn without_a_clock_a_hung_step_is_bounded_by_a_parked_thread() {
        let mut timer = TeardownTimer::new(None, Duration::from_millis(500));
        assert!(!timer.has_clock());
        let started = Instant::now();
        assert_eq!(block_on(timer.race(pending::<()>())), None);
        let waited = started.elapsed();
        assert!(waited >= FALLBACK_GRACE, "ended early: {waited:?}");
        assert!(waited < Duration::from_secs(5), "ran long: {waited:?}");
    }

    #[test]
    fn without_a_clock_a_late_step_still_completes_inside_the_grace() {
        let (sender, receiver) = futures_channel::oneshot::channel::<u8>();
        let finisher = thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            let _ = sender.send(3);
        });
        let mut timer = TeardownTimer::new(None, Duration::from_millis(500));
        assert_eq!(block_on(timer.race(receiver)), Some(Ok(3)));
        finisher.join().expect("finisher thread");
    }
}
