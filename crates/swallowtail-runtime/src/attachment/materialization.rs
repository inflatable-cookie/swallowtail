//! Shared mechanics for materializing one attachment as bounded bytes or a
//! host-managed file reference.
//!
//! Every adapter that sends an attachment inline or by file path runs the same
//! custody sequence: resolve the host services, reserve cleanup custody,
//! materialize a file lease, optionally read it on the blocking pool under a
//! byte bound, and release it when the operation is done. Adapters map
//! [`AttachmentMaterializationFailure`] or [`RuntimeFailure`] at their boundary.

use super::{AttachmentDescriptor, AttachmentReadFailure, read_bounded_attachment};
use crate::guarded_lease::{
    HeldLease, LeaseLifecycle, MaterializationCustody, guard_materialization,
};
use crate::{
    AttachmentFileLease, AttachmentService, BlockingJob, BlockingWorkService, BoxFuture,
    CleanupOutcome, HostServices, MaterializedFileRef, RuntimeFailure, ScopeId,
};
use std::future::ready;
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

type HeldAttachment = HeldLease<dyn AttachmentService, AttachmentFileLease>;

/// A materialized attachment whose file lease is released exactly once.
///
/// Clones share one lease, so an adapter can keep a handle for cleanup while
/// the request holds another. The first [`release`](Self::release) takes the
/// lease and later calls report [`CleanupOutcome::NotApplicable`].
/// Handles returned by [`materialize_bounded_attachment`] and
/// [`materialize_attachment_file`] also release the lease through the selected
/// host when the last handle is dropped.
#[derive(Clone, Default)]
pub struct SharedAttachmentMaterialization(Arc<Mutex<Option<HeldAttachment>>>);

impl std::fmt::Debug for SharedAttachmentMaterialization {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The lease names a host file, so Debug output stays opaque.
        formatter.write_str("SharedAttachmentMaterialization { .. }")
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
        HeldAttachment::release(&self.0, |service, lease| service.release_file(lease)).await
    }
}

/// Materializes one attachment as a host-managed file reference together with
/// the lease that must be released afterwards.
///
/// The selected host must reserve reap custody before acquisition. The host
/// task keeps the lease through use and awaited release, so abandoning this
/// future, dropping the last returned handle, or dropping a pending release
/// transfers cleanup to the host.
///
/// # Errors
///
/// Returns a [`RuntimeFailure`] if the attachment or task service is missing,
/// reap reservation fails, or the host refuses materialization.
pub async fn materialize_attachment_file(
    services: &HostServices,
    scope: ScopeId,
    descriptor: AttachmentDescriptor,
) -> Result<(MaterializedFileRef, SharedAttachmentMaterialization), RuntimeFailure> {
    let service = services.attachment().cloned().ok_or_else(|| {
        RuntimeFailure::new(SafeDiagnostic::new(
            "swallowtail.attachment.service_missing",
            "Attachment materialization requires an attachment service",
        ))
    })?;
    let acquire_service = Arc::clone(&service);
    let acquire_scope = scope.clone();
    let release_service = service;
    let (file, held) = guard_materialization(
        services,
        scope,
        attachment_custody(),
        LeaseLifecycle {
            acquire: Box::new(move || acquire_service.materialize_file(acquire_scope, descriptor)),
            project: Box::new(|lease: &AttachmentFileLease| {
                Box::pin(ready(Ok(lease.file().clone())))
            }),
            release: Box::new(move |lease| release_service.release_file(lease)),
        },
        |error| error,
    )
    .await?;
    Ok((
        file,
        SharedAttachmentMaterialization(Arc::new(Mutex::new(Some(HeldAttachment::Guarded(
            Box::new(held),
        ))))),
    ))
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
    let acquire_service = Arc::clone(&service);
    let acquire_scope = scope.clone();
    let read_scope = scope.clone();
    let release_service = service;
    let (bytes, held) = guard_materialization(
        services,
        scope,
        attachment_custody(),
        LeaseLifecycle {
            acquire: Box::new(move || {
                let future = acquire_service.materialize_file(acquire_scope, descriptor);
                Box::pin(
                    async move { future.await.map_err(AttachmentMaterializationFailure::Host) },
                )
            }),
            project: Box::new(move |lease: &AttachmentFileLease| {
                read_materialized(blocking_work, read_scope, lease, maximum_bytes)
            }),
            release: Box::new(move |lease| release_service.release_file(lease)),
        },
        AttachmentMaterializationFailure::Host,
    )
    .await?;
    Ok((
        bytes,
        SharedAttachmentMaterialization(Arc::new(Mutex::new(Some(HeldAttachment::Guarded(
            Box::new(held),
        ))))),
    ))
}

