use super::{V2SessionHandle, cleanup_from_result};
use crate::driver::input;
use crate::failure::failure;
use crate::http_v2::{callbacks::V2CallbackHub, complete_before_deadline, malformed, post};
use crate::managed::{ControlEndpoint, PromptBudget};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use swallowtail_core::{CancellationScope, sync::MutexExt as _};
use swallowtail_runtime::{
    BoxFuture, CallbackAbandonment, CancellationAcknowledgement, CancellationControl,
    CleanupOutcome, Deadline, HostServices, JoinedTask, OperationDetachmentAcknowledgement,
    OperationDetachmentControl, OperationDetachmentScope, RuntimeFailure, ScopeId,
};
use swallowtail_transport_http::HttpTransport;

const INTERRUPT_CLEANUP_BUDGET: Duration = Duration::from_millis(500);

pub(super) struct ActiveTurn {
    pub(super) task: Option<Box<dyn JoinedTask>>,
    pub(super) cancellation: Arc<V2TurnCancellation>,
    pub(super) detachment: Option<Arc<V2TurnDetachment>>,
    pub(super) terminal: Arc<AtomicBool>,
    pub(super) attachment: input::SharedAttachment,
}

pub(super) type ActiveSlot = Arc<Mutex<Option<ActiveTurn>>>;

pub(super) struct V2SessionCancellation {
    pub(super) active: ActiveSlot,
    pub(super) requested: AtomicBool,
}

impl CancellationControl for V2SessionCancellation {
    fn scope(&self) -> CancellationScope {
        CancellationScope::InteractiveSession
    }

    fn request(&self) -> BoxFuture<'_, Result<CancellationAcknowledgement, RuntimeFailure>> {
        Box::pin(async move {
            let already = self.requested.swap(true, Ordering::SeqCst);
            let active = self
                .active
                .lock_unpoisoned()
                .as_ref()
                .map(|turn| Arc::clone(&turn.cancellation));
            if let Some(turn) = active {
                let _ = turn.request().await?;
            }
            Ok(if already {
                CancellationAcknowledgement::AlreadyRequested
            } else {
                CancellationAcknowledgement::Requested
            })
        })
    }
}

impl V2SessionHandle {
    pub(super) async fn stop_active_turn(&mut self) -> CleanupOutcome {
        let active = self.active.lock_unpoisoned().as_ref().map(|turn| {
            (
                Arc::clone(&turn.cancellation),
                turn.detachment.clone(),
                Arc::clone(&turn.terminal),
                turn.attachment.clone(),
            )
        });
        let cancel_cleanup = match &active {
            Some((cancellation, detachment, terminal, _))
                if !terminal.load(Ordering::SeqCst)
                    && !detachment
                        .as_ref()
                        .is_some_and(|detachment| detachment.is_requested()) =>
            {
                cancellation_cleanup(cancellation.request_bounded().await)
            }
            _ => CleanupOutcome::NotApplicable,
        };
        let join_cleanup = join_active(&self.active).await;
        let attachment_cleanup = match active {
            Some((_, _, _, attachment)) => attachment.release().await,
            None => CleanupOutcome::NotApplicable,
        };
        CleanupOutcome::merge(
            CleanupOutcome::merge(cancel_cleanup, join_cleanup),
            attachment_cleanup,
        )
    }
}

pub(super) struct V2TurnCancellation {
    pub(super) scope: ScopeId,
    pub(super) session_id: String,
    pub(super) endpoint: ControlEndpoint,
    pub(super) services: HostServices,
    pub(super) stream_cancelled: Arc<AtomicBool>,
    pub(super) requested: AtomicBool,
    pub(super) callbacks: Option<V2CallbackHub>,
    pub(super) budget: Option<Arc<PromptBudget>>,
}

impl V2TurnCancellation {
    pub(super) fn is_requested(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }

