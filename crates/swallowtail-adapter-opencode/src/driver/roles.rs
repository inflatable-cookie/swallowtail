use swallowtail_core::ModelCatalogEntry;
use swallowtail_runtime::{
    ArchiveProviderSessionRequest, DeleteProviderSessionRequest, InteractiveSessionDriver,
    InteractiveSessionHandle, LoadSessionRequest, LoadedSession, ModelCatalogDriver,
    ModelCatalogRequest, OpenSessionRequest, ProviderSessionCatalogueDriver,
    ProviderSessionCatalogueOutcome, ProviderSessionCataloguePlan, ProviderSessionCatalogueRequest,
    ProviderSessionHistoryDriver, ProviderSessionHistoryPage, ProviderSessionHistoryPlan,
    ProviderSessionHistoryRequest, ProviderSessionImportDriver, ProviderSessionImportOutcome,
    ProviderSessionImportPlan, ProviderSessionImportRequest, ProviderSessionManagementDriver,
    ProviderSessionManagementOutcome, ProviderSessionManagementPlan, ProviderSessionOperationFailure,
    ProviderSessionOperationFailureStage, ProviderSessionReconciliationDriver,
    ProviderSessionReconciliationOutcome, ProviderSessionReconciliationPlan,
    ProviderSessionReconciliationRequest, RequestId, RestoreProviderSessionRequest,
    ResumeSessionRequest, RunHandle, RuntimeSessionId, SessionResumeBinding, StructuredRunDriver,
    StructuredRunRequest, WorkingResourceRef,
};

impl ModelCatalogDriver for OpenCodeHttpDriver {
    fn list_models(
        &self,
        plan: PreflightPlan,
        request: ModelCatalogRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<ModelCatalogEntry>, RuntimeFailure>> {
        Box::pin(async move {
            require_services(&services, false)?;
            if plan.requirements().driver_role() != DriverRole::ModelCatalog {
                return Err(unsupported("model catalogue outside its prepared role"));
            }
            let catalogue = self.attach(&plan)?
                .server_models(
                    scope("models", request.request_id().as_str())?,
                    &services,
                    read_control(request.deadline()),
                )
                .await?;
            Ok(catalogue.entries().cloned().collect())
        })
    }
}

struct SessionOperation<'a> {
    request_id: &'a RequestId,
    resource: &'a WorkingResourceRef,
    binding: Option<&'a SessionResumeBinding>,
    deadline: Option<Deadline>,
}

impl OpenCodeHttpDriver {
    async fn session(
        &self,
        attachment: &Attachment,
        plan: PreflightPlan,
        operation: SessionOperation<'_>,
        services: HostServices,
    ) -> Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure> {
        let provider = plan.provider_id().ok_or_else(|| unsupported("a provider-free session"))?;
        let model = plan.model_id().ok_or_else(|| unsupported("a model-free session"))?;
        if plan.model_route_id().is_none() {
            return Err(unsupported("a session without an exact model route"));
        }
        let catalogue = attachment.models(
            &plan,
            operation.resource,
            scope("session-models", operation.request_id.as_str())?,
            &services,
            read_control(operation.deadline),
        )
        .await?;
        let selection = catalogue.select(provider, model, None)?;
        let config = V2SessionConfig {
            request_id: operation.request_id.clone(),
            runtime_session_id: RuntimeSessionId::new(format!("opencode:{}", operation.request_id.as_str()))
                .map_err(|_| unsupported("an invalid runtime session ID"))?,
            deadline: operation.deadline,
            image_attachments: validate_attachment_plan(&plan, &services)?,
            provider_callbacks: provider_callbacks(&plan)?,
            active_turn_detachment: active_turn_detachment(&plan)?,
            resume_binding: operation.binding.cloned(),
            private_session_id: None,
            plan,
            resource: operation.resource.clone(),
            directory: catalogue.directory().to_owned(),
            model: selection,
        };
        attachment.open_session(config, services).await.map(|handle| {
            Box::new(handle) as Box<dyn InteractiveSessionHandle>
        })
    }
}

