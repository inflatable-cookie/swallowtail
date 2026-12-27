use super::continuity::{
    INITIALIZE_TIMED_OUT, InitBound, cancel_connection, require_continuity_capabilities, scope,
    supports_exclude_turns, unsupported, validate_attachment_binding,
};
use super::{CodexAppServerDriver, validate_session_deadline, validate_workspace_behavior};
use crate::chatgpt_preflight::{
    CodexAccountFingerprint, SessionPreflightContext, enforce_session_preflight_gate,
    validate_exact_preflight_version,
};
use crate::native_sign_in::{
    CodexSignedInTrustedProjectSessionHandle, verify_ordinary_signed_in_account,
};
use crate::process_close::close_budget;
use crate::rpc::failure;
use crate::session_access::{CodexSessionAccess, NativeAuthMode};
use crate::session_input::CodexSessionInput;
use crate::session_open::PendingSessionOpen;
use crate::turn_state::validate_exact_turn_observation_version;
use serde_json::Value;
use swallowtail_core::{Capability, HostServiceKind, PreflightPlan};
use swallowtail_runtime::{
    BoxFuture, HostServices, InteractiveSessionDriver, InteractiveSessionHandle,
    LoadSessionRequest, LoadedSession, OpenSessionRequest, ResumeSessionRequest, RuntimeFailure,
    validate_session_plan_agreement,
};
impl CodexAppServerDriver {
    fn validate_native_options(
        &self,
        plan: &PreflightPlan,
        access: &swallowtail_core::SessionAccessPolicy,
        options: &swallowtail_runtime::SessionOptions,
        native_auth: NativeAuthMode,
    ) -> Result<(), RuntimeFailure> {
        if !native_auth.admits_trusted_project(access) {
            return Ok(());
        }
        if options.tools().len() != 0
            || options.idioms().is_some()
            || self.registered.is_some()
            || self.selected_skill.is_some()
        {
            return Err(unsupported(
                "injected tools or skills on native trusted projects",
            ));
        }
        validate_exact_turn_observation_version(plan)
    }

    pub(crate) async fn open_signed_in_trusted_project_session(
        &self,
        plan: PreflightPlan,
        request: OpenSessionRequest,
        services: HostServices,
    ) -> Result<CodexSignedInTrustedProjectSessionHandle, RuntimeFailure> {
        validate_session_deadline(request.deadline().is_some())?;
        validate_session_plan_agreement(&plan, request.plan_agreement())?;
        let behavior = self.validate_plan(&plan)?;
        validate_workspace_behavior(&behavior, request.access_policy())?;
        self.validate_native_options(
            &plan,
            request.access_policy(),
            request.options(),
            NativeAuthMode::OrdinarySignedIn,
        )?;
        let session_input = CodexSessionInput::for_open(&plan, request.options(), &services)?;
        let deadline_planned = plan
            .requirements()
            .host_services()
            .any(|service| service == HostServiceKind::Time);
        let model = plan.model_id().ok_or_else(|| {
            failure(
                "swallowtail.codex.app_server.model_missing",
                "Codex app-server session requires a preflight-bound model",
            )
        })?;
        let scope = scope("session", request.request_id());
        let access = CodexSessionAccess::prepare_with_native_auth(
            &plan,
            request.access_policy(),
            request
                .working_resource()
                .ok_or_else(|| unsupported("a resource-free session"))?,
            scope.clone(),
            &services,
            NativeAuthMode::OrdinarySignedIn,
        )
        .await?;
        let connection = self
            .start_connection(
                &plan,
                behavior,
                scope,
                Some(access.working_resource().clone()),
                &services,
                InitBound {
                    experimental_api: true,
                    cancellation: None,
                    deadline: None,
                    timed_out: INITIALIZE_TIMED_OUT,
                },
            )
            .await;
        let (connection, task) = match connection {
            Ok(connection) => connection,
            Err(error) => return Err(error.with_cleanup(access.release().await)),
        };
        let (observed, verified_snapshot) =
            match verify_ordinary_signed_in_account(&connection, &access, None).await {
                Ok(verified) => verified,
                Err(error) => {
                    let process_cleanup = cancel_connection(
                        &connection,
                        task,
                        close_budget(&services, None),
                        "swallowtail.codex.app_server.cancel_cleanup_failed",
                        "Codex app-server cancellation cleanup failed",
                    )
                    .await;
                    return Err(error.with_cleanup(process_cleanup.merge(access.release().await)));
                }
            };
        let mut params = serde_json::json!({"model": model.as_str()});
        access.apply_thread(&mut params);
        if access.is_read_only_trusted_project()
            && let Some(environments) = access.trusted_local_environments()
        {
            params["environments"] = environments;
        }
        session_input.apply_open(&mut params);
        let response = connection.request("thread/start", params).await;
        PendingSessionOpen::new(
            request.request_id().clone(),
            connection,
            task,
            session_input,
            deadline_planned,
            access,
            true,
        )
        .finish_signed_in(&plan, response, None, observed, verified_snapshot)
        .await
    }

