//! Shared mechanics for materializing one attachment as bounded bytes.
//!
//! Every adapter that sends an attachment inline runs the same sequence:
//! resolve the host services, reserve cleanup custody, materialize a file
//! lease, read it on the blocking pool under a byte bound, and release it when
//! the operation is done. Adapters map [`AttachmentMaterializationFailure`]
//! to their provider codes and messages at the boundary.

use super::{AttachmentDescriptor, AttachmentReadFailure, read_bounded_attachment};
use crate::{
    AttachmentFileLease, AttachmentService, BlockingJob, BlockingWorkService, CleanupOutcome,
    HostServices, ReapGuardian, RuntimeFailure, ScopeId,
};
use futures_channel::oneshot;
use std::sync::{Arc, Mutex};
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;

/// Why an attachment could not be materialized as bounded bytes.
#[derive(Debug)]
pub enum AttachmentMaterializationFailure {
    /// The host provides no attachment service.
    AttachmentServiceUnavailable,
    /// The host provides no blocking-work service to read the file on.
    BlockingWorkUnavailable,
    /// A host service refused the attachment or its blocking read.
    Host(RuntimeFailure),
    /// The materialized file could not be read within the bound.
    Read(AttachmentReadFailure),
    /// The blocking read completed without producing bytes.
    NoBytes,
}

/// A materialized attachment whose file lease is released exactly once.
///
/// Clones share one lease, so an adapter can keep a handle for cleanup while
/// the request holds another. The first [`release`](Self::release) takes the
/// lease and later calls report [`CleanupOutcome::NotApplicable`].
/// Handles returned by [`materialize_bounded_attachment`] also release the
/// lease through the selected host when the last handle is dropped.
#[derive(Clone, Default)]
pub struct SharedAttachmentMaterialization(Arc<Mutex<Option<HeldAttachment>>>);

impl std::fmt::Debug for SharedAttachmentMaterialization {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The lease names a host file, so Debug output stays opaque.
        formatter.write_str("SharedAttachmentMaterialization { .. }")
    }
}

enum HeldAttachment {
    Explicit(Arc<dyn AttachmentService>, AttachmentFileLease),
    Guarded(Box<GuardedAttachment>),
}

struct GuardedAttachment {
    // Dropping the sender wakes the guardian before its task is handed back.
    release: oneshot::Sender<()>,
    guardian: ReapGuardian<(), CleanupOutcome>,
}

impl GuardedAttachment {
    async fn release(self) -> CleanupOutcome {
        drop(self.release);
        self.guardian
            .finish()
            .await
            .unwrap_or_else(|| CleanupOutcome::Failed(guardian_failed()))
    }
}

impl SharedAttachmentMaterialization {
    /// Holds one materialized lease for the service that issued it.
    /// The caller owns the awaited release of this already-acquired lease.
    #[must_use]
    pub fn new(service: Arc<dyn AttachmentService>, lease: AttachmentFileLease) -> Self {
        Self(Arc::new(Mutex::new(Some(HeldAttachment::Explicit(
            service, lease,
        )))))
    }

    /// Releases the held lease, if no earlier release already took it.
    pub async fn release(&self) -> CleanupOutcome {
        let held = self.0.lock_unpoisoned().take();
        match held {
            Some(HeldAttachment::Explicit(service, lease)) => service.release_file(lease).await,
            Some(HeldAttachment::Guarded(held)) => held.release().await,
            None => CleanupOutcome::NotApplicable,
        }
    }
}

