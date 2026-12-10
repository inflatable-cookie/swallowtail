//! Shared reap-guarded custody for host-materialized leases.

use crate::{BoxFuture, CleanupOutcome, HostServices, ReapGuardian, RuntimeFailure, ScopeId};
use futures_channel::oneshot;
use std::sync::Arc;
use std::sync::Mutex;
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;

pub(crate) struct GuardedLease {
    // Dropping the sender wakes the guardian before its task is handed back.
    release: oneshot::Sender<()>,
    guardian: ReapGuardian<(), CleanupOutcome>,
    guardian_failed: fn() -> SafeDiagnostic,
}

impl GuardedLease {
    pub(crate) async fn release(self) -> CleanupOutcome {
        drop(self.release);
        self.guardian
            .finish()
            .await
            .unwrap_or_else(|| CleanupOutcome::Failed((self.guardian_failed)()))
    }
}

pub(crate) enum HeldLease<S: ?Sized, L> {
    Explicit(Arc<S>, L),
    Guarded(Box<GuardedLease>),
}

impl<S: ?Sized, L> HeldLease<S, L> {
    pub(crate) async fn release(
        slot: &Mutex<Option<Self>>,
        release_explicit: impl FnOnce(Arc<S>, L) -> BoxFuture<'static, CleanupOutcome>,
    ) -> CleanupOutcome {
        let held = slot.lock_unpoisoned().take();
        match held {
            Some(Self::Explicit(service, lease)) => release_explicit(service, lease).await,
            Some(Self::Guarded(held)) => held.release().await,
            None => CleanupOutcome::NotApplicable,
        }
    }
}

pub(crate) struct MaterializationCustody {
    pub(crate) missing_task_message: &'static str,
    pub(crate) guardian_failed: fn() -> SafeDiagnostic,
}

pub(crate) type AcquireLeaseFn<L, E> = Box<dyn FnOnce() -> BoxFuture<'static, Result<L, E>> + Send>;
pub(crate) type ProjectLeaseFn<L, T, E> =
    Box<dyn FnOnce(&L) -> BoxFuture<'static, Result<T, E>> + Send>;
pub(crate) type ReleaseLeaseFn<L> = Box<dyn FnOnce(L) -> BoxFuture<'static, CleanupOutcome> + Send>;

pub(crate) struct LeaseLifecycle<L, T, E> {
    pub(crate) acquire: AcquireLeaseFn<L, E>,
    pub(crate) project: ProjectLeaseFn<L, T, E>,
    pub(crate) release: ReleaseLeaseFn<L>,
}

pub(crate) async fn guard_materialization<L, T, E>(
    services: &HostServices,
    scope: ScopeId,
    custody: MaterializationCustody,
    lifecycle: LeaseLifecycle<L, T, E>,
    map_host_error: impl Fn(RuntimeFailure) -> E + Send + 'static,
) -> Result<(T, GuardedLease), E>
where
    L: Send + 'static,
    T: Send + 'static,
    E: Send + 'static,
{
    let tasks = services.task().ok_or_else(|| {
        map_host_error(RuntimeFailure::new(SafeDiagnostic::new(
            "swallowtail.task.service_missing",
            custody.missing_task_message,
        )))
    })?;
    let reservation = tasks.reserve_reap(scope.clone()).map_err(&map_host_error)?;
    let (ready, output) = oneshot::channel();
    let (release, retained) = oneshot::channel();
    let guardian = ReapGuardian::arm(services, reservation, scope, move |()| {
        Box::pin(async move {
            if ready.is_canceled() {
                return CleanupOutcome::NotApplicable;
            }
            let lease = match (lifecycle.acquire)().await {
                Ok(lease) => lease,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return CleanupOutcome::NotApplicable;
                }
            };
            if ready.is_canceled() {
                return (lifecycle.release)(lease).await;
            }
            match (lifecycle.project)(&lease).await {
                Ok(value) => {
                    if ready.send(Ok(value)).is_ok() {
                        let _ = retained.await;
                    }
                    (lifecycle.release)(lease).await
                }
                Err(error) => {
                    let cleanup = (lifecycle.release)(lease).await;
                    let _ = ready.send(Err(error));
                    cleanup
                }
            }
        })
    })
    .map_err(&map_host_error)?;
    guardian.activate(());
    let held = GuardedLease {
        release,
        guardian,
        guardian_failed: custody.guardian_failed,
    };
    let result = output.await.unwrap_or_else(|_| {
        Err(map_host_error(RuntimeFailure::new((custody
            .guardian_failed)(
        ))))
    });
    match result {
        Ok(value) => Ok((value, held)),
        Err(error) => {
            let _ = held.release().await;
            Err(error)
        }
    }
}
