use super::{CodexSessionHandle, CodexTurnHandle, TurnCancellation};
use crate::chatgpt_preflight::{AccountGuardOutcome, check_account_guard};
use crate::native_sign_in::verify_ordinary_signed_in_account;
use crate::process_close::close_budget;
use crate::registered_tools::CodexRegisteredTurn;
use crate::rpc::{RpcConnection, failure};
use crate::turn_state::{ActiveTurn, malformed_notification};
use futures_util::future::{Either, select};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use swallowtail_core::{SessionRef, TurnRef};
use swallowtail_runtime::{
    BoxFuture, CancellationControl, CleanupOutcome, HostServices, InteractiveSessionHandle,
    JoinedTask, RegisteredToolCleanupCause, RequestId, RuntimeFailure, RuntimeSessionId,
    SessionResumeBinding, TerminalStatus, TurnHandle, TurnRequest,
};
impl InteractiveSessionHandle for CodexSessionHandle {
    fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    fn session_id(&self) -> &RuntimeSessionId {
        &self.runtime_id
    }

    fn provider_session_ref(&self) -> Option<&SessionRef> {
        Some(self.resume_binding.provider_session_ref())
    }

    fn resume_binding(&self) -> Option<&SessionResumeBinding> {
        Some(&self.resume_binding)
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    fn reasoning_effort(&self) -> Option<swallowtail_runtime::SessionReasoningEffort> {
        self.runtime.reasoning_effort.as_deref().map(|effort| {
            swallowtail_runtime::SessionReasoningEffort::Requested(
                swallowtail_core::ReasoningMode::new(effort)
                    .expect("validated Codex reasoning effort is a valid reasoning mode"),
            )
        })
    }

    fn set_reasoning_effort(
        &mut self,
        effort: swallowtail_core::ReasoningMode,
    ) -> BoxFuture<'_, Result<swallowtail_runtime::SessionReasoningEffort, RuntimeFailure>> {
        let result = match self.runtime.reasoning_effort.as_deref() {
            None => Err(failure(
                "swallowtail.codex.app_server.reasoning_selection_unplanned",
                "Codex session plan does not admit reasoning effort selection",
            )),
            Some(planned) if planned == effort.as_str() => Ok(
                swallowtail_runtime::SessionReasoningEffort::Requested(effort),
            ),
            Some(_) => Err(failure(
                "swallowtail.codex.app_server.reasoning_effort_not_admitted",
                "Codex session plan does not admit changing to a different reasoning effort",
            )),
        };
        Box::pin(async move { result })
    }

    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    fn start_turn<'a>(
        &'a mut self,
        request: TurnRequest,
        services: HostServices,
    ) -> BoxFuture<'a, Result<Box<dyn TurnHandle>, RuntimeFailure>> {
        Box::pin(async move {
            services.require_execution_host(self.resume_binding.execution_host_id())?;
            validate_turn_request(&request, self.runtime.deadline_planned, &services)?;
            if let Some(guard) = self.signed_in_guard.clone() {
                if let Some(baseline) = self.account_guard
                    && let AccountGuardOutcome::Invalidated(refusal) =
                        check_account_guard(baseline, self.connection.account_update_snapshot())
                {
                    return Err(failure(refusal.diagnostic_code(), refusal.summary()));
                }
                let (_observed, verified_snapshot) = verify_ordinary_signed_in_account(
                    &self.connection,
                    &self.access,
                    Some((&guard.fingerprint, Some(guard.plan))),
                )
                .await?;
                self.account_guard = Some(verified_snapshot);
            } else if let Some(baseline) = self.account_guard {
                match check_account_guard(baseline, self.connection.account_update_snapshot()) {
                    AccountGuardOutcome::Clear => {}
                    AccountGuardOutcome::ReverifyRequired => {
                        return Err(failure(
                            "swallowtail.codex.preflight.reverify_required",
                            "Codex account/updated workspaceRoutingReady requires re-verification before turn/start",
                        ));
                    }
                    AccountGuardOutcome::Invalidated(refusal) => {
                        return Err(failure(refusal.diagnostic_code(), refusal.summary()));
                    }
                }
            }
            let runtime_id = request.turn_id().clone();
            let provider_thread_id = self
                .resume_binding
                .provider_session_ref()
                .as_provider_value()
                .to_owned();
            // The registered lease reaches ready before any provider dispatch.
            let registered = match self.runtime.registered.as_ref() {
                Some(runtime) => Some(
                    runtime
                        .open_turn(
                            &services,
                            self.resume_binding.configured_instance_id().clone(),
                            runtime_id.clone(),
                            request.deadline(),
                            Arc::downgrade(&self.connection),
                        )
                        .await?,
                ),
                None => None,
            };
            let (turn, events, callbacks, terminal) = match ActiveTurn::new(
                runtime_id.clone(),
                request.deadline(),
                self.runtime.declared_tools.clone(),
                registered.clone(),
                self.runtime.provider_requests.clone(),
                provider_thread_id.clone(),
                Arc::downgrade(&self.connection),
                self.runtime.turn_observation.clone(),
                self.access.trusted_root().map(str::to_owned),
            ) {
                Ok(parts) => parts,
                Err(error) => {
                    close_registered(registered.as_ref()).await;
                    return Err(error);
                }
            };
            // Registered tools are dispatched by the kernel, not by a consumer
            // callback, so they never expose a callback exchange on their own.
            let exposes_callbacks = (!self.runtime.declared_tools.is_empty()
                && registered.is_none())
                || self.runtime.provider_requests.observed_extensions().len() != 0
                || self.runtime.provider_requests.exchanged_extensions().len() != 0;
            let callbacks = exposes_callbacks.then_some(callbacks);
            if let Err(error) = self
                .connection
                .install_active_turn_guarded(Arc::clone(&turn), self.account_guard)
            {
                close_registered(registered.as_ref()).await;
                return Err(error);
            }
            let mut params = serde_json::json!({
                "threadId": provider_thread_id,
                "input": [{"type": "text", "text": request.content().as_str()}]
            });
            if let Some(effort) = &self.runtime.reasoning_effort {
                params
                    .as_object_mut()
                    .expect("static turn/start parameters are an object")
                    .insert("effort".to_owned(), Value::String(effort.clone()));
            }
            if let Some(mode) = &self.runtime.collaboration_mode {
                params
                    .as_object_mut()
                    .expect("static turn/start parameters are an object")
                    .insert("collaborationMode".to_owned(), mode.clone());
            }
            if let Some(environments) = self.access.trusted_local_environments() {
                params["environments"] = environments;
            }
            if let Some(policy) = &self.runtime.turn_sandbox_policy {
                params
                    .as_object_mut()
                    .expect("static turn/start parameters are an object")
                    .insert("sandboxPolicy".to_owned(), policy.clone());
            }
            if self.access.is_read_only_trusted_project() {
                params["approvalPolicy"] = serde_json::json!("never");
                params["approvalsReviewer"] = serde_json::json!("user");
            }
            let response = if self.access.trusted_root().is_some() {
                self.connection
                    .start_native_turn(params, Arc::clone(&turn))
                    .await
            } else {
                self.connection.request("turn/start", params).await
            };
            let response = match response {
                Ok(response) => response,
                Err(error) => {
                    close_registered(registered.as_ref()).await;
                    self.connection.clear_active_turn(&turn);
                    turn.finish(
                        TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                        CleanupOutcome::NotApplicable,
                    );
                    return Err(error);
                }
            };
            let provider_id = response
                .get("turn")
                .and_then(|turn| turn.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let provider_id = match provider_id {
                Some(provider_id) => provider_id,
                None => {
                    close_registered(registered.as_ref()).await;
                    self.connection.clear_active_turn(&turn);
                    let error = malformed_notification();
                    turn.finish(
                        TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                        CleanupOutcome::NotApplicable,
                    );
                    return Err(error);
                }
            };
            if let Err(error) = turn.set_provider_id(&provider_id) {
                close_registered(registered.as_ref()).await;
                self.connection.clear_active_turn(&turn);
                turn.finish(
                    TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                    CleanupOutcome::NotApplicable,
                );
                return Err(error);
            }
            let provider_ref = match TurnRef::new(&provider_id) {
                Ok(provider_ref) => provider_ref,
                Err(_) => {
                    close_registered(registered.as_ref()).await;
                    self.connection.clear_active_turn(&turn);
                    let error = malformed_notification();
                    turn.finish(
                        TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                        CleanupOutcome::NotApplicable,
                    );
                    return Err(error);
                }
            };
            let deadline_task = match start_deadline_task(
                &request,
                &services,
                Arc::clone(&turn),
                Arc::clone(&self.connection),
                provider_thread_id.clone(),
                provider_id.clone(),
            ) {
                Ok(task) => task,
                Err(error) => {
                    turn.mark_cancelled();
                    let _ = self
                        .connection
                        .request_without_waiting(
                            "turn/interrupt",
                            serde_json::json!({
                                "threadId": provider_thread_id,
                                "turnId": provider_id
                            }),
                        )
                        .await;
                    close_registered(registered.as_ref()).await;
                    turn.finish(
                        TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                        CleanupOutcome::NotApplicable,
                    );
                    self.connection.clear_active_turn(&turn);
                    return Err(error);
                }
            };
            Ok(Box::new(CodexTurnHandle {
                runtime_id,
                provider_ref,
                events: Some(events),
                callbacks,
                terminal: Some(Box::pin(terminal)),
                cancellation: TurnCancellation {
                    connection: Arc::clone(&self.connection),
                    thread_id: provider_thread_id,
                    turn_id: provider_id,
                    turn,
                    requested: AtomicBool::new(false),
                },
                deadline_task,
                registered,
            }) as Box<dyn TurnHandle>)
        })
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        &self.cancellation
    }

    fn close(
        self: Box<Self>,
        request: swallowtail_runtime::SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        let execution_host_id = self.resume_binding.execution_host_id().clone();
        let budget = close_budget(&services, Some(request.deadline()));
        swallowtail_runtime::bound_session_cleanup(
            execution_host_id,
            request,
            services,
            Box::pin(async move {
                let close = self.connection.close_input().await;
                let join = self
                    .task
                    .join_or_escalate_with_abort(self.connection.process(), budget, || {
                        self.connection.abort_pump();
                    })
                    .await;
                let process_cleanup = if close.is_err() || join.is_err() {
                    CleanupOutcome::Failed(swallowtail_core::SafeDiagnostic::new(
                        "swallowtail.codex.app_server.session_close_failed",
                        "Codex app-server session cleanup failed",
                    ))
                } else {
                    self.connection.cleanup_outcome()
                };
                let resource_cleanup = self.access.release().await;
                CleanupOutcome::merge(process_cleanup, resource_cleanup)
            }),
        )
    }
}