/// Materializes one attachment and returns its bytes, which never exceed
/// `maximum_bytes`, together with the lease that must be released afterwards.
///
/// The selected host must reserve reap custody before acquisition. The host
/// task owns the lease through acquisition, blocking read and release, so
/// abandoning this future or a pending release transfers cleanup to the host.
/// Every read failure awaits release before returning.
///
/// # Errors
///
/// Returns the first refusal in the order described on
/// [`AttachmentMaterializationFailure`].
pub async fn materialize_bounded_attachment(
    services: &HostServices,
    scope: ScopeId,
    descriptor: AttachmentDescriptor,
    maximum_bytes: u64,
) -> Result<(Vec<u8>, SharedAttachmentMaterialization), AttachmentMaterializationFailure> {
    let service = services
        .attachment()
        .cloned()
        .ok_or(AttachmentMaterializationFailure::AttachmentServiceUnavailable)?;
    let blocking_work = services
        .blocking_work()
        .cloned()
        .ok_or(AttachmentMaterializationFailure::BlockingWorkUnavailable)?;
    let tasks = services.task().ok_or_else(|| {
        AttachmentMaterializationFailure::Host(RuntimeFailure::new(SafeDiagnostic::new(
            "swallowtail.task.service_missing",
            "Attachment materialization requires a host task service",
        )))
    })?;
    let reservation = tasks
        .reserve_reap(scope.clone())
        .map_err(AttachmentMaterializationFailure::Host)?;
    let (ready, bytes) = oneshot::channel();
    let (release, retained) = oneshot::channel();
    let guardian = ReapGuardian::arm(services, reservation, scope.clone(), move |()| {
        Box::pin(async move {
            if ready.is_canceled() {
                return CleanupOutcome::NotApplicable;
            }
            let lease = match service.materialize_file(scope.clone(), descriptor).await {
                Ok(lease) => lease,
                Err(error) => {
                    let _ = ready.send(Err(AttachmentMaterializationFailure::Host(error)));
                    return CleanupOutcome::NotApplicable;
                }
            };
            if ready.is_canceled() {
                return service.release_file(lease).await;
            }
            match read_materialized(blocking_work.as_ref(), scope, &lease, maximum_bytes).await {
                Ok(bytes) => {
                    if ready.send(Ok(bytes)).is_ok() {
                        let _ = retained.await;
                    }
                    service.release_file(lease).await
                }
                Err(error) => {
                    let cleanup = service.release_file(lease).await;
                    let _ = ready.send(Err(error));
                    cleanup
                }
            }
        })
    })
    .map_err(AttachmentMaterializationFailure::Host)?;
    guardian.activate(());
    let held = GuardedAttachment { release, guardian };
    let result = bytes.await.unwrap_or_else(|_| {
        Err(AttachmentMaterializationFailure::Host(RuntimeFailure::new(
            guardian_failed(),
        )))
    });
    match result {
        Ok(bytes) => {
            let held = HeldAttachment::Guarded(Box::new(held));
            Ok((
                bytes,
                SharedAttachmentMaterialization(Arc::new(Mutex::new(Some(held)))),
            ))
        }
        Err(error) => {
            let _ = held.release().await;
            Err(error)
        }
    }
}

fn guardian_failed() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.attachment.guardian_failed",
        "Attachment materialization and cleanup task did not finish cleanly",
    )
}

async fn read_materialized(
    blocking_work: &dyn BlockingWorkService,
    scope: ScopeId,
    lease: &AttachmentFileLease,
    maximum_bytes: u64,
) -> Result<Vec<u8>, AttachmentMaterializationFailure> {
    let path = lease.file().as_driver_value().to_owned();
    let output = Arc::new(Mutex::new(None));
    let job_output = Arc::clone(&output);
    let job = Box::new(move || {
        let read = read_bounded_attachment(&path, maximum_bytes);
        *job_output.lock_unpoisoned() = Some(read);
        Ok(())
    }) as BlockingJob;
    blocking_work
        .run(scope, job)
        .await
        .map_err(AttachmentMaterializationFailure::Host)?;
    output
        .lock_unpoisoned()
        .take()
        .ok_or(AttachmentMaterializationFailure::NoBytes)?
        .map_err(AttachmentMaterializationFailure::Read)
}

#[cfg(test)]
mod tests {
    use super::{AttachmentMaterializationFailure, materialize_bounded_attachment};
    use crate::reap_guardian::test_support::ManualTasks;
    use crate::{
        AttachmentDescriptor, AttachmentFileLease, AttachmentRef, AttachmentRole,
        AttachmentService, BlockingJob, BlockingWorkService, BoxFuture, CleanupOutcome,
        HostServices, MaterializedFileRef, OneShotSignal, RuntimeFailure, ScopeId,
    };
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    /// Polls a future that completes without waiting on a host, so no executor
    /// is needed. The bound stops a hung future from hanging the test.
    fn block_on<F: Future>(tasks: &ManualTasks, future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        for _ in 0..128 {
            tasks.drive();
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
        }
        panic!("fixture future did not resolve within bounded polls");
    }
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use swallowtail_core::ExecutionHostId;

    #[derive(Default)]
    struct Counts {
        materializations: AtomicUsize,
        releases: AtomicUsize,
    }

    struct FixtureAttachment {
        path: &'static str,
        counts: Arc<Counts>,
        acquire_gate: Option<Arc<OneShotSignal>>,
        release_gate: Option<Arc<OneShotSignal>>,
    }

