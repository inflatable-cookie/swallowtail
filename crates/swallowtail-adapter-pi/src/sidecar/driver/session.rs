use super::guardian::CleanupGuardian;
use super::handle::{PiSdkSidecarTurnBinding, PiSdkSidecarTurnHandle, SessionCancellation};
use super::input::{SharedAttachmentMaterialization, prepare_attachment};
use super::validation::validate_turn;
use crate::driver::{ABORT_ACKNOWLEDGEMENT_GRACE, grace_deadline, run_before_deadline};
use crate::failure::failure;
use crate::sidecar::connection::SidecarConnection;
use crate::sidecar::turn::SidecarActiveTurn;
use crate::sidecar::wire::PiSdkSidecarCommand;
use serde_json::json;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{
    BoxFuture, CancellationControl, CleanupOutcome, ControlPriority, Controlled, DeadlineBound,
    HostServices, InteractiveSessionHandle, JoinedTask, RequestId, RuntimeFailure,
    RuntimeSessionId, ScopeId, SessionResumeBinding, TurnHandle, TurnRequest, race_with_controls,
};

pub(super) mod cleanup;

const PROMPT_TIMEOUT_CODE: &str = "swallowtail.pi.sdk-sidecar.prompt_timed_out";
const PROMPT_TIMEOUT_MESSAGE: &str = "Pi SDK sidecar prompt timed out before acceptance";

pub(super) fn cleanup_failure(code: &'static str, message: &'static str) -> CleanupOutcome {
    CleanupOutcome::Failed(swallowtail_core::SafeDiagnostic::new(code, message))
}

pub(super) type ActiveSlot = Arc<Mutex<Option<ActiveTask>>>;

pub(super) struct ActiveTask {
    pub(super) turn: Arc<SidecarActiveTurn>,
    pub(super) deadline_task: Option<Box<dyn JoinedTask>>,
    pub(super) attachment: SharedAttachmentMaterialization,
}

pub(super) struct PiSdkSidecarSessionHandle {
    pub(super) request_id: RequestId,
    pub(super) runtime_id: RuntimeSessionId,
    pub(super) execution_host_id: swallowtail_core::ExecutionHostId,
    pub(super) binding: SessionResumeBinding,
    pub(super) connection: Arc<SidecarConnection>,
    pub(super) cancellation: SessionCancellation,
    pub(super) guardian: CleanupGuardian,
    pub(super) active: ActiveSlot,
    pub(super) completed_prompts: Arc<AtomicU32>,
    pub(super) image_attachments: bool,
    pub(super) reasoning_mode: Option<swallowtail_core::ReasoningMode>,
}

impl InteractiveSessionHandle for PiSdkSidecarSessionHandle {
    fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    fn session_id(&self) -> &RuntimeSessionId {
        &self.runtime_id
    }

    fn provider_session_ref(&self) -> Option<&swallowtail_core::SessionRef> {
        Some(self.binding.provider_session_ref())
    }

    fn resume_binding(&self) -> Option<&SessionResumeBinding> {
        Some(&self.binding)
    }

