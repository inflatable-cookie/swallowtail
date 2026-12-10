//! Host-deadline work for one turn: arming the bound, and reaping a finished
//! turn's task before the next turn may start.

use super::ActiveSlot;
use crate::sdk::connection::{InterruptKind, SdkConnection};
use crate::sdk::failure::failure;
use crate::sdk::turn::SdkActiveTurn;
use crate::sdk::wire::ClaudeAgentSdkFailureCode;
use std::sync::Arc;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{
    ControlPriority, Controlled, Deadline, DeadlineBound, HostServices, JoinedTask, RuntimeFailure,
    ScopeId, ScopedTaskService, TimeService, race_with_controls,
};

pub(super) fn require_time(
    services: &HostServices,
) -> Result<Arc<dyn TimeService>, RuntimeFailure> {
    services.time().cloned().ok_or_else(|| {
        failure(
            "swallowtail.claude-agent.sdk.time_service_missing",
            "Claude Agent SDK sidecar requires a host time service",
        )
    })
}

/// Spawns the host-deadline task for one turn. Expiry interrupts provider work
/// through the SDK's own control surface and marks the turn timed out; it
/// never claims the provider stopped.
///
/// The reap reservation is taken first, before the turn's query reaches the
/// sidecar, so this task can always be handed back to its owning host rather
/// than joined by dropping it.
pub(super) fn spawn_turn_deadline(
    tasks: &dyn ScopedTaskService,
    time: &dyn TimeService,
    connection: Arc<SdkConnection>,
    turn: Arc<SdkActiveTurn>,
    deadline: Deadline,
) -> Result<(Box<dyn JoinedTask>, ScopeId), RuntimeFailure> {
    let mut wait = time.wait_until(deadline);
    let mut finished = Box::pin(turn.finished_future());
    let scope = ScopeId::new(format!(
        "claude-agent-sdk:deadline:{}",
        turn.runtime_id().as_str()
    ))
    .map_err(|_| {
        failure(
            "swallowtail.claude-agent.sdk.scope_invalid",
            "Claude Agent SDK sidecar turn scope was invalid",
        )
    })?;
    let reservation = tasks.reserve_reap(scope.clone())?;
    tasks
        .spawn_reapable(
            reservation,
            Box::pin(async move {
                let timed_out = matches!(
                    race_with_controls(
                        &mut finished,
                        None,
                        Some(&mut wait),
                        ControlPriority::WorkFirst,
                    )
                    .await,
                    Controlled::Deadline
                );
                if timed_out && connection.expire_turn(&turn) {
                    // The terminal outcome is completed first and never waits
                    // on a receipt. An accepted turn whose sidecar stops
                    // answering still resolves at its deadline; the interrupt
                    // stays a request, and bounded session close owns the
                    // descendant termination.
                    let id = format!("deadline-interrupt:{}", turn.runtime_id().as_str());
                    if let Ok(response) = connection
                        .interrupt(id, &turn, InterruptKind::Deadline)
                        .await
                        && (response.success
                            || response.failure_code
                                == Some(ClaudeAgentSdkFailureCode::TurnReleased))
                    {
                        turn.finish_deadline_interrupt();
                    }
                }
            }),
        )
        .map(|task| (task, scope))
}

pub(super) async fn reap_finished(
    active: &ActiveSlot,
    services: &HostServices,
    execution_host_id: &swallowtail_core::ExecutionHostId,
    bounded: &DeadlineBound,
    connection: &SdkConnection,
) {
    let finished = {
        let mut active = active.lock_unpoisoned();
        if active
            .as_ref()
            .is_some_and(|active| connection.may_release_turn(&active.turn))
        {
            active.take()
        } else {
            None
        }
    };
    if let Some(mut active) = finished
        && let Some(task) = active.deadline_task.take()
    {
        // Bounded by the incoming turn's own deadline: joining a task that has
        // not finished would otherwise block this thread inside the join on
        // hosts whose handles own their worker.
        let _ = swallowtail_runtime::ReapedTask::for_host(
            services,
            execution_host_id.clone(),
            active.deadline_scope.clone(),
            task,
        )
        .join_within(bounded)
        .await;
    }
}