async fn close_registered(registered: Option<&Arc<CodexRegisteredTurn>>) {
    if let Some(registered) = registered {
        let _ = registered
            .close(RegisteredToolCleanupCause::ProviderFailure)
            .await;
    }
}

fn validate_turn_request(
    request: &TurnRequest,
    deadline_planned: bool,
    services: &HostServices,
) -> Result<(), RuntimeFailure> {
    if request.deadline().is_some()
        && (!deadline_planned || services.time().is_none() || services.task().is_none())
    {
        return Err(failure(
            "swallowtail.codex.app_server.preflight_mismatch",
            "Codex turn deadline requires preflight-bound task and time services",
        ));
    }
    if let Some(deadline) = request.deadline()
        && services
            .time()
            .is_some_and(|time| time.now() >= deadline.instant())
    {
        return Err(failure(
            "swallowtail.codex.app_server.deadline_elapsed",
            "Codex turn deadline elapsed before provider work",
        ));
    }
    if request.attachments().len() != 0 {
        return Err(unsupported("turn attachments"));
    }
    if request.structured_output().is_some() {
        return Err(unsupported("structured turn output"));
    }
    Ok(())
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn start_deadline_task(
    request: &TurnRequest,
    services: &HostServices,
    turn: Arc<ActiveTurn>,
    connection: Arc<RpcConnection>,
    thread_id: String,
    provider_turn_id: String,
) -> Result<Option<Box<dyn JoinedTask>>, RuntimeFailure> {
    let Some(deadline) = request.deadline() else {
        return Ok(None);
    };
    let time = services.time().expect("deadline services were validated");
    let wait = time.wait_until(deadline);
    let finished = Box::pin(turn.finished_future());
    let scope = swallowtail_runtime::ScopeId::new(format!(
        "codex-app-server:turn:{}",
        request.turn_id().as_str()
    ))
    .expect("runtime turn id produces a valid scope id");
    let task = services
        .task()
        .expect("deadline services were validated")
        .spawn(
            scope,
            Box::pin(async move {
                if let Either::Left((_observation, _finished)) = select(wait, finished).await {
                    if turn.is_finished() {
                        return;
                    }
                    turn.mark_timed_out();
                    // Freeze registered admission before the interrupt, as cancellation does.
                    turn.freeze_registered_tools().await;
                    let _ = connection
                        .reject_abandoned_callbacks(turn.take_abandoned_provider_requests())
                        .await;
                    let _ = connection
                        .request_without_waiting(
                            "turn/interrupt",
                            serde_json::json!({
                                "threadId": thread_id,
                                "turnId": provider_turn_id
                            }),
                        )
                        .await;
                    connection.mark_turn_awaiting_cleanup_receipt(&thread_id, &provider_turn_id);
                    turn.finish(TerminalStatus::TimedOut, CleanupOutcome::NotApplicable);
                    connection.clear_active_turn(&turn);
                }
            }),
        )?;
    Ok(Some(task))
}

fn unsupported(feature: &str) -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.unsupported_input",
        format!("Codex app-server driver does not support {feature}"),
    )
}