    pub(crate) async fn resume_signed_in_trusted_project_session(
        &self,
        plan: PreflightPlan,
        request: ResumeSessionRequest,
        expected_account: CodexAccountFingerprint,
        services: HostServices,
    ) -> Result<CodexSignedInTrustedProjectSessionHandle, RuntimeFailure> {
        validate_session_deadline(request.deadline().is_some())?;
        validate_session_plan_agreement(&plan, request.plan_agreement())?;
        let behavior = self.validate_plan(&plan)?;
        validate_workspace_behavior(&behavior, request.access_policy())?;
        self.validate_native_options(
            &plan,
            request.access_policy(),
            request.options(),
            NativeAuthMode::OrdinarySignedIn,
        )?;
        self.refuse_registered_continuation()?;
        self.refuse_selected_skill_continuation()?;
        let session_input = CodexSessionInput::for_resume(&plan, request.options(), &services)?;
        require_continuity_capabilities(&plan, Capability::Resume)?;
        validate_attachment_binding(
            &plan,
            request.resume_binding(),
            request.working_resource(),
            request.access_policy(),
        )?;
        if request.resume_binding().export_persisted(&plan).is_err() {
            return Err(failure(
                "swallowtail.codex.app_server.resume_binding_mismatch",
                "Codex app-server resume binding does not match the signed-in attachment profile",
            ));
        }
        let deadline_planned = plan
            .requirements()
            .host_services()
            .any(|service| service == HostServiceKind::Time);
        let model = plan.model_id().ok_or_else(|| {
            failure(
                "swallowtail.codex.app_server.model_missing",
                "Codex app-server session requires a preflight-bound model",
            )
        })?;
        let scope = scope("resume", request.request_id());
        let access = CodexSessionAccess::prepare_with_native_auth(
            &plan,
            request.access_policy(),
            request.working_resource(),
            scope.clone(),
            &services,
            NativeAuthMode::OrdinarySignedIn,
        )
        .await?;
        let exclude_turns = supports_exclude_turns(&plan)?;
        let connection = self
            .start_connection(
                &plan,
                behavior,
                scope,
                Some(access.working_resource().clone()),
                &services,
                InitBound {
                    experimental_api: true,
                    cancellation: None,
                    deadline: None,
                    timed_out: INITIALIZE_TIMED_OUT,
                },
            )
            .await;
        let (connection, task) = match connection {
            Ok(connection) => connection,
            Err(error) => return Err(error.with_cleanup(access.release().await)),
        };
        let (observed, verified_snapshot) = match verify_ordinary_signed_in_account(
            &connection,
            &access,
            Some((&expected_account, None)),
        )
        .await
        {
            Ok(verified) => verified,
            Err(error) => {
                let process_cleanup = cancel_connection(
                    &connection,
                    task,
                    close_budget(&services, None),
                    "swallowtail.codex.app_server.cancel_cleanup_failed",
                    "Codex app-server cancellation cleanup failed",
                )
                .await;
                return Err(error.with_cleanup(process_cleanup.merge(access.release().await)));
            }
        };
        let mut params = serde_json::json!({
            "threadId": request.provider_session_ref().as_provider_value(),
            "model": model.as_str()
        });
        if exclude_turns {
            params["excludeTurns"] = Value::Bool(true);
        }
        access.apply_thread(&mut params);
        session_input.apply_resume(&mut params);
        let response = match access
            .verify_retained_checkout(
                &connection,
                request.provider_session_ref().as_provider_value(),
            )
            .await
        {
            Ok(()) => connection.request("thread/resume", params).await,
            Err(error) => Err(error),
        };
        PendingSessionOpen::new(
            request.request_id().clone(),
            connection,
            task,
            session_input,
            deadline_planned,
            access,
            true,
        )
        .finish_signed_in(
            &plan,
            response,
            Some(request.provider_session_ref().as_provider_value()),
            observed,
            verified_snapshot,
        )
        .await
    }
}

