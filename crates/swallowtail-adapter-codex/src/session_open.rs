use crate::app_server::cancel_connection;
use crate::chatgpt_preflight::evaluate::{AccountUpdateSnapshot, VerifiedAccountObservation};
use crate::native_sign_in::{
    CodexSignedInAuthEvidence, CodexSignedInTrustedProjectSessionHandle, SignedInTurnGuard,
    verify_signed_in_thread_provider,
};
use crate::process_close::{AppServerTask, close_budget};
use crate::rpc::{RpcConnection, failure};
use crate::session::CodexSessionHandle;
use crate::session_access::CodexSessionAccess;
use crate::session_input::CodexSessionInput;
use crate::session_replay::{project_thread_history, validate_thread_history_bounds};
use crate::turn_state::{TurnObservationMode, verify_effective_thread_model};
use serde_json::Value;
use std::sync::Arc;
use swallowtail_core::{PreflightPlan, SessionRef};
use swallowtail_runtime::{
    CleanupOutcome, InteractiveSessionHandle, LoadedSession, RequestId, RuntimeFailure,
    RuntimeSessionId, SessionResumeBinding,
};

pub(crate) struct PendingSessionOpen {
    request_id: RequestId,
    connection: Arc<RpcConnection>,
    task: AppServerTask,
    session_input: CodexSessionInput,
    deadline_planned: bool,
    access: CodexSessionAccess,
    strict_turn_observation: bool,
}

impl PendingSessionOpen {
    pub(crate) fn new(
        request_id: RequestId,
        connection: Arc<RpcConnection>,
        task: AppServerTask,
        session_input: CodexSessionInput,
        deadline_planned: bool,
        access: CodexSessionAccess,
        strict_turn_observation: bool,
    ) -> Self {
        Self {
            request_id,
            connection,
            task,
            session_input,
            deadline_planned,
            access,
            strict_turn_observation,
        }
    }

    pub(crate) async fn finish(
        self,
        plan: &PreflightPlan,
        response: Result<Value, RuntimeFailure>,
        expected_provider_id: Option<&str>,
    ) -> Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure> {
        let handle = self
            .finish_inner(plan, response, expected_provider_id, None)
            .await?;
        Ok(Box::new(handle))
    }

