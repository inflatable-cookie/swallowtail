use super::protocol::{
    failure, lifecycle_assessment, lifecycle_request, notification_method, outcome,
    validate_lifecycle_response, with_cleanup,
};
use crate::CodexAppServerDriver;
use crate::app_server::{close_connection, scope};
use crate::process_close::{AppServerTask, CloseBudget, close_budget};
use crate::rpc::RpcConnection;
use std::sync::Arc;
use swallowtail_core::{
    ProviderSessionEffectTruth, ProviderSessionManagementAction, ProviderSessionManagementEffect,
    SafeDiagnostic,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, HostServices, ImmediateCancellation,
    ProviderSessionManagementAgreement, ProviderSessionManagementOutcome,
    ProviderSessionManagementPlan, RuntimeFailure,
};
use swallowtail_runtime::{Controlled, race_controls};

impl CodexAppServerDriver {
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(super) async fn manage(
        &self,
        plan: ProviderSessionManagementPlan,
        agreement: &ProviderSessionManagementAgreement,
        cancellation: &ImmediateCancellation,
        request_id: &str,
        services: HostServices,
    ) -> Result<ProviderSessionManagementOutcome, RuntimeFailure> {
        let action = agreement.action();
        let preflight = plan.preflight();
        let app_behavior = self.validate_plan(preflight)?;
        let assessment = lifecycle_assessment(preflight)?;
        if !assessment.behavior.supports(action) {
            return Err(failure(
                "swallowtail.codex.lifecycle.action_unsupported",
                "Prepared Codex version does not support this thread lifecycle action",
            ));
        }
        if matches!(action, ProviderSessionManagementAction::Delete(_))
            && assessment.behavior.delete_action() != Some(action)
        {
            return Err(failure(
                "swallowtail.codex.lifecycle.deletion_strength_mismatch",
                "Codex management plan requests a different deletion strength",
            ));
        }
        if agreement.affected_scope() != assessment.behavior.affected_scope(action) {
            return Err(failure(
                "swallowtail.codex.lifecycle.affected_scope_mismatch",
                "Codex management plan requests a different affected scope",
            ));
        }
        if cancelled_or_expired(agreement, cancellation, &services)? {
            return Ok(outcome(
                agreement,
                ProviderSessionManagementEffect::failed_before_effect(action),
            ));
        }

        let request_id = swallowtail_runtime::RequestId::new(request_id)
            .expect("validated request id remains valid");
        let (connection, task) = self
            .spawn_connection(
                preflight,
                app_behavior,
                scope("management", &request_id),
                agreement.binding().working_resource().cloned(),
                &services,
                None,
            )
            .await?;
        let initialization = race_controls(
            connection.initialize(false),
            Some(cancellation),
            deadline_wait(agreement, &services)?,
        )
        .await;
        match initialization {
            Controlled::Completed(Ok(())) => {}
            Controlled::Completed(Err(error)) => {
                let cleanup = cancel_connection(
                    &connection,
                    task,
                    close_budget(&services, agreement.deadline()),
                )
                .await;
                return Err(error.with_cleanup(cleanup));
            }
            Controlled::Cancelled | Controlled::Deadline => {
                let cleanup = cancel_connection(
                    &connection,
                    task,
                    close_budget(&services, agreement.deadline()),
                )
                .await;
                return Ok(with_cleanup(
                    outcome(
                        agreement,
                        ProviderSessionManagementEffect::failed_before_effect(action),
                    ),
                    cleanup,
                ));
            }
        }
        if cancelled_or_expired(agreement, cancellation, &services)? {
            let cleanup = close_connection(
                &connection,
                task,
                close_budget(&services, agreement.deadline()),
            )
            .await;
            return Ok(with_cleanup(
                outcome(
                    agreement,
                    ProviderSessionManagementEffect::failed_before_effect(action),
                ),
                cleanup,
            ));
        }

        let target = agreement
            .binding()
            .provider_session_ref()
            .as_provider_value();
        let (method, params) = lifecycle_request(action, target);
        let response = match connection.dispatch_request(method, params).await {
            Ok(response) => response,
            Err(error) => {
                let cleanup = close_connection(
                    &connection,
                    task,
                    close_budget(&services, agreement.deadline()),
                )
                .await;
                return Ok(with_cleanup(
                    outcome(
                        agreement,
                        ProviderSessionManagementEffect::failed_before_effect(action),
                    )
                    .with_diagnostic(error.diagnostic().clone()),
                    cleanup,
                ));
            }
        };

        let response = race_controls(
            response,
            Some(cancellation),
            deadline_wait(agreement, &services)?,
        )
        .await;
        let result = match response {
            Controlled::Cancelled | Controlled::Deadline => {
                let cleanup = cancel_connection(
                    &connection,
                    task,
                    close_budget(&services, agreement.deadline()),
                )
                .await;
                return Ok(with_cleanup(
                    outcome(
                        agreement,
                        ProviderSessionManagementEffect::unconfirmed_after_effect(action),
                    ),
                    cleanup,
                ));
            }
            Controlled::Completed(result) => result,
        };

        let cleanup = close_connection(
            &connection,
            task,
            close_budget(&services, agreement.deadline()),
        )
        .await;
        let mut result = match result {
            Ok(response) => match validate_lifecycle_response(action, target, &response) {
                Ok(()) => outcome(
                    agreement,
                    ProviderSessionManagementEffect::applied(
                        action,
                        assessment.behavior.affected_scope(action),
                    ),
                ),
                Err(error) => outcome(
                    agreement,
                    ProviderSessionManagementEffect::unconfirmed_after_effect(action),
                )
                .with_diagnostic(error.diagnostic().clone()),
            },
            Err(error)
                if error.diagnostic().code() == "swallowtail.codex.app_server.request_failed" =>
            {
                outcome(
                    agreement,
                    ProviderSessionManagementEffect::failed_before_effect(action),
                )
                .with_diagnostic(error.diagnostic().clone())
            }
            Err(error) => outcome(
                agreement,
                ProviderSessionManagementEffect::unconfirmed_after_effect(action),
            )
            .with_diagnostic(error.diagnostic().clone()),
        };
        if result.effect().truth() == ProviderSessionEffectTruth::Applied
            && assessment.behavior.expects_notification(action)
            && !connection
                .lifecycle_notifications()
                .iter()
                .any(|notification| notification.matches(notification_method(action), target))
        {
            result = result.with_diagnostic(SafeDiagnostic::new(
                "swallowtail.codex.lifecycle.notification_disagreement",
                "Codex lifecycle response succeeded without the expected matching notification",
            ));
        }
        Ok(with_cleanup(result, cleanup))
    }
}