    fn reasoning_effort(&self) -> Option<swallowtail_runtime::SessionReasoningEffort> {
        self.reasoning_mode
            .clone()
            .map(swallowtail_runtime::SessionReasoningEffort::Confirmed)
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    fn start_turn<'a>(
        &'a mut self,
        request: TurnRequest,
        services: HostServices,
    ) -> BoxFuture<'a, Result<Box<dyn TurnHandle>, RuntimeFailure>> {
        Box::pin(async move {
            services.require_execution_host(&self.execution_host_id)?;
            validate_turn(&request, &services, self.image_attachments)?;
            let deadline = request.deadline().expect("validated turn deadline");
            let reap_bound = DeadlineBound::new(
                services
                    .time()
                    .expect("validated sidecar time service")
                    .clone(),
                deadline,
            );
            let attachment = run_before_deadline(
                async {
                    reap_finished_before(&self.active, &reap_bound).await?;
                    if self.completed_prompts.load(Ordering::SeqCst) >= 2 {
                        return Err(failure(
                            "swallowtail.pi.sdk-sidecar.prompt_limit_reached",
                            "Pi SDK sidecar session reached its completed prompt limit",
                        ));
                    }
                    if self.active.lock_unpoisoned().is_some() {
                        return Err(failure(
                            "swallowtail.pi.sdk-sidecar.turn_active",
                            "Pi SDK sidecar session already has an active turn",
                        ));
                    }
                    let turn_scope = ScopeId::new(format!(
                        "pi-sdk-sidecar:turn:{}",
                        request.turn_id().as_str()
                    ))
                    .map_err(|_| {
                        failure(
                            "swallowtail.pi.sdk-sidecar.scope_invalid",
                            "Pi SDK sidecar turn scope was invalid",
                        )
                    })?;
                    prepare_attachment(request.attachments().next().cloned(), &services, turn_scope)
                        .await
                },
                Some(deadline),
                &services,
                PROMPT_TIMEOUT_CODE,
                PROMPT_TIMEOUT_MESSAGE,
            )
            .await?;
            // Preparation may become ready on the same poll as the deadline.
            if services
                .time()
                .expect("validated sidecar time service")
                .now()
                >= deadline.instant()
            {
                return Err(failure(PROMPT_TIMEOUT_CODE, PROMPT_TIMEOUT_MESSAGE));
            }
            let (turn, events, terminal) = SidecarActiveTurn::new(
                request.turn_id().clone(),
                Arc::clone(&self.completed_prompts),
            )?;
            let materialization = attachment
                .as_ref()
                .map_or_else(SharedAttachmentMaterialization::default, |input| {
                    input.materialization()
                });
            if let Err(error) = self.connection.set_active_turn(Arc::clone(&turn)) {
                let _ = materialization.release().await;
                return Err(error);
            }
            // Spawn the deadline watcher before sending `prompt` so a spawn
            // failure rolls back cleanly without dispatching provider work, but
            // keep it parked on `arm_rx` until `prompt` is accepted so
            // `start_turn` remains the sole deadline owner during dispatch.
            // Store the task in `self.active` immediately and bind `arm_tx` to
            // `PendingStartGuard` so dropping a pending `start_turn` future
            // disarms the task before `session.close()` joins it.
            let (arm_tx, arm_rx) = futures_channel::oneshot::channel();
            let deadline_task = match spawn_deadline(
                &services,
                Arc::clone(&self.connection),
                Arc::clone(&turn),
                deadline,
                arm_rx,
            ) {
                Ok(task) => task,
                Err(error) => {
                    turn.fail_connection(error.diagnostic().clone());
                    self.connection.clear_active_turn(&turn);
                    let _ = materialization.release().await;
                    return Err(error);
                }
            };
            *self.active.lock_unpoisoned() = Some(ActiveTask {
                turn: Arc::clone(&turn),
                deadline_task: Some(deadline_task),
                attachment: materialization.clone(),
            });
            let prompt_dispatched = Arc::new(std::sync::atomic::AtomicBool::new(false));
            struct PendingStartGuard<'a> {
                arm_tx: Option<futures_channel::oneshot::Sender<()>>,
                connection: &'a Arc<SidecarConnection>,
                turn: &'a Arc<SidecarActiveTurn>,
                dispatched: Arc<std::sync::atomic::AtomicBool>,
                active: bool,
            }
            impl PendingStartGuard<'_> {
                fn accept(mut self) {
                    if let Some(arm_tx) = self.arm_tx.take() {
                        let _ = arm_tx.send(());
                    }
                    self.active = false;
                }

                fn disarm(mut self) {
                    drop(self.arm_tx.take());
                    self.active = false;
                }
            }
            impl Drop for PendingStartGuard<'_> {
                fn drop(&mut self) {
                    // Always disarm `spawn_deadline` first so any subsequent
                    // join (including join-on-drop hosts) never deadlocks.
                    drop(self.arm_tx.take());
                    if !self.active {
                        return;
                    }
                    if self.dispatched.load(Ordering::SeqCst) {
                        let _ = self.connection.close_on_rejected_abort(
                            self.turn,
                            swallowtail_core::SafeDiagnostic::new(
                                "swallowtail.pi.sdk-sidecar.prompt_abandoned",
                                "Pi SDK sidecar prompt dispatch was dropped before acceptance",
                            ),
                        );
                    } else {
                        self.turn
                            .fail_connection(swallowtail_core::SafeDiagnostic::new(
                                "swallowtail.pi.sdk-sidecar.prompt_abandoned",
                                "Pi SDK sidecar prompt startup was dropped before dispatch",
                            ));
                        self.connection.clear_active_turn(self.turn);
                    }
                }
            }
            let guard = PendingStartGuard {
                arm_tx: Some(arm_tx),
                connection: &self.connection,
                turn: &turn,
                dispatched: Arc::clone(&prompt_dispatched),
                active: true,
            };
            let mut params =
                json!({"turnId": request.turn_id().as_str(), "text": request.content().as_str()});
            if let Some(attachment) = attachment {
                params["images"] = json!([{
                    "data": attachment.encoded(),
                    "mimeType": "image/png"
                }]);
            }
            let response = run_before_deadline(
                async {
                    self.connection
                        .reserve_caller_turn_id(request.turn_id().as_str())?;
                    let id = self.connection.next_command_id("prompt");
                    self.connection
                        .command_tracked(
                            id,
                            PiSdkSidecarCommand::Prompt,
                            params,
                            &prompt_dispatched,
                        )
                        .await
                },
                Some(deadline),
                &services,
                PROMPT_TIMEOUT_CODE,
                PROMPT_TIMEOUT_MESSAGE,
            )
            .await;
            match response {
                Ok(response) if response.success => {
                    guard.accept();
                    Ok(Box::new(PiSdkSidecarTurnHandle::new(
                        request.turn_id().clone(),
                        events,
                        Box::pin(terminal),
                        PiSdkSidecarTurnBinding {
                            connection: Arc::clone(&self.connection),
                            turn,
                            active: Arc::clone(&self.active),
                            attachment: materialization,
                        },
                    )) as Box<dyn TurnHandle>)
                }
                Ok(_) => {
                    guard.disarm();
                    turn.fail_connection(swallowtail_core::SafeDiagnostic::new(
                        "swallowtail.pi.sdk-sidecar.prompt_rejected",
                        "Pi SDK sidecar rejected the prompt before acceptance",
                    ));
                    self.connection.clear_active_turn(&turn);
                    let _ = reap_finished(&self.active).await;
                    let _ = materialization.release().await;
                    Err(failure(
                        "swallowtail.pi.sdk-sidecar.prompt_rejected",
                        "Pi SDK sidecar rejected the prompt before acceptance",
                    ))
                }
                Err(error) => {
                    guard.disarm();
                    if error.diagnostic().code() == PROMPT_TIMEOUT_CODE
                        && prompt_dispatched.load(Ordering::SeqCst)
                    {
                        // The prompt write may have already reached the sidecar
                        // with unconfirmed settlement. Close this exact
                        // connection and force-stop so live work cannot outlive
                        // the timed-out call or collide with a subsequent turn.
                        turn.mark_timed_out();
                        if self
                            .connection
                            .close_on_rejected_abort(&turn, error.diagnostic().clone())
                        {
                            let _ = self.connection.force_stop().await;
                        }
                    } else {
                        turn.fail_connection(error.diagnostic().clone());
                        self.connection.clear_active_turn(&turn);
                    }
                    let _ = reap_finished(&self.active).await;
                    let _ = materialization.release().await;
                    Err(error)
                }
            }
        })
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        &self.cancellation
    }

    fn close(
        mut self: Box<Self>,
        request: swallowtail_runtime::SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        let execution_host_id = self.execution_host_id.clone();
        swallowtail_runtime::bound_session_cleanup(
            execution_host_id,
            request,
            services,
            Box::pin(async move {
                self.guardian.owned.hard_deadline = Some(request.deadline());
                self.guardian.finish().await
            }),
        )
    }
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn spawn_deadline(
    services: &HostServices,
    connection: Arc<SidecarConnection>,
    turn: Arc<SidecarActiveTurn>,
    deadline: swallowtail_runtime::Deadline,
    arm: futures_channel::oneshot::Receiver<()>,
) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
    let time = services
        .time()
        .cloned()
        .expect("validated sidecar time service");
    let mut wait = time.wait_until(deadline);
    let mut finished = Box::pin(turn.finished_future());
    let deadline_turn = Arc::clone(&turn);
    let deadline_services = services.clone();
    let scope = ScopeId::new(format!(
        "pi-sdk-sidecar:deadline:{}",
        turn.runtime_id().as_str()
    ))
    .map_err(|_| {
        failure(
            "swallowtail.pi.sdk-sidecar.scope_invalid",
            "Pi SDK sidecar scope was invalid",
        )
    })?;
    services
        .task()
        .expect("validated sidecar task service")
        .spawn(
            scope,
            Box::pin(async move {
                if arm.await.is_err() {
                    return;
                }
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
                if timed_out {
                    deadline_turn.mark_timed_out();
                    let id = connection.next_command_id("deadline-abort");
                    let abort = run_before_deadline(
                        connection.abort_command(id, &deadline_turn),
                        grace_deadline(&deadline_services, ABORT_ACKNOWLEDGEMENT_GRACE),
                        &deadline_services,
                        "swallowtail.pi.sdk-sidecar.deadline_abort_timed_out",
                        "Pi SDK sidecar deadline abort timed out awaiting acknowledgement",
                    )
                    .await;
                    if !matches!(abort, Ok(response) if response.success) {
                        let diagnostic = swallowtail_core::SafeDiagnostic::new(
                            "swallowtail.pi.sdk-sidecar.deadline_abort_failed",
                            "Pi SDK sidecar could not abort the turn after its deadline elapsed",
                        );
                        if connection.close_on_rejected_abort(&deadline_turn, diagnostic) {
                            let _ = connection.force_stop().await;
                        }
                    }
                }
            }),
        )
}