    impl AttachmentService for FixtureAttachment {
        fn materialize_file(
            &self,
            scope: ScopeId,
            descriptor: AttachmentDescriptor,
        ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
            self.counts.materializations.fetch_add(1, Ordering::SeqCst);
            let path = self.path;
            let reference = descriptor.reference().clone();
            let gate = self.acquire_gate.clone();
            Box::pin(async move {
                if let Some(gate) = gate {
                    gate.future().await;
                }
                Ok(AttachmentFileLease::operation_scoped(
                    scope,
                    reference,
                    MaterializedFileRef::new(path).expect("fixture path is valid"),
                ))
            })
        }

        fn release_file(&self, _lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
            let gate = self.release_gate.clone();
            let counts = Arc::clone(&self.counts);
            Box::pin(async move {
                if let Some(gate) = gate {
                    gate.future().await;
                }
                counts.releases.fetch_add(1, Ordering::SeqCst);
                CleanupOutcome::Clean
            })
        }
    }

    struct InlineBlockingWork;

    impl BlockingWorkService for InlineBlockingWork {
        fn run(
            &self,
            _scope: ScopeId,
            job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            Box::pin(async move { job() })
        }
    }

    struct DiscardingBlockingWork;

    impl BlockingWorkService for DiscardingBlockingWork {
        fn run(
            &self,
            _scope: ScopeId,
            _job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct PausedBlockingWork(Arc<OneShotSignal>);

    impl BlockingWorkService for PausedBlockingWork {
        fn run(
            &self,
            _scope: ScopeId,
            job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            let gate = self.0.future();
            Box::pin(async move {
                gate.await;
                job()
            })
        }
    }

    fn scope() -> ScopeId {
        ScopeId::new("attachment.materialization.unit").expect("scope id is valid")
    }

    fn descriptor() -> AttachmentDescriptor {
        AttachmentDescriptor::new(
            AttachmentRef::new("attachment-materialization").expect("reference is valid"),
            "image/png",
            AttachmentRole::Input,
        )
        .expect("descriptor is valid")
    }

    fn services(attachment: FixtureAttachment, tasks: &ManualTasks) -> HostServices {
        HostServices::new(
            ExecutionHostId::new("attachment.materialization.unit").expect("host id is valid"),
        )
        .with_task(Arc::new(tasks.clone()))
        .with_attachment(Arc::new(attachment))
    }

    fn attachment(counts: &Arc<Counts>, path: &'static str) -> FixtureAttachment {
        FixtureAttachment {
            path,
            counts: Arc::clone(counts),
            acquire_gate: None,
            release_gate: None,
        }
    }

    fn poll_waiting(tasks: &ManualTasks, future: &mut BoxFuture<'_, impl Sized>) {
        let mut context = Context::from_waker(Waker::noop());
        assert!(future.as_mut().poll(&mut context).is_pending());
        tasks.drive();
        assert!(future.as_mut().poll(&mut context).is_pending());
    }

    #[test]
    fn a_host_without_blocking_work_never_materializes_a_lease() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let services = services(
            attachment(&counts, "/nonexistent/swallowtail-materialization"),
            &tasks,
        );

        let failure = block_on(
            &tasks,
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect_err("blocking work is required");

        assert!(matches!(
            failure,
            AttachmentMaterializationFailure::BlockingWorkUnavailable
        ));
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 0);
        assert_eq!(counts.releases.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_missing_attachment_service_fails_before_any_work() {
        let services = HostServices::new(
            ExecutionHostId::new("attachment.materialization.unit").expect("host id is valid"),
        );

        let failure = block_on(
            &ManualTasks::default(),
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect_err("an attachment service is required");

        assert!(matches!(
            failure,
            AttachmentMaterializationFailure::AttachmentServiceUnavailable
        ));
    }

    #[test]
    fn a_missing_task_service_refuses_before_acquiring_a_lease() {
        let counts = Arc::new(Counts::default());
        let services = HostServices::new(
            ExecutionHostId::new("attachment.materialization.unit").expect("host id is valid"),
        )
        .with_attachment(Arc::new(attachment(
            &counts,
            "/nonexistent/swallowtail-materialization",
        )))
        .with_blocking_work(Arc::new(InlineBlockingWork));
        let failure = block_on(
            &ManualTasks::default(),
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect_err("cleanup custody is required");
        assert!(
            matches!(failure, AttachmentMaterializationFailure::Host(error)
            if error.diagnostic().code() == "swallowtail.task.service_missing")
        );
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 0);
    }

    #[cfg(unix)]
    #[test]
    fn an_oversized_file_is_refused_and_its_lease_released() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let services = services(attachment(&counts, "/dev/zero"), &tasks)
            .with_blocking_work(Arc::new(InlineBlockingWork));

        let failure = block_on(
            &tasks,
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect_err("an unbounded stream exceeds the bound");

        assert!(matches!(
            failure,
            AttachmentMaterializationFailure::Read(crate::AttachmentReadFailure::TooLarge)
        ));
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 1);
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_lost_job_releases_its_lease_and_reports_no_bytes() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let services = services(
            attachment(&counts, "/nonexistent/swallowtail-materialization"),
            &tasks,
        )
        .with_blocking_work(Arc::new(DiscardingBlockingWork));

        let failure = block_on(
            &tasks,
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect_err("a discarded job yields no bytes");

        assert!(matches!(failure, AttachmentMaterializationFailure::NoBytes));
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_held_lease_is_released_exactly_once() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let services = services(attachment(&counts, "/dev/null"), &tasks)
            .with_blocking_work(Arc::new(InlineBlockingWork));

        let (bytes, held) = block_on(
            &tasks,
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect("an empty file materializes");

        assert!(bytes.is_empty());
        assert!(matches!(
            block_on(&tasks, held.release()),
            CleanupOutcome::Clean
        ));
        assert!(matches!(
            block_on(&tasks, held.release()),
            CleanupOutcome::NotApplicable
        ));
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn dropping_during_acquisition_releases_a_lease_returned_later() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let gate = OneShotSignal::new();
        let services = services(
            FixtureAttachment {
                acquire_gate: Some(Arc::clone(&gate)),
                ..attachment(&counts, "/nonexistent/swallowtail-materialization")
            },
            &tasks,
        )
        .with_blocking_work(Arc::new(InlineBlockingWork));
        let mut prepare: BoxFuture<'_, _> = Box::pin(materialize_bounded_attachment(
            &services,
            scope(),
            descriptor(),
            8,
        ));
        poll_waiting(&tasks, &mut prepare);
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 1);

        drop(prepare);
        assert_eq!(tasks.relinquished(), 1);
        gate.trigger();
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn dropping_during_a_read_keeps_the_lease_until_the_job_finishes() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let gate = OneShotSignal::new();
        let services = services(
            attachment(&counts, "/nonexistent/swallowtail-materialization"),
            &tasks,
        )
        .with_blocking_work(Arc::new(PausedBlockingWork(Arc::clone(&gate))));
        let mut prepare: BoxFuture<'_, _> = Box::pin(materialize_bounded_attachment(
            &services,
            scope(),
            descriptor(),
            8,
        ));
        poll_waiting(&tasks, &mut prepare);
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 1);

