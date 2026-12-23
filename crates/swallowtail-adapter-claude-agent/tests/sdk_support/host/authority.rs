use super::super::host::{CleanupEvent, FIXTURE_CWD, SdkFixtureHost, fixture_failure};
use std::sync::atomic::Ordering;
use swallowtail_core::{CredentialRef, EndpointAudience, ResourceAccess, ResourceRepresentation};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, CredentialLease, CredentialService, DelegatedCredential,
    MaterializedResourceRef, ResourceLease, RuntimeFailure, ScopeId, WorkingResourceRef,
    WorkingResourceService,
};

impl CredentialService for SdkFixtureHost {
    /// Only a delegated lease is ever produced: the fixture models the
    /// official credential store the native binary reads for itself, so no
    /// secret value exists anywhere in this test surface.
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        self.shared
            .credential_acquisitions
            .fetch_add(1, Ordering::SeqCst);
        let stalled = self.stall == Some(super::super::host::Stall::CredentialAcquire);
        Box::pin(async move {
            if stalled {
                std::future::pending::<()>().await;
            }
            Ok(CredentialLease::Delegated(DelegatedCredential::new(
                scope, reference, audience,
            )))
        })
    }

    fn release(&self, _lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        self.shared
            .cleanup
            .lock()
            .expect("SDK fixture cleanup lock poisoned")
            .push(CleanupEvent::CredentialRelease);
        self.shared.cleanup_changed.notify_all();
        Box::pin(async { CleanupOutcome::Clean })
    }
}

impl WorkingResourceService for SdkFixtureHost {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        self.shared
            .resource_resolutions
            .fetch_add(1, Ordering::SeqCst);
        let stalled = self.stall == Some(super::super::host::Stall::ResourceResolve);
        let missing_root = self.missing_resource_root;
        let granted = if self.read_only_resource {
            ResourceAccess::Read
        } else {
            access
        };
        Box::pin(async move {
            if stalled {
                std::future::pending::<()>().await;
            }
            let lease = ResourceLease::consumer_owned(scope, reference, granted, representation);
            if missing_root {
                return Ok(lease);
            }
            Ok(lease
                .with_filesystem(MaterializedResourceRef::new(FIXTURE_CWD).expect("valid path")))
        })
    }

    fn create_temporary(
        &self,
        _scope: ScopeId,
        _access: ResourceAccess,
        _representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        Box::pin(async { Err(fixture_failure()) })
    }

    fn release(&self, _lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        self.shared
            .cleanup
            .lock()
            .expect("SDK fixture cleanup lock poisoned")
            .push(CleanupEvent::ResourceRelease);
        self.shared.cleanup_changed.notify_all();
        Box::pin(async { CleanupOutcome::NotApplicable })
    }
}