fn attachment_custody() -> MaterializationCustody {
    MaterializationCustody {
        missing_task_message: "Attachment materialization requires a host task service",
        guardian_failed,
    }
}

fn guardian_failed() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.attachment.guardian_failed",
        "Attachment materialization and cleanup task did not finish cleanly",
    )
}

fn read_materialized(
    blocking_work: Arc<dyn BlockingWorkService>,
    scope: ScopeId,
    lease: &AttachmentFileLease,
    maximum_bytes: u64,
) -> BoxFuture<'static, Result<Vec<u8>, AttachmentMaterializationFailure>> {
    let path = lease.file().as_driver_value().to_owned();
    Box::pin(async move {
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
    })
}

#[cfg(test)]
mod tests {
    use super::{
        AttachmentMaterializationFailure, materialize_attachment_file,
        materialize_bounded_attachment,
    };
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

    #[test]
    fn file_materialization_requires_attachment_and_task_services() {
        let counts = Arc::new(Counts::default());
        let missing_attachment = HostServices::new(
            ExecutionHostId::new("attachment.file.unit").expect("host id is valid"),
        );
        let failure = block_on(
            &ManualTasks::default(),
            materialize_attachment_file(&missing_attachment, scope(), descriptor()),
        )
        .expect_err("attachment service is required");
        assert_eq!(
            failure.diagnostic().code(),
            "swallowtail.attachment.service_missing"
        );

        let missing_task = HostServices::new(
            ExecutionHostId::new("attachment.file.unit").expect("host id is valid"),
        )
        .with_attachment(Arc::new(attachment(
            &counts,
            "/private/materialized/attachment.png",
        )));
        let failure = block_on(
            &ManualTasks::default(),
            materialize_attachment_file(&missing_task, scope(), descriptor()),
        )
        .expect_err("task service is required");
        assert_eq!(
            failure.diagnostic().code(),
            "swallowtail.task.service_missing"
        );
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn file_materialization_returns_file_path_and_releases_on_drop_or_explicit_release() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let services = services(
            attachment(&counts, "/private/materialized/attachment.png"),
            &tasks,
        );
        let (file, held) = block_on(
            &tasks,
            materialize_attachment_file(&services, scope(), descriptor()),
        )
        .expect("file lease acquired");
        assert_eq!(
            file.as_driver_value(),
            "/private/materialized/attachment.png"
        );
        assert_eq!(block_on(&tasks, held.release()), CleanupOutcome::Clean);
        assert_eq!(
            block_on(&tasks, held.release()),
            CleanupOutcome::NotApplicable
        );
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);

        let (_, dropped_held) = block_on(
            &tasks,
            materialize_attachment_file(&services, scope(), descriptor()),
        )
        .expect("second file lease acquired");
        drop(dropped_held);
        assert_eq!(tasks.relinquished(), 1);
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn dropping_file_materialization_during_acquisition_releases_later_lease() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let gate = OneShotSignal::new();
        let services = services(
            FixtureAttachment {
                acquire_gate: Some(Arc::clone(&gate)),
                ..attachment(&counts, "/private/materialized/attachment.png")
            },
            &tasks,
        );
        let mut prepare: BoxFuture<'_, _> = Box::pin(materialize_attachment_file(
            &services,
            scope(),
            descriptor(),
        ));
        poll_waiting(&tasks, &mut prepare);
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 1);

        drop(prepare);
        assert_eq!(tasks.relinquished(), 1);
        gate.trigger();
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    }
}
