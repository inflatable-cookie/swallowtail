use futures_channel::oneshot;
use std::thread;
use std::time::{Duration, Instant};
use swallowtail_runtime::{
    BoxFuture, Deadline, DeadlineObservation, MonotonicInstant, TimeService,
};

#[derive(Clone)]
pub(super) struct ThreadServices {
    origin: Instant,
}

impl ThreadServices {
    pub(super) fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }

    pub(super) fn deadline_after(&self, duration: Duration) -> Deadline {
        Deadline::at(self.now().saturating_add_duration(duration))
    }
}

impl TimeService for ThreadServices {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant::from_ticks(
            u64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(u64::MAX),
        )
    }

    fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
        let now = self.now().ticks();
        let wait = deadline.instant().ticks().saturating_sub(now);
        if wait == 0 {
            return Box::pin(async move { DeadlineObservation::new(deadline, deadline.instant()) });
        }
        let (sender, receiver) = oneshot::channel();
        thread::spawn(move || {
            thread::sleep(Duration::from_nanos(wait));
            let _ = sender.send(());
        });
        Box::pin(async move {
            let _ = receiver.await;
            DeadlineObservation::new(deadline, deadline.instant())
        })
    }
}