/// Joins the active turn's deadline task and releases its attachment when a
/// sidecar session closes. Each failure merges into the returned outcome.
pub(super) async fn settle_deadline_and_attachment(
    deadline_task: Option<Box<dyn JoinedTask>>,
    attachment: SharedAttachmentMaterialization,
) -> CleanupOutcome {
    let deadline = match deadline_task {
        Some(task) => match task.join().await {
            Ok(()) => CleanupOutcome::Clean,
            Err(_) => cleanup_failure(
                "swallowtail.pi.sdk-sidecar.deadline_join_failed",
                "Pi SDK sidecar deadline task did not join cleanly",
            ),
        },
        None => CleanupOutcome::NotApplicable,
    };
    CleanupOutcome::merge(deadline, attachment.release().await)
}

#[cfg(test)]
#[path = "session/tests.rs"]
mod tests;

fn take_finished(active: &ActiveSlot) -> Option<ActiveTask> {
    let mut slot = active.lock_unpoisoned();
    if slot
        .as_ref()
        .is_some_and(|active| active.turn.is_finished())
    {
        slot.take()
    } else {
        None
    }
}

async fn join_and_release_attachment(mut active: ActiveTask) -> Result<(), RuntimeFailure> {
    let join_result = match active.deadline_task.take() {
        Some(task) => task.join().await,
        None => Ok(()),
    };
    let attachment_cleanup = active.attachment.release().await;
    join_result?;
    if matches!(attachment_cleanup, CleanupOutcome::Failed(_)) {
        return Err(failure(
            "swallowtail.pi.sdk-sidecar.attachment_cleanup_failed",
            "Pi SDK sidecar attachment cleanup failed",
        ));
    }
    Ok(())
}

