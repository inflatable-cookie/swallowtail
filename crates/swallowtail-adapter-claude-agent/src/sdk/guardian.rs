//! Host-owned guards that make termination and release unskippable.
//!
//! A caller deadline bounds the *public future*. Dropping that future at expiry
//! must not strand an acquired credential lease, a resolved resource, a running
//! sidecar, or a pump task, and it must not skip the host termination request.
//!
//! So the work that must still happen lives in a host task instead of in the
//! future the caller is waiting on. The task fires on whichever comes first, an
//! explicit signal or the caller's deadline, and does nothing at all once the
//! success path has claimed what it guards. Nothing here invents a duration:
//! the deadline is the caller's own, observed through the host `TimeService`.
//!
//! Claim and cleanup are one atomic choice made under a single lock; see
//! [`ledger`] for why three separate pieces of state cannot express it.

pub(crate) use cleanup::{CleanupReport, Cooperative, Owned};
pub(crate) use joins::{reserve_reap, spawn_reserved};
pub(crate) use ledger::Acquisitions;
pub(crate) use ledger::RecordingLease;
use ledger::{DeadlineFlag, GuardLedger};
pub(crate) use session_guardian::SessionGuardian;
use std::sync::{Arc, Mutex};

mod cleanup;
mod joins;
mod ledger;
mod session_guardian;

use swallowtail_runtime::{
    ControlPriority, Controlled, Deadline, DeadlineBound, HostServices, OneShotSignal, ReapedTask,
    RuntimeFailure, ScopeId, TaskReapReservation, race_with_controls,
};

/// Guards one open attempt: on the caller's deadline, or on an explicit
/// failure signal, it terminates whatever the open path had acquired and
/// releases the leases in contract order.
pub(crate) struct OpenGuard {
    ledger: Arc<GuardLedger>,
    signal: Arc<OneShotSignal>,
    deadline: Arc<DeadlineFlag>,
    /// Triggered when the ordered cleanup continuation has run to its end.
    cleaned: Arc<OneShotSignal>,
    /// Set once the guard task finished its ordered cleanup, so the failure
    /// path can report what the continuation actually observed instead of
    /// only whether it completed.
    report: Arc<Mutex<Option<cleanup::CleanupReport>>>,
    /// The guard's host task. Dropping the guard hands it back to the owning
    /// host instead of joining it on the dropping thread.
    task: ReapedTask,
}

impl OpenGuard {
    /// Arms the guard before the first acquisition, so nothing can be acquired
    /// outside its reach. The returned lease must be held by the open future
    /// itself: dropping it is what tells cleanup that no further acquisition
    /// can arrive.
    pub(crate) fn arm(
        services: &HostServices,
        reservation: Box<dyn TaskReapReservation>,
        scope: ScopeId,
        request_id: &str,
        deadline: Deadline,
    ) -> Result<(Self, RecordingLease), RuntimeFailure> {
        let (ledger, lease) = GuardLedger::new();
        let signal = OneShotSignal::new();
        let fired = Arc::new(DeadlineFlag::default());
        let guardian_request_id = request_id.to_owned();
        let time = services
            .time()
            .cloned()
            .expect("validated sidecar time service");
        let task_services = services.clone();
        let task_ledger = Arc::clone(&ledger);
        let task_signal = Arc::clone(&signal);
        let task_fired = Arc::clone(&fired);
        let cleaned = OneShotSignal::new();
        let task_cleaned = Arc::clone(&cleaned);
        let task_time = time.clone();
        let task_report = Arc::new(Mutex::new(None));
        let task_report_fill = Arc::clone(&task_report);
        let task = joins::spawn_reserved(
            services,
            reservation,
            Box::pin(async move {
                let mut expiry = time.wait_until(deadline);
                let released = race_with_controls(
                    task_signal.future(),
                    None,
                    Some(&mut expiry),
                    ControlPriority::WorkFirst,
                )
                .await;
                if matches!(released, Controlled::Deadline) {
                    task_fired.set();
                }
                // One atomic choice: either open already owns what it
                // acquired, or this guard does.
                if !task_ledger.begin_cleanup() {
                    task_cleaned.trigger();
                    return;
                }
                let acquired = task_ledger.take_for_cleanup().await;
                let bounded = DeadlineBound::new(task_time, deadline);
                // No readiness was reached, so there is no agreed protocol
                // state to close cooperatively: the guardian goes straight
                // to the host termination request and the ordered release.
                let report = cleanup::run(
                    acquired,
                    &task_services,
                    &bounded,
                    &guardian_request_id,
                    Cooperative::None,
                )
                .await;
                *task_report_fill
                    .lock()
                    .expect("SDK open-guard report lock poisoned") = Some(report);
                task_cleaned.trigger();
            }),
        )?;
        Ok((
            Self {
                ledger,
                signal,
                deadline: fired,
                cleaned,
                report: task_report,
                task: ReapedTask::new(services, scope, task),
            },
            lease,
        ))
    }

    pub(crate) fn ledger(&self) -> &Arc<GuardLedger> {
        &self.ledger
    }

    /// Reports whether the caller's deadline, rather than a failure, released
    /// this guard.
    pub(crate) fn deadline_fired(&self) -> bool {
        self.deadline.fired()
    }

    /// Takes ownership back on the success path. `None` means cleanup won the
    /// transition, so open must not report success. The guard task then exits
    /// without touching anything when a claim succeeds.
    pub(crate) fn claim(&self) -> Option<Acquisitions> {
        let acquired = self.ledger.claim();
        if acquired.is_some() {
            self.signal.trigger();
        }
        acquired
    }

    /// Releases the guard on a failure path and waits, inside the caller's
    /// bound, for its ordered cleanup to finish. `Some(report)` carries what
    /// the ordered continuation observed; `None` means unconfirmed, and the
    /// guard still owns the whole ordered sequence.
    ///
    /// The handle is joined or, at expiry, handed to its owning host. Neither
    /// outcome changes the answer: only the ordered cleanup's own completion
    /// signal is cleanup evidence.
    pub(crate) async fn fire(&self, bounded: &DeadlineBound) -> Option<cleanup::CleanupReport> {
        self.signal.trigger();
        let cleaned = bounded.run(self.cleaned.future()).await.is_some();
        let _ = self.task.join_within(bounded).await;
        if cleaned {
            self.report
                .lock()
                .expect("SDK open-guard report lock poisoned")
                .take()
        } else {
            None
        }
    }
}

/// Dropping the guard starts its cleanup, then hands the task over. It is
/// never a synchronous join.
///
/// A caller that cancels `open_session` after one pending acquisition poll drops
/// this guard while its task is still armed and still owns whatever the open
/// path had acquired. Cancellation is not the caller's deadline: waiting for
/// that deadline to arrive would leave a credential and a working resource held
/// for the rest of the open budget, which Contract 019 forbids. So the guard
/// releases its own cleanup signal here, before handing the task to the owning
/// host, and the ordered continuation starts immediately.
///
/// Triggering is safe on every path. A guard whose open already claimed has
/// moved the ledger to `Claimed`, so its task observes the signal, finds
/// nothing to clean, and ends. Cleanup still takes the ledger only after the
/// open future's recording lease is dropped, so a release can never precede
/// settlement of what was acquired.
impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.signal.trigger();
    }
}