        drop(prepare);
        assert_eq!(tasks.relinquished(), 1);
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 0);
        gate.trigger();
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }

    #[cfg(unix)]
    #[test]
    fn dropping_an_explicit_release_leaves_it_with_the_host() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let gate = OneShotSignal::new();
        let services = services(
            FixtureAttachment {
                release_gate: Some(Arc::clone(&gate)),
                ..attachment(&counts, "/dev/null")
            },
            &tasks,
        )
        .with_blocking_work(Arc::new(InlineBlockingWork));
        let (_, held) = block_on(
            &tasks,
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect("lease acquired");
        let mut release: BoxFuture<'_, _> = Box::pin(held.release());
        poll_waiting(&tasks, &mut release);

        drop(release);
        assert_eq!(tasks.relinquished(), 1);
        assert_eq!(
            block_on(&tasks, held.release()),
            CleanupOutcome::NotApplicable
        );
        gate.trigger();
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }

    #[cfg(unix)]
    #[test]
    fn dropping_the_last_handle_releases_the_lease() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let services = services(attachment(&counts, "/dev/null"), &tasks)
            .with_blocking_work(Arc::new(InlineBlockingWork));
        let (_, held) = block_on(
            &tasks,
            materialize_bounded_attachment(&services, scope(), descriptor(), 8),
        )
        .expect("lease acquired");
        let last = held.clone();

        drop(held);
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 0);
        drop(last);
        assert_eq!(tasks.relinquished(), 1);
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }
}