impl InteractiveSessionDriver for CodexAppServerDriver {
    fn open_session(
        &self,
        plan: PreflightPlan,
        request: OpenSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async move {
            validate_session_deadline(request.deadline().is_some())?;
            validate_session_plan_agreement(&plan, request.plan_agreement())?;
            let behavior = self.validate_plan(&plan)?;
            validate_workspace_behavior(&behavior, request.access_policy())?;
            self.validate_native_options(
                &plan,
                request.access_policy(),
                request.options(),
                NativeAuthMode::Unauthenticated,
            )?;
            if self.trusted_chatgpt_gate.is_some() {
                validate_exact_preflight_version(&plan)?;
            }
            if self.strict_turn_observation {
                validate_exact_turn_observation_version(&plan)?;
            }
            let session_input = CodexSessionInput::for_open(&plan, request.options(), &services)?;
            let session_input = match self.registered.as_ref() {
                Some(binding) => {
                    session_input.with_registered_tools((**binding).clone(), &services)?
                }
                None => session_input,
            };
            let session_input = match self.selected_skill.clone() {
                Some(bundle) => session_input.with_selected_skill_bundle(*bundle)?,
                None => session_input,
            };
            let deadline_planned = plan
                .requirements()
                .host_services()
                .any(|service| service == HostServiceKind::Time);
            let model = plan.model_id().ok_or_else(|| {
                failure(
                    "swallowtail.codex.app_server.model_missing",
                    "Codex app-server session requires a preflight-bound model",
                )
            })?;
            let scope = scope("session", request.request_id());
            let access = CodexSessionAccess::prepare(
                &plan,
                request.access_policy(),
                request
                    .working_resource()
                    .ok_or_else(|| unsupported("a resource-free session"))?,
                scope.clone(),
                &services,
            )
            .await?;
            let experimental_api = session_input.requires_experimental_api()
                || access.requires_experimental_api()
                || self.trusted_chatgpt_gate.is_some();
            let connection = self
                .start_connection(
                    &plan,
                    behavior,
                    scope,
                    Some(access.working_resource().clone()),
                    &services,
                    // Session open, load and resume keep their existing unbounded
                    // handshake; bounding it is tracked separately.
                    InitBound {
                        experimental_api,
                        cancellation: None,
                        deadline: None,
                        timed_out: INITIALIZE_TIMED_OUT,
                    },
                )
                .await;
            let (connection, task) = match connection {
                Ok(connection) => connection,
                Err(error) => {
                    return Err(error.with_cleanup(access.release().await));
                }
            };
            let (connection, task) = if let Some(gate) = self.trusted_chatgpt_gate.as_deref() {
                let mut probe_params = Value::Object(serde_json::Map::new());
                access.apply_thread(&mut probe_params);
                let cwd = probe_params.get("cwd").and_then(Value::as_str);
                match enforce_session_preflight_gate(
                    gate,
                    SessionPreflightContext {
                        request_id: request.request_id(),
                        model,
                        cwd,
                        cancellation: None,
                        deadline: request.deadline(),
                    },
                    &connection,
                    task,
                    &services,
                )
                .await
                {
                    Ok(pair) => pair,
                    Err(error) => {
                        let release = access.release().await;
                        let cleanup = match error.cleanup() {
                            Some(existing) => existing.clone().merge(release),
                            None => release,
                        };
                        return Err(error.with_cleanup(cleanup));
                    }
                }
            } else {
                (connection, task)
            };
            let mut params = serde_json::json!({"model": model.as_str()});
            access.apply_thread(&mut params);
            session_input.apply_open(&mut params);
            let response = connection.request("thread/start", params).await;
            PendingSessionOpen::new(
                request.request_id().clone(),
                connection,
                task,
                session_input,
                deadline_planned,
                access,
                self.strict_turn_observation,
            )
            .finish(&plan, response, None)
            .await
        })
    }

    fn load_session(
        &self,
        plan: PreflightPlan,
        request: LoadSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<LoadedSession, RuntimeFailure>> {
        Box::pin(async move {
            validate_session_deadline(request.deadline().is_some())?;
            validate_session_plan_agreement(&plan, request.plan_agreement())?;
            self.refuse_registered_continuation()?;
            self.refuse_selected_skill_continuation()?;
            require_continuity_capabilities(&plan, Capability::LoadSession)?;
            let behavior = self.validate_plan(&plan)?;
            validate_workspace_behavior(&behavior, request.access_policy())?;
            self.validate_native_options(
                &plan,
                request.access_policy(),
                request.options(),
                NativeAuthMode::Unauthenticated,
            )?;
            if self.trusted_chatgpt_gate.is_some() {
                validate_exact_preflight_version(&plan)?;
            }
            if self.strict_turn_observation {
                validate_exact_turn_observation_version(&plan)?;
            }
            let session_input = CodexSessionInput::for_resume(&plan, request.options(), &services)?;
            let working_resource = request.working_resource().ok_or_else(|| {
                failure(
                    "swallowtail.codex.app_server.workspace_required",
                    "Codex app-server session requires a filesystem working resource",
                )
            })?;
            validate_attachment_binding(
                &plan,
                request.resume_binding(),
                working_resource,
                request.access_policy(),
            )?;
            let deadline_planned = plan
                .requirements()
                .host_services()
                .any(|service| service == HostServiceKind::Time);
            let model = plan.model_id().ok_or_else(|| {
                failure(
                    "swallowtail.codex.app_server.model_missing",
                    "Codex app-server session requires a preflight-bound model",
                )
            })?;
            let scope = scope("load", request.request_id());
            let access = CodexSessionAccess::prepare(
                &plan,
                request.access_policy(),
                working_resource,
                scope.clone(),
                &services,
            )
            .await?;
            let experimental_api = session_input.requires_experimental_api()
                || access.requires_experimental_api()
                || self.trusted_chatgpt_gate.is_some();
            let connection = self
                .start_connection(
                    &plan,
                    behavior,
                    scope,
                    Some(access.working_resource().clone()),
                    &services,
                    // Session open, load and resume keep their existing unbounded
                    // handshake; bounding it is tracked separately.
                    InitBound {
                        experimental_api,
                        cancellation: None,
                        deadline: None,
                        timed_out: INITIALIZE_TIMED_OUT,
                    },
                )
                .await;
            let (connection, task) = match connection {
                Ok(connection) => connection,
                Err(error) => {
                    return Err(error.with_cleanup(access.release().await));
                }
            };
            let (connection, task) = if let Some(gate) = self.trusted_chatgpt_gate.as_deref() {
                let mut probe_params = Value::Object(serde_json::Map::new());
                access.apply_thread(&mut probe_params);
                let cwd = probe_params.get("cwd").and_then(Value::as_str);
                match enforce_session_preflight_gate(
                    gate,
                    SessionPreflightContext {
                        request_id: request.request_id(),
                        model,
                        cwd,
                        cancellation: None,
                        deadline: request.deadline(),
                    },
                    &connection,
                    task,
                    &services,
                )
                .await
                {
                    Ok(pair) => pair,
                    Err(error) => {
                        let release = access.release().await;
                        let cleanup = match error.cleanup() {
                            Some(existing) => existing.clone().merge(release),
                            None => release,
                        };
                        return Err(error.with_cleanup(cleanup));
                    }
                }
            } else {
                (connection, task)
            };
            let mut params = serde_json::json!({
                "threadId": request.provider_session_ref().as_provider_value(),
                "model": model.as_str()
            });
            access.apply_thread(&mut params);
            session_input.apply_resume(&mut params);
            let response = match access
                .verify_retained_checkout(
                    &connection,
                    request.provider_session_ref().as_provider_value(),
                )
                .await
            {
                Ok(()) => connection.request("thread/resume", params).await,
                Err(error) => Err(error),
            };
            PendingSessionOpen::new(
                request.request_id().clone(),
                connection,
                task,
                session_input,
                deadline_planned,
                access,
                self.strict_turn_observation,
            )
            .finish_loaded(
                &plan,
                response,
                request.provider_session_ref().as_provider_value(),
            )
            .await
        })
    }

    fn resume_session(
        &self,
        plan: PreflightPlan,
        request: ResumeSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async move {
            validate_session_deadline(request.deadline().is_some())?;
            validate_session_plan_agreement(&plan, request.plan_agreement())?;
            let behavior = self.validate_plan(&plan)?;
            validate_workspace_behavior(&behavior, request.access_policy())?;
            self.validate_native_options(
                &plan,
                request.access_policy(),
                request.options(),
                NativeAuthMode::Unauthenticated,
            )?;
            if self.trusted_chatgpt_gate.is_some() {
                validate_exact_preflight_version(&plan)?;
            }
            if self.strict_turn_observation {
                validate_exact_turn_observation_version(&plan)?;
            }
            self.refuse_registered_continuation()?;
            self.refuse_selected_skill_continuation()?;
            let session_input = CodexSessionInput::for_resume(&plan, request.options(), &services)?;
            require_continuity_capabilities(&plan, Capability::Resume)?;
            validate_attachment_binding(
                &plan,
                request.resume_binding(),
                request.working_resource(),
                request.access_policy(),
            )?;
            let deadline_planned = plan
                .requirements()
                .host_services()
                .any(|service| service == HostServiceKind::Time);
            let model = plan.model_id().ok_or_else(|| {
                failure(
                    "swallowtail.codex.app_server.model_missing",
                    "Codex app-server session requires a preflight-bound model",
                )
            })?;
            let scope = scope("resume", request.request_id());
            let access = CodexSessionAccess::prepare(
                &plan,
                request.access_policy(),
                request.working_resource(),
                scope.clone(),
                &services,
            )
            .await?;
            let exclude_turns = supports_exclude_turns(&plan)?;
            let experimental_api = session_input.requires_experimental_api()
                || access.requires_experimental_api()
                || exclude_turns
                || self.trusted_chatgpt_gate.is_some();
            let connection = self
                .start_connection(
                    &plan,
                    behavior,
                    scope,
                    Some(access.working_resource().clone()),
                    &services,
                    // Session open, load and resume keep their existing unbounded
                    // handshake; bounding it is tracked separately.
                    InitBound {
                        experimental_api,
                        cancellation: None,
                        deadline: None,
                        timed_out: INITIALIZE_TIMED_OUT,
                    },
                )
                .await;
            let (connection, task) = match connection {
                Ok(connection) => connection,
                Err(error) => {
                    return Err(error.with_cleanup(access.release().await));
                }
            };
            let (connection, task) = if let Some(gate) = self.trusted_chatgpt_gate.as_deref() {
                let mut probe_params = Value::Object(serde_json::Map::new());
                access.apply_thread(&mut probe_params);
                let cwd = probe_params.get("cwd").and_then(Value::as_str);
                match enforce_session_preflight_gate(
                    gate,
                    SessionPreflightContext {
                        request_id: request.request_id(),
                        model,
                        cwd,
                        cancellation: None,
                        deadline: request.deadline(),
                    },
                    &connection,
                    task,
                    &services,
                )
                .await
                {
                    Ok(pair) => pair,
                    Err(error) => {
                        let release = access.release().await;
                        let cleanup = match error.cleanup() {
                            Some(existing) => existing.clone().merge(release),
                            None => release,
                        };
                        return Err(error.with_cleanup(cleanup));
                    }
                }
            } else {
                (connection, task)
            };
            let mut params = serde_json::json!({
                "threadId": request.provider_session_ref().as_provider_value(),
                "model": model.as_str()
            });
            if exclude_turns {
                params["excludeTurns"] = Value::Bool(true);
            }
            access.apply_thread(&mut params);
            session_input.apply_resume(&mut params);
            let response = match access
                .verify_retained_checkout(
                    &connection,
                    request.provider_session_ref().as_provider_value(),
                )
                .await
            {
                Ok(()) => connection.request("thread/resume", params).await,
                Err(error) => Err(error),
            };
            PendingSessionOpen::new(
                request.request_id().clone(),
                connection,
                task,
                session_input,
                deadline_planned,
                access,
                self.strict_turn_observation,
            )
            .finish(
                &plan,
                response,
                Some(request.provider_session_ref().as_provider_value()),
            )
            .await
        })
    }
}
