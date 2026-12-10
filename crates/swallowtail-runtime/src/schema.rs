use crate::guarded_lease::{
    HeldLease, LeaseLifecycle, MaterializationCustody, guard_materialization,
};
use crate::input::required_text;
use crate::{
    AttachmentDigest, CleanupOutcome, HostServices, InputLimitExceeded, InputValueRequired,
    MaterializedFileRef, RuntimeFailure, SchemaFileLease, SchemaRef, SchemaService, ScopeId,
};
use std::fmt;
use std::future::ready;
use std::sync::{Arc, Mutex};
use swallowtail_core::SafeDiagnostic;

#[derive(Clone, Eq, PartialEq)]
/// Bounded inline schema bytes or an opaque host-resolved schema reference.
pub enum SchemaDocument {
    /// Bounded inline schema bytes.
    Inline(Vec<u8>),
    /// Opaque schema reference resolved by the execution host.
    Reference(SchemaRef),
}

impl SchemaDocument {
    /// Creates an inline document when its bytes fit the admitted bound.
    pub fn inline(
        bytes: impl Into<Vec<u8>>,
        maximum_bytes: usize,
    ) -> Result<Self, InputLimitExceeded> {
        let bytes = bytes.into();
        if bytes.len() > maximum_bytes {
            Err(InputLimitExceeded::new(
                "inline schema document",
                maximum_bytes,
                bytes.len(),
            ))
        } else {
            Ok(Self::Inline(bytes))
        }
    }

    #[must_use]
    /// Creates a document backed by an opaque host schema reference.
    pub const fn reference(reference: SchemaRef) -> Self {
        Self::Reference(reference)
    }

    #[must_use]
    /// Returns inline bytes, or `None` for a referenced document.
    pub fn inline_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Inline(bytes) => Some(bytes),
            Self::Reference(_) => None,
        }
    }
}

impl fmt::Debug for SchemaDocument {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inline(bytes) => formatter
                .debug_tuple("Inline")
                .field(&format_args!("<opaque:{} bytes>", bytes.len()))
                .finish(),
            Self::Reference(reference) => {
                formatter.debug_tuple("Reference").field(reference).finish()
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Schema transport descriptor for one structured-output request.
///
/// It carries compatibility metadata only; schema meaning, validation, repair,
/// and result acceptance remain consumer-owned.
pub struct StructuredOutputDescriptor {
    document: SchemaDocument,
    media_type: String,
    dialect: String,
    digest: Option<AttachmentDigest>,
}

impl StructuredOutputDescriptor {
    /// Creates a descriptor with required media type and dialect.
    pub fn new(
        document: SchemaDocument,
        media_type: impl Into<String>,
        dialect: impl Into<String>,
    ) -> Result<Self, InputValueRequired> {
        Ok(Self {
            document,
            media_type: required_text("schema media type", media_type)?,
            dialect: required_text("schema dialect", dialect)?,
            digest: None,
        })
    }

    #[must_use]
    /// Adds an optional digest for the schema document.
    pub fn with_digest(mut self, digest: AttachmentDigest) -> Self {
        self.digest = Some(digest);
        self
    }

    #[must_use]
    /// Returns the inline or referenced schema document.
    pub const fn document(&self) -> &SchemaDocument {
        &self.document
    }

    #[must_use]
    /// Returns the schema media type.
    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    #[must_use]
    /// Returns the declared schema dialect.
    pub fn dialect(&self) -> &str {
        &self.dialect
    }
}

type HeldSchema = HeldLease<dyn SchemaService, SchemaFileLease>;

/// A materialized schema whose file lease is released exactly once.
///
/// Clones share one lease, so an adapter can keep a handle for cleanup while
/// startup or execution holds another. The first [`release`](Self::release)
/// takes the lease and later calls report [`CleanupOutcome::NotApplicable`].
/// Handles returned by [`materialize_schema_file`] also release the lease
/// through the selected host when the last handle is dropped.
#[derive(Clone, Default)]
pub struct SharedSchemaMaterialization(Arc<Mutex<Option<HeldSchema>>>);

impl fmt::Debug for SharedSchemaMaterialization {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The lease names a host file, so Debug output stays opaque.
        formatter.write_str("SharedSchemaMaterialization { .. }")
    }
}

impl SharedSchemaMaterialization {
    /// Holds one materialized schema lease for the service that issued it.
    /// The caller owns the awaited release of this already-acquired lease.
    #[must_use]
    pub fn new(service: Arc<dyn SchemaService>, lease: SchemaFileLease) -> Self {
        Self(Arc::new(Mutex::new(Some(HeldSchema::Explicit(
            service, lease,
        )))))
    }