impl InteractiveSessionDriver for OpenCodeHttpDriver {
    #[expect(clippy::expect_used, reason = "invariant established by validation earlier on this path")]
    fn open_session(
        &self,
        plan: PreflightPlan,
        request: OpenSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async move {
            require_recovery_admission()?;
            validate_open(&plan, &request, &services)?;
            self.session(
                &self.attach(&plan)?,
                plan,
                SessionOperation {
                    request_id: request.request_id(),
                    resource: request.working_resource().expect("validated resource"),
                    binding: None,
                    deadline: request.deadline(),
                },
                services,
            ).await
        })
    }

    fn load_session(
        &self,
        plan: PreflightPlan,
        request: LoadSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<LoadedSession, RuntimeFailure>> {
        Box::pin(async move {
            require_recovery_admission()?;
            require_continuity(&plan, Capability::LoadSession)?;
            let resource = request.working_resource()
                .ok_or_else(|| unsupported("a resource-free session load"))?;
            validate_attachment_request(
                &plan,
                AttachmentValidation::new(
                    request.resume_binding(),
                    resource,
                    request.access_policy(),
                    request.deadline(),
                    request.options(),
                    request.plan_agreement(),
                ),
                &services,
            )?;
            let attachment = self.attach(&plan)?;
            let replay = attachment.load(
                ReplayRequest {
                    plan: &plan,
                    binding: request.resume_binding(),
                    resource,
                    scope: scope("load", request.request_id().as_str())?,
                    control: read_control(request.deadline()),
                },
                &services,
            ).await?;
            let handle = self.session(
                &attachment,
                plan,
                SessionOperation {
                    request_id: request.request_id(),
                    resource,
                    binding: Some(request.resume_binding()),
                    deadline: request.deadline(),
                },
                services,
            ).await?;
            Ok(LoadedSession::new(replay, handle))
        })
    }

    fn resume_session(
        &self,
        plan: PreflightPlan,
        request: ResumeSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async move {
            require_recovery_admission()?;
            require_continuity(&plan, Capability::Resume)?;
            validate_attachment_request(
                &plan,
                AttachmentValidation::new(
                    request.resume_binding(),
                    request.working_resource(),
                    request.access_policy(),
                    request.deadline(),
                    request.options(),
                    request.plan_agreement(),
                ),
                &services,
            )?;
            self.session(
                &self.attach(&plan)?,
                plan,
                SessionOperation {
                    request_id: request.request_id(),
                    resource: request.working_resource(),
                    binding: Some(request.resume_binding()),
                    deadline: request.deadline(),
                },
                services,
            ).await
        })
    }
}

fn require_recovery_admission() -> Result<(), RuntimeFailure> {
    Err(unsupported("interactive sessions without qualified provider-managed recovery"))
}

impl ProviderSessionCatalogueDriver for OpenCodeHttpDriver {
    fn list_provider_sessions(
        &self,
        plan: ProviderSessionCataloguePlan,
        request: ProviderSessionCatalogueRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionCatalogueOutcome, ProviderSessionOperationFailure>> {
        Box::pin(async move {
            self.attach(plan.preflight()).map_err(before_dispatch)?
                .list_sessions(&plan, &request, &services).await
        })
    }
}

impl ProviderSessionImportDriver for OpenCodeHttpDriver {
    fn import_provider_session(
        &self,
        plan: ProviderSessionImportPlan,
        request: ProviderSessionImportRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionImportOutcome, ProviderSessionOperationFailure>> {
        Box::pin(async move {
            self.attach(plan.preflight()).map_err(before_dispatch)?
                .import_session(&plan, &request, &services).await
        })
    }
}

impl ProviderSessionHistoryDriver for OpenCodeHttpDriver {
    fn page_provider_session_history(
        &self,
        plan: ProviderSessionHistoryPlan,
        request: ProviderSessionHistoryRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionHistoryPage, RuntimeFailure>> {
        Box::pin(async move {
            self.attach(plan.preflight())?.page_history(&plan, &request, &services).await
        })
    }
}

impl ProviderSessionReconciliationDriver for OpenCodeHttpDriver {
    fn reconcile_provider_session(
        &self,
        plan: ProviderSessionReconciliationPlan,
        request: ProviderSessionReconciliationRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionReconciliationOutcome, RuntimeFailure>> {
        Box::pin(async move {
            self.attach(plan.preflight())?.reconcile_session(&plan, &request, &services).await
        })
    }
}

impl ProviderSessionManagementDriver for OpenCodeHttpDriver {
    fn archive_session(
        &self,
        _plan: ProviderSessionManagementPlan,
        _request: ArchiveProviderSessionRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionManagementOutcome, RuntimeFailure>> {
        Box::pin(async { Err(unsupported("provider-session archive")) })
    }

    fn restore_session(
        &self,
        _plan: ProviderSessionManagementPlan,
        _request: RestoreProviderSessionRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionManagementOutcome, RuntimeFailure>> {
        Box::pin(async { Err(unsupported("provider-session restore")) })
    }

    fn delete_session(
        &self,
        plan: ProviderSessionManagementPlan,
        request: DeleteProviderSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<ProviderSessionManagementOutcome, RuntimeFailure>> {
        Box::pin(async move {
            self.attach(plan.preflight())?.delete_session(&plan, &request, &services).await
        })
    }
}

impl StructuredRunDriver for OpenCodeHttpDriver {
    fn start_run(
        &self,
        _plan: PreflightPlan,
        _request: StructuredRunRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn RunHandle>, RuntimeFailure>> {
        Box::pin(async { Err(unsupported("structured runs on OpenCode 2")) })
    }
}

fn read_control(deadline: Option<Deadline>) -> ReadControl<'static> {
    ReadControl { cancellation: None, deadline }
}

fn before_dispatch(error: RuntimeFailure) -> ProviderSessionOperationFailure {
    ProviderSessionOperationFailure::new(
        ProviderSessionOperationFailureStage::BeforeDispatch,
        error.diagnostic().clone(),
    )
}
