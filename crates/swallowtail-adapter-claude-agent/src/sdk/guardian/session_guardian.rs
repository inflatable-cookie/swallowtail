//! The enclosing guardian for one session's whole cleanup continuation.
//!
//! The guardian task is started **before the session takes any effect**, under
//! the reap reservation `open_session` pre-admitted. Nothing about activating it
//! later is fallible: close moves the owned set into a slot and triggers a
//! signal. That matters because the fallible part of starting host work is
//! creating the worker, and a worker creation that fails after the session holds
//! a live pump, process, and two leases would drop them outside any ordered
//! continuation. Reserving capacity does not make worker creation infallible, so
//! the creation itself is moved ahead of every effect.
//!
//! Activation hands the guardian the connection, the sidecar process, the pump,
//! any remaining turn-deadline task, and both leases at once, and the guardian
//! runs the single ordered continuation in [`super::cleanup`].
//!
//! The caller waits for that continuation inside its own cleanup deadline. Every
//! way that wait can end without the continuation finishing — expiry, caller
//! cancellation, or the runtime rejecting the public cleanup future before it is
//! ever polled — transfers *this guardian* through the held reservation. It
//! never transfers the pump on its own, never releases a lease around work that
//! is still live, and never reports a stronger cleanup outcome than the host
//! observed. `AcceptedForReap` says only that the host took ownership of the
//! remaining continuation.

use super::cleanup::{self, CleanupReport, Cooperative, Owned};
use swallowtail_runtime::{
    BoxFuture, Deadline, DeadlineBound, HostServices, ReapGuardian, RuntimeFailure, ScopeId,
    TaskReapReservation,
};

/// One activation: everything the guardian must clean up, and how.
struct CleanupWork {
    owned: Owned,
    cooperative: Cooperative,
    deadline: Deadline,
}

/// One host-owned task that owns everything a closing session still holds.
pub(crate) struct SessionGuardian {
    inner: ReapGuardian<CleanupWork, CleanupReport>,
}

impl SessionGuardian {
    /// Starts the guardian task before the session acquires anything.
    ///
    /// Only this call can fail, and it fails while the operation still owns
    /// nothing: no credential, no working resource, no sidecar process, no
    /// pump, and no provider contact. After it returns, activation is
    /// infallible.
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(crate) fn arm(
        services: &HostServices,
        reservation: Box<dyn TaskReapReservation>,
        scope: ScopeId,
        request_id: &str,
    ) -> Result<Self, RuntimeFailure> {
        let time = services
            .time()
            .cloned()
            .expect("validated sidecar time service");
        let task_services = services.clone();
        let request_id = request_id.to_owned();
        let inner = ReapGuardian::arm(
            services,
            reservation,
            scope,
            move |work: CleanupWork| -> BoxFuture<'static, CleanupReport> {
                Box::pin(async move {
                    let bounded = DeadlineBound::new(time, work.deadline);
                    cleanup::run(
                        work.owned,
                        &task_services,
                        &bounded,
                        &request_id,
                        work.cooperative,
                    )
                    .await
                })
            },
        )?;
        Ok(Self { inner })
    }

    /// Hands the guardian the whole owned set. Infallible by construction.
    pub(crate) fn activate(&self, owned: Owned, cooperative: Cooperative, deadline: Deadline) {
        self.inner.activate(CleanupWork {
            owned,
            cooperative,
            deadline,
        });
    }

    /// Waits for the ordered continuation inside the caller's bound.
    ///
    /// `Some(report)` means every stage ran, in order, and the outcome may be
    /// decided from what the host actually observed. `None` means the caller's
    /// deadline arrived first: the guardian was handed to its owning host and
    /// still owns the process, the pump, and both leases, so the caller reports
    /// unconfirmed cleanup without waiting.
    pub(crate) async fn settle(&self, bounded: &DeadlineBound) -> Option<CleanupReport> {
        self.inner.settle(bounded).await
    }
}
