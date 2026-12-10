use crate::host::LocalProcessHost;
use crate::output::failure;
use std::fs;
use std::path::Path;
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, LeaseCleanupAuthority, MaterializedResourceRef, ResourceAccess,
    ResourceLease, ResourceRepresentation, RuntimeFailure, ScopeId, WorkingResourceRef,
    WorkingResourceService,
};

impl WorkingResourceService for LocalProcessHost {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        let approved = self.approvals.working_resources.get(&reference).cloned();
        let scoped = self
            .materialization
            .working_resource_path(&scope, &reference);
        let result = if let Some(path) = approved {
            filesystem_lease(
                ResourceLease::consumer_owned(scope, reference, access, representation)
                    .with_issuer(&self.resource_lease_issuer),
                representation,
                &path,
            )
        } else if let Some(path) = scoped {
            filesystem_lease(
                ResourceLease::operation_scoped(scope, reference, access, representation)
                    .with_issuer(&self.resource_lease_issuer),
                representation,
                &path,
            )
        } else {
            Err(failure(
                "swallowtail.local_materialization.working_resource_not_approved",
                "Local working-resource reference is not approved for this scope",
            ))
        };
        Box::pin(async move { result })
    }

    fn create_temporary(
        &self,
        scope: ScopeId,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        let result = if !matches!(
            representation,
            ResourceRepresentation::TemporaryFile | ResourceRepresentation::Filesystem
        ) {
            Err(failure(
                "swallowtail.local_materialization.representation_unsupported",
                "Local temporary working resources require a filesystem representation",
            ))
        } else {
            self.materialization
                .create_directory_with("resource", |path| {
                    filesystem_reference(representation, path)
                })
                .and_then(|(path, filesystem)| {
                    let reference = self
                        .materialization
                        .insert_working_resource(scope.clone(), path.clone());
                    if reference.is_err() {
                        let _ = fs::remove_dir_all(&path);
                    }
                    reference.map(|reference| {
                        let lease = ResourceLease::operation_scoped(
                            scope,
                            reference,
                            access,
                            representation,
                        )
                        .with_issuer(&self.resource_lease_issuer);
                        with_filesystem(lease, filesystem)
                    })
                })
        };
        Box::pin(async move { result })
    }

    fn release(&self, lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        let outcome = if lease.cleanup_authority() == LeaseCleanupAuthority::Consumer {
            CleanupOutcome::NotApplicable
        } else if !self.resource_lease_issuer.owns(&lease) {
            CleanupOutcome::Failed(swallowtail_core::SafeDiagnostic::new(
                "swallowtail.local_materialization.lease_issuer_mismatch",
                "Working-resource cleanup requires a lease from this host",
            ))
        } else {
            self.materialization
                .release_working_resource(lease.scope(), lease.reference())
        };
        Box::pin(async move { outcome })
    }
}

fn filesystem_lease(
    lease: ResourceLease,
    representation: ResourceRepresentation,
    path: &Path,
) -> Result<ResourceLease, RuntimeFailure> {
    filesystem_reference(representation, path).map(|filesystem| with_filesystem(lease, filesystem))
}

fn with_filesystem(
    lease: ResourceLease,
    filesystem: Option<MaterializedResourceRef>,
) -> ResourceLease {
    match filesystem {
        Some(filesystem) => lease.with_filesystem(filesystem),
        None => lease,
    }
}

fn filesystem_reference(
    representation: ResourceRepresentation,
    path: &Path,
) -> Result<Option<MaterializedResourceRef>, RuntimeFailure> {
    if representation != ResourceRepresentation::Filesystem {
        return Ok(None);
    }
    let value = path.to_str().ok_or_else(|| {
        failure(
            "swallowtail.local_materialization.resource_path_not_utf8",
            "Local working-resource path cannot be passed to the selected driver",
        )
    })?;
    let materialized = MaterializedResourceRef::new(value).map_err(|_| {
        failure(
            "swallowtail.local_materialization.resource_path_invalid",
            "Local working-resource path cannot be passed to the selected driver",
        )
    })?;
    Ok(Some(materialized))
}