    /// Releases the held lease, if no earlier release already took it.
    pub async fn release(&self) -> CleanupOutcome {
        HeldSchema::release(&self.0, |service, lease| service.release_file(lease)).await
    }
}

/// Materializes one schema document as a host-managed file reference together
/// with the lease that must be released afterwards.
///
/// The selected host must reserve reap custody before acquisition. The host
/// task keeps the lease through use and awaited release, so abandoning this
/// future, dropping the last returned handle, or dropping a pending release
/// transfers cleanup to the host.
///
/// # Errors
///
/// Returns a [`RuntimeFailure`] if the schema or task service is missing, reap
/// reservation fails, or the host refuses materialization.
pub async fn materialize_schema_file(
    services: &HostServices,
    scope: ScopeId,
    document: SchemaDocument,
) -> Result<(MaterializedFileRef, SharedSchemaMaterialization), RuntimeFailure> {
    let service = services.schema().cloned().ok_or_else(|| {
        RuntimeFailure::new(SafeDiagnostic::new(
            "swallowtail.schema.service_missing",
            "Schema materialization requires a schema service",
        ))
    })?;
    let acquire_service = Arc::clone(&service);
    let acquire_scope = scope.clone();
    let release_service = service;
    let (file, held) = guard_materialization(
        services,
        scope,
        MaterializationCustody {
            missing_task_message: "Schema materialization requires a host task service",
            guardian_failed,
        },
        LeaseLifecycle {
            acquire: Box::new(move || acquire_service.materialize_file(acquire_scope, document)),
            project: Box::new(|lease: &SchemaFileLease| Box::pin(ready(Ok(lease.file().clone())))),
            release: Box::new(move |lease| release_service.release_file(lease)),
        },
        |error| error,
    )
    .await?;
    Ok((
        file,
        SharedSchemaMaterialization(Arc::new(Mutex::new(Some(HeldSchema::Guarded(Box::new(
            held,
        )))))),
    ))
}

fn guardian_failed() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.schema.guardian_failed",
        "Schema materialization and cleanup task did not finish cleanly",
    )
}

#[cfg(test)]
mod tests {
    use super::{SchemaDocument, StructuredOutputDescriptor, materialize_schema_file};
    use crate::reap_guardian::test_support::ManualTasks;
    use crate::{
        BoxFuture, CleanupOutcome, HostServices, MaterializedFileRef, OneShotSignal,
        RuntimeFailure, SchemaFileLease, SchemaService, ScopeId,
    };
    use std::future::Future;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};
    use swallowtail_core::ExecutionHostId;

    #[derive(Default)]
    struct Counts {
        materializations: AtomicUsize,
        releases: AtomicUsize,
    }

    struct FixtureSchema {
        path: &'static str,
        counts: Arc<Counts>,
        acquire_gate: Option<Arc<OneShotSignal>>,
    }

    impl SchemaService for FixtureSchema {
        fn materialize_file(
            &self,
            scope: ScopeId,
            _document: SchemaDocument,
        ) -> BoxFuture<'static, Result<SchemaFileLease, RuntimeFailure>> {
            self.counts.materializations.fetch_add(1, Ordering::SeqCst);
            let path = self.path;
            let gate = self.acquire_gate.clone();
            Box::pin(async move {
                if let Some(gate) = gate {
                    gate.future().await;
                }
                Ok(SchemaFileLease::operation_scoped(
                    scope,
                    MaterializedFileRef::new(path).expect("fixture path is valid"),
                ))
            })
        }

        fn release_file(&self, _lease: SchemaFileLease) -> BoxFuture<'static, CleanupOutcome> {
            let counts = Arc::clone(&self.counts);
            Box::pin(async move {
                counts.releases.fetch_add(1, Ordering::SeqCst);
                CleanupOutcome::Clean
            })
        }
    }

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

    fn scope() -> ScopeId {
        ScopeId::new("schema.materialization.unit").expect("scope id is valid")
    }

    fn document() -> SchemaDocument {
        SchemaDocument::inline(br#"{"type":"object"}"#.to_vec(), 1024).expect("schema is bounded")
    }

    #[test]
    fn inline_schema_is_bounded_and_redacted() {
        let document = SchemaDocument::inline(b"secret schema body".to_vec(), 1024)
            .expect("schema is within the bound");
        let descriptor = StructuredOutputDescriptor::new(
            document,
            "application/schema+json",
            "json-schema-2020-12",
        )
        .expect("descriptor is valid");

        assert!(!format!("{descriptor:?}").contains("secret schema body"));
        assert!(SchemaDocument::inline(vec![0; 5], 4).is_err());
    }

    #[test]
    fn schema_file_materialization_releases_on_drop_and_during_pending_acquire() {
        let counts = Arc::new(Counts::default());
        let tasks = ManualTasks::default();
        let services = HostServices::new(
            ExecutionHostId::new("schema.materialization.unit").expect("host id is valid"),
        )
        .with_task(Arc::new(tasks.clone()))
        .with_schema(Arc::new(FixtureSchema {
            path: "/private/materialized/schema.json",
            counts: Arc::clone(&counts),
            acquire_gate: None,
        }));

        let (file, held) = block_on(
            &tasks,
            materialize_schema_file(&services, scope(), document()),
        )
        .expect("schema lease acquired");
        assert_eq!(file.as_driver_value(), "/private/materialized/schema.json");
        drop(held);
        assert_eq!(tasks.relinquished(), 1);
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);

        let gate = OneShotSignal::new();
        let gated_services = HostServices::new(
            ExecutionHostId::new("schema.materialization.unit").expect("host id is valid"),
        )
        .with_task(Arc::new(tasks.clone()))
        .with_schema(Arc::new(FixtureSchema {
            path: "/private/materialized/schema.json",
            counts: Arc::clone(&counts),
            acquire_gate: Some(Arc::clone(&gate)),
        }));
        let mut prepare: BoxFuture<'_, _> = Box::pin(materialize_schema_file(
            &gated_services,
            scope(),
            document(),
        ));
        let mut context = Context::from_waker(Waker::noop());
        assert!(prepare.as_mut().poll(&mut context).is_pending());
        tasks.drive();
        assert!(prepare.as_mut().poll(&mut context).is_pending());

        drop(prepare);
        assert_eq!(tasks.relinquished(), 2);
        gate.trigger();
        tasks.drive();
        assert_eq!(counts.releases.load(Ordering::SeqCst), 2);
    }
}