    pub(crate) async fn finish_signed_in(
        self,
        plan: &PreflightPlan,
        response: Result<Value, RuntimeFailure>,
        expected_provider_id: Option<&str>,
        observed: VerifiedAccountObservation,
        verified_snapshot: AccountUpdateSnapshot,
    ) -> Result<CodexSignedInTrustedProjectSessionHandle, RuntimeFailure> {
        let working_resource = self.access.working_resource().clone();
        let evidence = CodexSignedInAuthEvidence::new(plan, working_resource, &observed);
        let handle = self
            .finish_inner(
                plan,
                response,
                expected_provider_id,
                Some((observed, verified_snapshot)),
            )
            .await?;
        Ok(CodexSignedInTrustedProjectSessionHandle::new(
            handle, evidence,
        ))
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    async fn finish_inner(
        self,
        plan: &PreflightPlan,
        response: Result<Value, RuntimeFailure>,
        expected_provider_id: Option<&str>,
        signed_in: Option<(VerifiedAccountObservation, AccountUpdateSnapshot)>,
    ) -> Result<CodexSessionHandle, RuntimeFailure> {
        let response = match response {
            Ok(response) => response,
            Err(error) => return Err(error.with_cleanup(self.abort().await)),
        };
        if let Err(error) = validate_thread_history_bounds(&response) {
            return Err(error.with_cleanup(self.abort().await));
        }
        if let Err(error) = self.access.verify_thread(&response) {
            return Err(error.with_cleanup(self.abort().await));
        }
        if signed_in.is_some()
            && let Err(error) = verify_signed_in_thread_provider(&response)
        {
            return Err(error.with_cleanup(self.abort().await));
        }
        let provider_id = response
            .get("thread")
            .and_then(|thread| thread.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let provider_id = match provider_id {
            Some(provider_id) => provider_id,
            None => return Err(malformed_response().with_cleanup(self.abort().await)),
        };
        if expected_provider_id.is_some_and(|expected| expected != provider_id) {
            return Err(failure(
                "swallowtail.codex.app_server.resume_provider_mismatch",
                "Codex app-server resumed a different provider session",
            )
            .with_cleanup(self.abort().await));
        }
        let provider_ref = match SessionRef::new(&provider_id) {
            Ok(provider_ref) => provider_ref,
            Err(_) => return Err(malformed_response().with_cleanup(self.abort().await)),
        };
        let runtime_id =
            RuntimeSessionId::new(format!("codex-app-server:{}", self.request_id.as_str()))
                .expect("request id produces a valid session id");
        let resume_binding = match resume_binding(
            plan,
            provider_ref,
            self.access.working_resource().clone(),
            self.access.policy().clone(),
        ) {
            Ok(binding) => binding,
            Err(error) => return Err(error.with_cleanup(self.abort().await)),
        };
        let strict = self.strict_turn_observation || self.access.trusted_root().is_some();
        let turn_observation = if strict {
            let expected_model = match plan.model_id() {
                Some(model) => model.as_str(),
                None => {
                    return Err(failure(
                        "swallowtail.codex.app_server.model_missing",
                        "Codex app-server session requires a preflight-bound model",
                    )
                    .with_cleanup(self.abort().await));
                }
            };
            if let Err(error) = verify_effective_thread_model(&response, expected_model) {
                return Err(error.with_cleanup(self.abort().await));
            }
            self.connection.enable_strict_turn_observation();
            TurnObservationMode::Strict {
                expected_model: expected_model.to_owned(),
            }
        } else {
            TurnObservationMode::Standard
        };
        let account_guard = strict.then(|| self.connection.account_update_snapshot());
        let signed_in_guard = if let Some((observed, verified_snapshot)) = signed_in {
            let current =
                account_guard.unwrap_or_else(|| self.connection.account_update_snapshot());
            if current.invalidated.is_some() || current.generation != verified_snapshot.generation {
                return Err(failure(
                    "swallowtail.codex.preflight.account_changed",
                    "Codex signed-in account changed before the trusted project could attach",
                )
                .with_cleanup(self.abort().await));
            }
            let Some(root) = self.access.trusted_root().map(str::to_owned) else {
                return Err(failure(
                    "swallowtail.codex.app_server.session_access_unsupported",
                    "Codex signed-in trusted project session requires a canonical trusted root",
                )
                .with_cleanup(self.abort().await));
            };
            Some(SignedInTurnGuard {
                root,
                fingerprint: observed.fingerprint,
                plan: observed.plan,
            })
        } else {
            if self.access.trusted_root().is_some()
                && account_guard.is_some_and(|snapshot| snapshot.generation != 0)
            {
                return Err(failure(
                    "swallowtail.codex.app_server.trusted_project_account_unverified",
                    "Codex native account changed before the trusted project could attach",
                )
                .with_cleanup(self.abort().await));
            }
            None
        };
        let runtime = self
            .session_input
            .into_runtime(
                self.deadline_planned,
                self.access.turn_sandbox_policy(),
                self.access.provider_requests(),
            )
            .with_turn_observation(turn_observation);
        let mut handle = CodexSessionHandle::new(
            self.request_id,
            runtime_id,
            resume_binding,
            self.connection,
            self.task,
            runtime,
            self.access,
        );
        if let Some(baseline) = account_guard {
            handle = handle.with_account_guard(baseline);
        }
        if let Some(guard) = signed_in_guard {
            handle = handle.with_signed_in_guard(guard);
        }
        Ok(handle)
    }

    pub(crate) async fn finish_loaded(
        self,
        plan: &PreflightPlan,
        response: Result<Value, RuntimeFailure>,
        expected_provider_id: &str,
    ) -> Result<LoadedSession, RuntimeFailure> {
        let response = match response {
            Ok(response) => response,
            Err(error) => return Err(error.with_cleanup(self.abort().await)),
        };
        let session = match SessionRef::new(expected_provider_id) {
            Ok(session) => session,
            Err(_) => return Err(malformed_response().with_cleanup(self.abort().await)),
        };
        let replay = match project_thread_history(&response, &session) {
            Ok(replay) => replay,
            Err(error) => return Err(error.with_cleanup(self.abort().await)),
        };
        let handle = self
            .finish(plan, Ok(response), Some(expected_provider_id))
            .await?;
        Ok(LoadedSession::new(replay, handle))
    }

    async fn abort(self) -> CleanupOutcome {
        let process_cleanup = cancel_connection(
            &self.connection,
            self.task,
            close_budget(self.connection.services(), None),
            "swallowtail.codex.app_server.cancel_cleanup_failed",
            "Codex app-server cancellation cleanup failed",
        )
        .await;
        process_cleanup.merge(self.access.release().await)
    }
}

fn resume_binding(
    plan: &PreflightPlan,
    provider_ref: SessionRef,
    working_resource: swallowtail_runtime::WorkingResourceRef,
    access_policy: swallowtail_core::SessionAccessPolicy,
) -> Result<SessionResumeBinding, RuntimeFailure> {
    if plan.model_route_id().is_none() {
        return Err(failure(
            "swallowtail.codex.app_server.model_route_missing",
            "Codex app-server session requires a preflight-bound model route",
        ));
    }
    Ok(SessionResumeBinding::new(
        plan,
        provider_ref,
        working_resource,
        access_policy,
    ))
}

fn malformed_response() -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.malformed_response",
        "Codex app-server returned a malformed response",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preflight_fixture::{
        app_server_session_plan_without_model_route, bounded_workspace_plan,
    };
    use crate::session_access::codex_bounded_workspace_access_policy;
    use futures_executor::block_on;
    use swallowtail_runtime::{
        ExecutableRef, ProcessRequest, ScopeId, SessionOptions, WorkingResourceRef,
    };
    use swallowtail_testkit::{RecordedHostCall, RecordingHostServices, RecordingOutcome};

    #[test]
    fn resume_binding_failure_aborts_and_releases_the_started_session() {
        block_on(async {
            let plan = bounded_workspace_plan();
            let recording = RecordingHostServices::for_host(
                plan.execution_host_id().clone(),
                RecordingOutcome::Succeed,
            );
            let services = recording.services();
            let scope = ScopeId::new("codex-open-binding-failure").unwrap();
            let resource = WorkingResourceRef::new("workspace.main").unwrap();
            let access = CodexSessionAccess::prepare(
                &plan,
                &codex_bounded_workspace_access_policy(),
                &resource,
                scope.clone(),
                services,
            )
            .await
            .expect("writable access acquires a resource lease");
            let process = services
                .process()
                .unwrap()
                .start(
                    scope.clone(),
                    ProcessRequest::new(ExecutableRef::from_instance_target(
                        plan.instance_target_ref(),
                    )),
                )
                .await
                .unwrap();
            let connection = RpcConnection::new(Arc::from(process), services.clone());
            let task =
                AppServerTask::spawn(services.task().unwrap().clone(), scope, Box::pin(async {}))
                    .unwrap();
            let input = CodexSessionInput::for_open(&plan, &SessionOptions::default(), services)
                .expect("session input prepares");

            // The public open rejects a missing model sooner. Exercise the
            // failure defensively once a process and writable lease are owned.
            let plan_without_route = app_server_session_plan_without_model_route([]);
            let pending = PendingSessionOpen::new(
                RequestId::new("open-binding-failure").unwrap(),
                connection,
                task,
                input,
                false,
                access,
                false,
            );
            let result = pending
                .finish(
                    &plan_without_route,
                    Ok(serde_json::json!({"thread": {"id": "thread-started"}})),
                    None,
                )
                .await;

            let Err(error) = result else {
                panic!("a started session without a resume binding must fail");
            };
            assert_eq!(
                error.diagnostic().code(),
                "swallowtail.codex.app_server.model_route_missing"
            );
            assert_eq!(
                recording.calls(),
                [
                    RecordedHostCall::WorkingResourceResolve,
                    RecordedHostCall::ProcessStart,
                    RecordedHostCall::TaskSpawn,
                    RecordedHostCall::ProcessForceStop,
                    RecordedHostCall::TaskJoin,
                    RecordedHostCall::WorkingResourceRelease,
                ]
            );
        });
    }

    #[test]
    fn abort_with_refused_force_stop_and_open_stdout_does_not_hang() {
        use swallowtail_core::{ExecutionHostId, SafeDiagnostic};
        use swallowtail_runtime::{HostServices, ProcessHandle};
        use swallowtail_testkit::{FakeTaskService, ScriptedProcess};

        block_on(async {
            let plan = bounded_workspace_plan();
            let services = HostServices::new(
                ExecutionHostId::new("codex.open.refused-cancel").expect("host id"),
            );
            let process: Arc<dyn ProcessHandle> = Arc::new(
                ScriptedProcess::new()
                    .with_open_output()
                    .with_force_stop_error(RuntimeFailure::new(SafeDiagnostic::new(
                        "test.force_stop_refused",
                        "force stop refused",
                    )))
                    .with_wait_pending(),
            );
            let connection = RpcConnection::new(process, services.clone());
            let pump_connection = Arc::clone(&connection);
            let task = AppServerTask::spawn(
                Arc::new(FakeTaskService::threaded().with_join_on_drop()),
                ScopeId::new("codex-open-refused-cancel").unwrap(),
                Box::pin(async move { pump_connection.pump().await }),
            )
            .expect("task spawns");
            let recording = RecordingHostServices::for_host(
                plan.execution_host_id().clone(),
                RecordingOutcome::Succeed,
            );
            let resource = WorkingResourceRef::new("workspace.main").unwrap();
            let access = CodexSessionAccess::prepare(
                &plan,
                &codex_bounded_workspace_access_policy(),
                &resource,
                ScopeId::new("codex-open-refused-access").unwrap(),
                recording.services(),
            )
            .await
            .expect("access prepares");
            let input = CodexSessionInput::for_open(
                &plan,
                &SessionOptions::default(),
                recording.services(),
            )
            .expect("input prepares");
            let pending = PendingSessionOpen::new(
                RequestId::new("open-refused-cancel").unwrap(),
                connection,
                task,
                input,
                false,
                access,
                false,
            );
            let err = pending
                .finish(&plan, Err(failure("test.open_failed", "open failed")), None)
                .await
                .err()
                .expect("failed open returns error without hanging");
            assert_eq!(err.diagnostic().code(), "test.open_failed");
        });
    }
}