async fn cancel_connection(
    connection: &Arc<RpcConnection>,
    task: AppServerTask,
    budget: CloseBudget,
) -> CleanupOutcome {
    crate::app_server::cancel_connection(
        connection,
        task,
        budget,
        "swallowtail.codex.lifecycle.cancel_cleanup_failed",
        "Codex lifecycle cancellation cleanup failed",
    )
    .await
}

fn cancelled_or_expired(
    agreement: &ProviderSessionManagementAgreement,
    cancellation: &ImmediateCancellation,
    services: &HostServices,
) -> Result<bool, RuntimeFailure> {
    if cancellation.is_requested() {
        return Ok(true);
    }
    let Some(deadline) = agreement.deadline() else {
        return Ok(false);
    };
    let time = services.time().ok_or_else(|| {
        failure(
            "swallowtail.codex.lifecycle.time_service_missing",
            "Deadline-bound Codex lifecycle management requires a time service",
        )
    })?;
    Ok(time.now() >= deadline.instant())
}

fn deadline_wait(
    agreement: &ProviderSessionManagementAgreement,
    services: &HostServices,
) -> Result<Option<BoxFuture<'static, swallowtail_runtime::DeadlineObservation>>, RuntimeFailure> {
    agreement
        .deadline()
        .map(|deadline| {
            services
                .time()
                .ok_or_else(|| {
                    failure(
                        "swallowtail.codex.lifecycle.time_service_missing",
                        "Deadline-bound Codex lifecycle management requires a time service",
                    )
                })
                .map(|time| time.wait_until(deadline))
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::cancel_connection;
    use crate::process_close::{AppServerTask, close_budget};
    use crate::rpc::RpcConnection;
    use std::sync::Arc;
    use swallowtail_core::{ExecutionHostId, SafeDiagnostic};
    use swallowtail_runtime::{
        CleanupOutcome, HostServices, ProcessHandle, RuntimeFailure, ScopeId,
    };
    use swallowtail_testkit::{FakeTaskService, ScriptedProcess};

    #[test]
    fn successful_cancel_stops_once_without_closing_stdin() {
        let host = ExecutionHostId::new("codex.lifecycle.cancel-ok").expect("host id");
        let services = HostServices::new(host);
        let process = Arc::new(
            ScriptedProcess::new()
                .with_open_output()
                .with_close_output_on_stop(),
        );
        let connection = RpcConnection::new(
            Arc::clone(&process) as Arc<dyn ProcessHandle>,
            services.clone(),
        );
        let pump_connection = Arc::clone(&connection);
        let task = AppServerTask::spawn(
            Arc::new(FakeTaskService::threaded().with_join_on_drop()),
            ScopeId::new("codex.lifecycle.cancel-ok").expect("scope"),
            Box::pin(async move { pump_connection.pump().await }),
        )
        .expect("task spawns");

        let cleanup = futures_executor::block_on(cancel_connection(
            &connection,
            task,
            close_budget(&services, None),
        ));
        assert_eq!(cleanup, CleanupOutcome::Clean);
        assert_eq!(process.force_stop_calls(), 1);
        assert!(!process.stdin_closed());
    }

    #[test]
    fn refused_force_stop_with_open_stdout_returns_failure_without_hanging() {
        let host = ExecutionHostId::new("codex.lifecycle.cancel-refused").expect("host id");
        let services = HostServices::new(host);
        // Keep stdout open even after `close_stdin` and refused `force_stop`
        // to prove the fallback does not unconditionally block on `task.join()`.
        let process = Arc::new(
            ScriptedProcess::new()
                .with_open_output()
                .with_force_stop_error(RuntimeFailure::new(SafeDiagnostic::new(
                    "test.force_stop_refused",
                    "force stop refused",
                ))),
        );
        let connection = RpcConnection::new(
            Arc::clone(&process) as Arc<dyn ProcessHandle>,
            services.clone(),
        );
        let pump_connection = Arc::clone(&connection);
        let task = AppServerTask::spawn(
            Arc::new(FakeTaskService::threaded().with_join_on_drop()),
            ScopeId::new("codex.lifecycle.cancel-refused").expect("scope"),
            Box::pin(async move { pump_connection.pump().await }),
        )
        .expect("task spawns");

        let cleanup = futures_executor::block_on(cancel_connection(
            &connection,
            task,
            close_budget(&services, None),
        ));
        assert!(
            matches!(cleanup, CleanupOutcome::Failed(ref diagnostic) if diagnostic.code() == "swallowtail.codex.lifecycle.cancel_cleanup_failed"),
            "expected cancel_cleanup_failed, got {cleanup:?}"
        );
        assert!(
            process.stdin_closed(),
            "fallback attempts stdin close before escalating"
        );
    }

    #[test]
    fn refused_force_stop_aborts_and_joins_pump_stuck_in_dispatch_write() {
        let host = ExecutionHostId::new("codex.lifecycle.cancel-dispatch-write").expect("host id");
        let services = HostServices::new(host);
        // Deliver a server request with no active turn so the pump calls
        // `reject_server_request` -> `write_stdin`, which remains pending.
        let process = Arc::new(
            ScriptedProcess::new()
                .with_stdout(b"{\"id\":99,\"method\":\"item/tool/call\",\"params\":{}}\n".to_vec())
                .with_open_output()
                .with_write_stdin_pending()
                .with_force_stop_error(RuntimeFailure::new(SafeDiagnostic::new(
                    "test.force_stop_refused",
                    "force stop refused",
                )))
                .with_wait_pending(),
        );
        let write_entered = process.write_stdin_signal();
        let connection = RpcConnection::new(
            Arc::clone(&process) as Arc<dyn ProcessHandle>,
            services.clone(),
        );
        let pump_connection = Arc::clone(&connection);
        let task = AppServerTask::spawn(
            Arc::new(FakeTaskService::threaded().with_join_on_drop()),
            ScopeId::new("codex.lifecycle.cancel-dispatch-write").expect("scope"),
            Box::pin(async move { pump_connection.pump().await }),
        )
        .expect("task spawns");

        // Wait until the pump is actually blocked inside `write_stdin`.
        futures_executor::block_on(write_entered.future());

        let cleanup = futures_executor::block_on(cancel_connection(
            &connection,
            task,
            close_budget(&services, None),
        ));
        assert!(
            matches!(cleanup, CleanupOutcome::Failed(ref diagnostic) if diagnostic.code() == "swallowtail.codex.lifecycle.cancel_cleanup_failed"),
            "expected cancel_cleanup_failed, got {cleanup:?}"
        );
    }
}
