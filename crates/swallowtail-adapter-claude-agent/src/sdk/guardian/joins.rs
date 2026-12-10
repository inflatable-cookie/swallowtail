//! Reap reservations for the sidecar's guardian tasks.
//!
//! The ownership transfer, bounded join and task-evidence vocabulary live in
//! `swallowtail-runtime`; this module only adds the route's own refusal when
//! the host registered no task service. Every task started here runs under a
//! reservation the operation acquired *before* it took a credential, a working
//! resource, a process, a task, or any provider work, which is what makes the
//! later transfer to the owning host non-fallible while the task still runs.

use swallowtail_runtime::{
    HostServices, JoinedTask, RuntimeFailure, ScopeId, ScopedTaskService, TaskReapReservation,
};

pub(crate) fn require_task(
    services: &HostServices,
) -> Result<&dyn ScopedTaskService, RuntimeFailure> {
    services.task().map(std::sync::Arc::as_ref).ok_or_else(|| {
        crate::sdk::failure::failure(
            "swallowtail.claude-agent.sdk.task_service_missing",
            "Claude Agent SDK sidecar requires a host task service",
        )
    })
}

/// Reserves host authority to start and later transfer one task under `scope`.
///
/// This runs before the operation acquires anything, so an unsupported,
/// closing, or capacity-exhausted host refuses here rather than after a
/// credential, a resource, a process, or provider work already exists.
pub(crate) fn reserve_reap(
    services: &HostServices,
    scope: &ScopeId,
) -> Result<Box<dyn TaskReapReservation>, RuntimeFailure> {
    require_task(services)?.reserve_reap(scope.clone())
}

/// Starts one guardian task under an already-granted reservation.
pub(crate) fn spawn_reserved(
    services: &HostServices,
    reservation: Box<dyn TaskReapReservation>,
    task: swallowtail_runtime::BoxFuture<'static, ()>,
) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
    require_task(services)?.spawn_reapable(reservation, task)
}

#[cfg(test)]
mod joins_tests;
