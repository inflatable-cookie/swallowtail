use crate::{
    ResourceLease, ResourceRepresentation, RuntimeFailure, ScopeId, SessionAccessPolicy,
    WorkingResourceRef,
};
use swallowtail_core::{PreflightPlan, SafeDiagnostic};

/// Validates exact session-access policy agreement with immutable preflight.
pub fn validate_session_access_plan(
    plan: &PreflightPlan,
    requested: &SessionAccessPolicy,
) -> Result<(), RuntimeFailure> {
    if plan.requirements().session_access_policy() == Some(requested) {
        Ok(())
    } else {
        Err(failure(
            "swallowtail.session_access.plan_mismatch",
            "Session access policy does not match its immutable preflight plan",
        ))
    }
}

/// Validates a filesystem working-resource lease against session access policy.
///
/// Operation scope, reference, access mode, representation, and
/// materialized-root presence must all agree before a driver may use the
/// lease. The scope is the exact scope the driver resolved the lease under,
/// so a lease minted for another operation cannot be consumed here.
pub fn validate_session_resource_lease(
    scope: &ScopeId,
    requested: &SessionAccessPolicy,
    resource: &WorkingResourceRef,
    lease: &ResourceLease,
) -> Result<(), RuntimeFailure> {
    if lease.scope() != scope {
        return Err(failure(
            "swallowtail.session_access.resource_scope_mismatch",
            "Working-resource lease scope does not match the session operation scope",
        ));
    }
    if lease.reference() != resource {
        return Err(failure(
            "swallowtail.session_access.resource_mismatch",
            "Working-resource lease does not match the session request",
        ));
    }
    let requested_access = requested.resource_access().ok_or_else(|| {
        failure(
            "swallowtail.session_access.resource_unexpected",
            "Resource-free session policy cannot validate a working-resource lease",
        )
    })?;
    if lease.access() != requested_access {
        return Err(failure(
            "swallowtail.session_access.resource_access_mismatch",
            "Working-resource lease access does not match the session policy",
        ));
    }
    if lease.representation() != ResourceRepresentation::Filesystem {
        return Err(failure(
            "swallowtail.session_access.resource_representation_mismatch",
            "Working-resource lease is not a filesystem representation",
        ));
    }
    if lease.filesystem().is_none() {
        return Err(failure(
            "swallowtail.session_access.resource_filesystem_missing",
            "Working-resource lease does not expose its host-authorized filesystem root",
        ));
    }
    Ok(())
}

fn failure(code: &'static str, message: &'static str) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}

#[cfg(test)]
mod tests {
    use super::validate_session_resource_lease;
    use crate::{
        ResourceAccess, ResourceLease, ResourceRepresentation, ScopeId, SessionAccessPolicy,
        WorkingResourceRef,
    };

    #[test]
    fn resource_lease_must_match_scope_reference_and_access() {
        let resource = WorkingResourceRef::new("resource-a").expect("reference is valid");
        let other = WorkingResourceRef::new("resource-b").expect("reference is valid");
        let scope = ScopeId::new("session-scope").expect("scope is valid");
        let other_scope = ScopeId::new("other-session-scope").expect("scope is valid");
        let policy = SessionAccessPolicy::bounded_workspace([]);
        let read_lease = ResourceLease::consumer_owned(
            scope.clone(),
            resource.clone(),
            ResourceAccess::Read,
            ResourceRepresentation::Filesystem,
        )
        .with_filesystem(
            crate::MaterializedResourceRef::new("/private/resource-a")
                .expect("materialized resource is valid"),
        );
        let write_lease = ResourceLease::consumer_owned(
            scope.clone(),
            resource.clone(),
            ResourceAccess::ReadWrite,
            ResourceRepresentation::Filesystem,
        )
        .with_filesystem(
            crate::MaterializedResourceRef::new("/private/resource-a")
                .expect("materialized resource is valid"),
        );
        let wrong_scope_lease = ResourceLease::consumer_owned(
            other_scope,
            resource.clone(),
            ResourceAccess::ReadWrite,
            ResourceRepresentation::Filesystem,
        )
        .with_filesystem(
            crate::MaterializedResourceRef::new("/private/resource-a")
                .expect("materialized resource is valid"),
        );
        let other_lease = ResourceLease::consumer_owned(
            scope.clone(),
            other,
            ResourceAccess::ReadWrite,
            ResourceRepresentation::Filesystem,
        )
        .with_filesystem(
            crate::MaterializedResourceRef::new("/private/resource-b")
                .expect("materialized resource is valid"),
        );

        assert!(validate_session_resource_lease(&scope, &policy, &resource, &write_lease).is_ok());
        assert!(validate_session_resource_lease(&scope, &policy, &resource, &read_lease).is_err());
        assert!(validate_session_resource_lease(&scope, &policy, &resource, &other_lease).is_err());
        let scope_error =
            validate_session_resource_lease(&scope, &policy, &resource, &wrong_scope_lease)
                .expect_err("a lease minted for another operation scope must fail");
        assert_eq!(
            scope_error.diagnostic().code(),
            "swallowtail.session_access.resource_scope_mismatch"
        );
    }
}