    async fn request_with_deadline(
        &self,
        interrupt_deadline: Option<Deadline>,
    ) -> Result<CancellationAcknowledgement, RuntimeFailure> {
        let already = self.requested.swap(true, Ordering::SeqCst);
        if let Some(budget) = &self.budget {
            budget.close();
        }
        self.stream_cancelled.store(true, Ordering::SeqCst);
        if let Some(callbacks) = &self.callbacks {
            callbacks.abandon(CallbackAbandonment::TurnCancelled);
        }
        if already {
            return Ok(CancellationAcknowledgement::AlreadyRequested);
        }
        let interrupt_cancelled = Arc::new(AtomicBool::new(false));
        let interrupt_req_cancelled = Arc::clone(&interrupt_cancelled);
        let path = format!("/api/session/{}/interrupt", self.session_id);
        let response = complete_before_deadline(
            async {
                HttpTransport::new()
                    .execute(
                        self.scope.clone(),
                        &self.endpoint.url,
                        self.endpoint.request(post(path, None)),
                        &self.services,
                        interrupt_req_cancelled,
                    )
                    .await
                    .map_err(crate::transport::transport_failure)
            },
            interrupt_deadline,
            &self.services,
            interrupt_cancelled,
            "swallowtail.opencode.v2.interrupt_timed_out",
            "OpenCode v2 interrupt request timed out",
        )
        .await?;
        #[derive(Deserialize)]
        struct InterruptResponse {
            interrupted: bool,
        }
        if response.status != 200 {
            return Err(failure(
                "swallowtail.opencode.v2.interrupt_failed",
                "OpenCode v2 interrupt request did not succeed",
            ));
        }
        let parsed: InterruptResponse =
            serde_json::from_slice(&response.body).map_err(|_| malformed())?;
        if !parsed.interrupted {
            return Err(failure(
                "swallowtail.opencode.v2.interrupt_not_applied",
                "OpenCode v2 did not acknowledge active session interruption",
            ));
        }
        Ok(CancellationAcknowledgement::Requested)
    }

    pub(super) async fn request_bounded(
        &self,
    ) -> Result<CancellationAcknowledgement, RuntimeFailure> {
        let deadline = self
            .services
            .time()
            .map(|time| Deadline::at(time.now().saturating_add_duration(INTERRUPT_CLEANUP_BUDGET)));
        self.request_with_deadline(deadline).await
    }
}

impl CancellationControl for V2TurnCancellation {
    fn scope(&self) -> CancellationScope {
        CancellationScope::ActiveTurn
    }

    fn request(&self) -> BoxFuture<'_, Result<CancellationAcknowledgement, RuntimeFailure>> {
        Box::pin(async move { self.request_with_deadline(None).await })
    }
}

pub(super) struct V2TurnDetachment {
    pub(super) stream_cancelled: Arc<AtomicBool>,
    pub(super) terminal: Arc<AtomicBool>,
    pub(super) cancellation: Arc<V2TurnCancellation>,
    pub(super) requested: AtomicBool,
}

impl V2TurnDetachment {
    pub(super) fn is_requested(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }
}

impl OperationDetachmentControl for V2TurnDetachment {
    fn scope(&self) -> OperationDetachmentScope {
        OperationDetachmentScope::ActiveTurn
    }

    fn request(&self) -> BoxFuture<'_, Result<OperationDetachmentAcknowledgement, RuntimeFailure>> {
        Box::pin(async move {
            if self.cancellation.is_requested() {
                return Err(failure(
                    "swallowtail.opencode.v2.detachment_cancelled",
                    "OpenCode v2 turn cancellation already won operation disposition",
                ));
            }
            if self.is_requested() {
                return Ok(OperationDetachmentAcknowledgement::AlreadyRequested);
            }
            if self.terminal.load(Ordering::SeqCst) {
                return Err(failure(
                    "swallowtail.opencode.v2.detachment_terminal",
                    "OpenCode v2 turn already reached local terminal state",
                ));
            }
            let already = self.requested.swap(true, Ordering::SeqCst);
            if self.cancellation.is_requested() {
                return Err(failure(
                    "swallowtail.opencode.v2.detachment_cancelled",
                    "OpenCode v2 turn cancellation won operation disposition",
                ));
            }
            // Close only the local SSE subscription; never call session.interrupt or session.background.
            self.stream_cancelled.store(true, Ordering::SeqCst);
            Ok(if already {
                OperationDetachmentAcknowledgement::AlreadyRequested
            } else {
                OperationDetachmentAcknowledgement::Requested
            })
        })
    }
}

pub(super) fn cancellation_cleanup(
    result: Result<CancellationAcknowledgement, RuntimeFailure>,
) -> CleanupOutcome {
    match result {
        Ok(_) => CleanupOutcome::NotApplicable,
        Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
    }
}

pub(super) async fn reap_finished(active: &ActiveSlot) -> Result<(), RuntimeFailure> {
    let finished = {
        let mut slot = active.lock_unpoisoned();
        if slot
            .as_ref()
            .is_some_and(|turn| turn.terminal.load(Ordering::SeqCst))
        {
            slot.take()
        } else {
            None
        }
    };
    if let Some(mut turn) = finished {
        if let Some(task) = turn.task.take() {
            let _ = task.join().await;
        }
        let _ = turn.attachment.release().await;
    }
    Ok(())
}

pub(super) async fn join_active(active: &ActiveSlot) -> CleanupOutcome {
    let task = {
        let mut slot = active.lock_unpoisoned();
        slot.take().and_then(|mut turn| turn.task.take())
    };
    match task {
        Some(task) => cleanup_from_result(task.join().await),
        None => CleanupOutcome::NotApplicable,
    }
}
