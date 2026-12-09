use super::support;
use crate::{EndpointDescriptor, EndpointPreset};
use futures_channel::oneshot;
use futures_executor::block_on;
use futures_util::future::{Either, join, select};
use std::future::{Future, pending, poll_fn};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::Duration;
use swallowtail_core::EndpointAudience;
use swallowtail_runtime::{
    BlockingJob, BlockingWorkService, BoxFuture, CleanupOutcome, CredentialLease, CredentialRef,
    CredentialService, Deadline, DeadlineObservation, EndpointRef, ModelCatalogRequest,
    MonotonicInstant, NetworkGrant, NetworkPolicyService, RequestId, RuntimeFailure, ScopeId,
    SecretLease, TerminalStatus, TimeService,
};

const KIMI_BASE: &str = "https://api.moonshot.ai/v1";
const CALLER_LIMIT: Deadline = Deadline::at(MonotonicInstant::from_ticks(50_000_000));

#[derive(Clone, Default)]
struct ManualClock(Arc<ClockState>);

#[derive(Default)]
struct ClockState {
    ticks: AtomicU64,
    waiters: Mutex<Vec<Waker>>,
}

impl ManualClock {
    fn advance_to(&self, deadline: Deadline) {
        self.0
            .ticks
            .store(deadline.instant().ticks(), Ordering::SeqCst);
        let waiters = std::mem::take(
            &mut *self
                .0
                .waiters
                .lock()
                .expect("manual clock waiters lock poisoned"),
        );
        for waiter in waiters {
            waiter.wake();
        }
    }
}

impl TimeService for ManualClock {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant::from_ticks(self.0.ticks.load(Ordering::SeqCst))
    }

    fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
        let clock = self.clone();
        Box::pin(poll_fn(move |context| {
            let mut waiters = clock
                .0
                .waiters
                .lock()
                .expect("manual clock waiters lock poisoned");
            let now = clock.now();
            if now >= deadline.instant() {
                Poll::Ready(DeadlineObservation::new(deadline, now))
            } else {
                if !waiters
                    .iter()
                    .any(|existing| existing.will_wake(context.waker()))
                {
                    waiters.push(context.waker().clone());
                }
                Poll::Pending
            }
        }))
    }
}

async fn bounded<F: Future>(watchdog: &dyn TimeService, work: F) -> F::Output {
    let limit = Deadline::at(
        watchdog
            .now()
            .saturating_add_duration(Duration::from_secs(5)),
    );
    match select(std::pin::pin!(work), watchdog.wait_until(limit)).await {
        Either::Left((result, _)) => result,
        Either::Right(_) => panic!("fixture did not settle"),
    }
}

#[derive(Clone, Copy)]
enum Stage {
    Network,
    Credential,
}

struct Pause {
    entered: Mutex<Option<oneshot::Sender<()>>>,
    dropped: Arc<AtomicBool>,
}

struct ObserveDrop(Arc<AtomicBool>);

impl Drop for ObserveDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl Pause {
    fn stall<T: Send + 'static>(&self) -> BoxFuture<'static, T> {
        let entered = self
            .entered
            .lock()
            .unwrap()
            .take()
            .expect("attempt runs once");
        let dropped = ObserveDrop(self.dropped.clone());
        Box::pin(async move {
            let _dropped = dropped;
            entered.send(()).expect("fixture waits for the stage");
            pending().await
        })
    }
}

impl NetworkPolicyService for Pause {
    fn authorize(
        &self,
        _scope: ScopeId,
        _endpoint: EndpointRef,
        _audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<NetworkGrant, RuntimeFailure>> {
        self.stall()
    }
}

impl CredentialService for Pause {
    fn acquire(
        &self,
        _scope: ScopeId,
        _reference: CredentialRef,
        _audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        self.stall()
    }