/// Reaps the previous turn's watcher without a bound. Only used after a
/// failed prompt dispatch, where the watcher was disarmed before it could
/// be paused in force-stop, so its join settles on its own.
async fn reap_finished(active: &ActiveSlot) -> Result<(), RuntimeFailure> {
    if let Some(finished) = take_finished(active) {
        join_and_release_attachment(finished).await?;
    }
    Ok(())
}

/// Reaps the previous turn's watcher bounded by the next turn's deadline.
///
/// A terminal previous turn can still own a live watcher: the failed-abort
/// path marks the turn terminal, then awaits process force-stop on that
/// watcher. Polling an ordinary host join here would block the calling
/// thread (a local host joins its worker on first poll), so the deadline
/// could never interrupt it. Wait only on the task's non-blocking
/// finished observation inside `bound`; call `join` once it reports
/// finished, where it cannot block on task work.
///
/// The [`ActiveTask`] stays in its slot for the whole wait and is taken
/// only once the watcher reports finished. Expiry, dropping the
/// `start_turn` future mid-wait, and the outer deadline race dropping the
/// preparation block therefore all leave watcher and attachment lease in
/// the slot for a later reap or session close; expiry additionally fails
/// the next turn with the prompt timeout before any dispatch.
async fn reap_finished_before(
    active: &ActiveSlot,
    bound: &DeadlineBound,
) -> Result<(), RuntimeFailure> {
    let has_finished_turn = active
        .lock_unpoisoned()
        .as_ref()
        .is_some_and(|active| active.turn.is_finished());
    if !has_finished_turn {
        return Ok(());
    }
    let has_watcher = active
        .lock_unpoisoned()
        .as_ref()
        .is_some_and(|active| active.deadline_task.is_some());
    if !has_watcher {
        if let Some(finished) = take_finished(active) {
            return join_and_release_attachment(finished).await;
        }
        return Ok(());
    }
    // Observe the watcher through the slot mutex, mirroring the reap
    // guardian: a borrowed `&dyn JoinedTask` in the wait future would keep
    // the whole `start_turn` future from being `Send`.
    let waited = bound.run(WatcherFinished(Arc::clone(active))).await;
    if waited.is_none() {
        return Err(failure(PROMPT_TIMEOUT_CODE, PROMPT_TIMEOUT_MESSAGE));
    }
    // Finished observed: take the task now, never before. If another
    // owner (turn-handle close) already took it, there is nothing to reap.
    if let Some(finished) = take_finished(active) {
        join_and_release_attachment(finished).await?;
    }
    Ok(())
}

/// Resolves when the watcher in the active slot reports finished, using
/// only the trait's non-blocking observation. Never calls `join` and
/// never removes the task from the slot, so dropping this future leaves
/// the watcher owned by the slot.
struct WatcherFinished(ActiveSlot);

impl Future for WatcherFinished {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let slot = self.0.lock_unpoisoned();
        let Some(task) = slot
            .as_ref()
            .and_then(|active| active.deadline_task.as_ref())
        else {
            return Poll::Ready(());
        };
        if task.is_finished() {
            return Poll::Ready(());
        }
        task.register_waker(context.waker());
        // Registering can race the task's own final notification; the second
        // observation closes that race without sleeping or blocking.
        if task.is_finished() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