    fn release(&self, _lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        panic!("pending acquisition issued no lease");
    }
}

struct NoTransport;

impl BlockingWorkService for NoTransport {
    fn run(
        &self,
        _scope: ScopeId,
        _job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        panic!("the interrupted access stage must prevent transport");
    }
}

struct StalledFixture {
    fixture: support::Fixture,
    watchdog: Arc<dyn TimeService>,
    clock: ManualClock,
    entered: oneshot::Receiver<()>,
    stopped: Arc<AtomicBool>,
}

fn stalled(stage: Stage) -> StalledFixture {
    let (entered, observed) = oneshot::channel();
    let stopped = Arc::new(AtomicBool::new(false));
    let pause = Arc::new(Pause {
        entered: Mutex::new(Some(entered)),
        dropped: stopped.clone(),
    });
    let credentials: Arc<dyn CredentialService> = match stage {
        Stage::Network => Arc::new(support::FixtureCredentials::new("api.moonshot.ai")),
        Stage::Credential => pause.clone(),
    };
    let mut fixture = support::prepare_with_credentials(
        EndpointDescriptor::new(EndpointPreset::KimiPlatform, KIMI_BASE).unwrap(),
        KIMI_BASE,
        Some(credentials),
    );
    if matches!(stage, Stage::Network) {
        fixture.services = fixture.services.with_network(pause);
    }
    let clock = ManualClock::default();
    let watchdog = fixture.services.time().unwrap().clone();
    fixture.services = fixture
        .services
        .with_time(Arc::new(clock.clone()))
        .with_blocking_work(Arc::new(NoTransport));
    StalledFixture {
        fixture,
        watchdog,
        clock,
        entered: observed,
        stopped,
    }
}

#[test]
fn cancellation_and_close_interrupt_pending_run_access() {
    block_on(async {
        for stage in [Stage::Network, Stage::Credential] {
            for close in [false, true] {
                let StalledFixture {
                    fixture,
                    watchdog,
                    entered,
                    stopped,
                    ..
                } = stalled(stage);
                let mut handle = fixture
                    .run("kimi-k3", "cancel-access", None)
                    .start_run(fixture.services.clone())
                    .await
                    .unwrap();
                let terminal = handle.take_terminal_outcome().unwrap();
                bounded(watchdog.as_ref(), entered).await.unwrap();
                let handle = if close {
                    assert_eq!(
                        bounded(watchdog.as_ref(), handle.close()).await,
                        CleanupOutcome::Clean
                    );
                    None
                } else {
                    handle.cancellation().request().await.unwrap();
                    Some(handle)
                };
                let terminal = bounded(watchdog.as_ref(), terminal).await;
                assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
                assert_eq!(terminal.cleanup(), &CleanupOutcome::NotApplicable);
                assert!(terminal.provider_cancellation().is_none());
                assert!(stopped.load(Ordering::SeqCst));
                if let Some(handle) = handle {
                    assert_eq!(
                        bounded(watchdog.as_ref(), handle.close()).await,
                        CleanupOutcome::Clean
                    );
                }
            }
        }
    });
}

#[test]
fn deadline_interrupts_pending_run_access() {
    block_on(async {
        for stage in [Stage::Network, Stage::Credential] {
            let StalledFixture {
                fixture,
                watchdog,
                clock,
                entered,
                stopped,
            } = stalled(stage);
            let mut handle = fixture
                .run("kimi-k3", "timed-access", Some(CALLER_LIMIT))
                .start_run(fixture.services.clone())
                .await
                .unwrap();
            bounded(watchdog.as_ref(), entered).await.unwrap();
            clock.advance_to(CALLER_LIMIT);
            let terminal =
                bounded(watchdog.as_ref(), handle.take_terminal_outcome().unwrap()).await;
            assert_eq!(terminal.status(), &TerminalStatus::TimedOut);
            assert_eq!(terminal.cleanup(), &CleanupOutcome::NotApplicable);
            assert!(stopped.load(Ordering::SeqCst));
            assert_eq!(
                bounded(watchdog.as_ref(), handle.close()).await,
                CleanupOutcome::Clean
            );
        }
    });
}

#[test]
fn deadline_interrupts_pending_catalogue_access() {
    block_on(async {
        let default_limit = Deadline::at(MonotonicInstant::from_ticks(10_000_000_000));
        for stage in [Stage::Network, Stage::Credential] {
            for deadline in [None, Some(CALLER_LIMIT)] {
                let StalledFixture {
                    fixture,
                    watchdog,
                    clock,
                    entered,
                    stopped,
                } = stalled(stage);
                let mut request =
                    ModelCatalogRequest::new(RequestId::new("timed-catalogue").unwrap());
                if let Some(deadline) = deadline {
                    request = request.with_deadline(deadline);
                }
                let catalogue = fixture.chat.prepare_catalogue(request).unwrap();
                let (result, ()) = bounded(
                    watchdog.as_ref(),
                    join(catalogue.list_models(fixture.services.clone()), async {
                        entered.await.unwrap();
                        clock.advance_to(deadline.unwrap_or(default_limit));
                    }),
                )
                .await;
                assert!(
                    result
                        .unwrap_err()
                        .diagnostic()
                        .code()
                        .ends_with("catalogue_timed_out")
                );
                assert!(stopped.load(Ordering::SeqCst));
            }
        }
    });
}

struct RacingCredential {
    clock: ManualClock,
    finish_acquire: Mutex<Option<oneshot::Receiver<()>>>,
    release_started: Mutex<Option<oneshot::Sender<()>>>,
    finish_release: Mutex<Option<oneshot::Receiver<()>>>,
}

impl CredentialService for RacingCredential {
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        let clock = self.clock.clone();
        let wait = self.finish_acquire.lock().unwrap().take().unwrap();
        Box::pin(async move {
            wait.await.unwrap();
            clock.advance_to(CALLER_LIMIT);
            Ok(CredentialLease::Secret(SecretLease::new(
                scope,
                reference,
                b"fixture-race".to_vec(),
                audience,
            )))
        })
    }

    fn release(&self, lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        let entered = self.release_started.lock().unwrap().take().unwrap();
        let wait = self.finish_release.lock().unwrap().take().unwrap();
        Box::pin(async move {
            entered.send(()).unwrap();
            wait.await.unwrap();
            drop(lease);
            CleanupOutcome::Clean
        })
    }
}

#[test]
fn deadline_racing_a_returned_lease_waits_for_its_release() {
    block_on(async {
        let clock = ManualClock::default();
        let (finish_acquire, acquisition) = oneshot::channel();
        let (release_started, releasing) = oneshot::channel();
        let (finish_release, release) = oneshot::channel();
        let fake = Arc::new(RacingCredential {
            clock: clock.clone(),
            finish_acquire: Mutex::new(Some(acquisition)),
            release_started: Mutex::new(Some(release_started)),
            finish_release: Mutex::new(Some(release)),
        });
        let fixture = support::prepare_with_credentials(
            EndpointDescriptor::new(EndpointPreset::KimiPlatform, KIMI_BASE).unwrap(),
            KIMI_BASE,
            Some(fake),
        );
        let run = fixture.run("kimi-k3", "racing-acquire", Some(CALLER_LIMIT));
        let watchdog = fixture.services.time().unwrap().clone();
        let services = fixture
            .services
            .with_time(Arc::new(clock))
            .with_blocking_work(Arc::new(NoTransport));
        let mut handle = run.start_run(services).await.unwrap();
        let mut terminal = handle.take_terminal_outcome().unwrap();
        finish_acquire.send(()).unwrap();
        bounded(watchdog.as_ref(), releasing).await.unwrap();
        assert!(futures_util::poll!(&mut terminal).is_pending());
        finish_release.send(()).unwrap();
        let terminal = bounded(watchdog.as_ref(), terminal).await;
        assert_eq!(terminal.status(), &TerminalStatus::TimedOut);
        assert_eq!(terminal.cleanup(), &CleanupOutcome::Clean);
        assert_eq!(
            bounded(watchdog.as_ref(), handle.close()).await,
            CleanupOutcome::Clean
        );
    });
}
