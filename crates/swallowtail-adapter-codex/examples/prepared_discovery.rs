#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "examples abbreviate error handling"
)]
#![allow(
    missing_docs,
    reason = "examples are illustrative programs, not documented API"
)]
use swallowtail_adapter_codex::{
    CODEX_NATIVE_COMMAND_DECISION_DECLINE, CodexAccountFingerprint, CodexExecProfileInput,
    CodexModelSelection, CodexPreparationInput, CodexPreparationProbe, CodexPreparedArchive,
    CodexPreparedCatalogue, CodexPreparedDelete, CodexPreparedDriver, CodexPreparedExec,
    CodexPreparedIntegration, CodexPreparedRestore, CodexPreparedSession,
    CodexPreparedSessionCatalogue, CodexPreparedSessionImport,
    CodexPreparedSignedInTrustedProjectSession, CodexPreparedTrustedProjectSession,
    CodexSessionCatalogueInput, CodexSessionManagementInput, CodexSessionProfileInput,
    CodexSignedInAuthEvidence, CodexSignedInTrustedProjectSessionHandle,
    codex_chatgpt_subscription_access_profile, codex_native_command_approval_extension,
    prepare_codex,
};
#[cfg(unix)]
use swallowtail_adapter_codex::{CodexNativeDiscoveryEvidence, CodexNativeDiscoveryRequest};
use swallowtail_core::{
    AccessStatus, ConfiguredInstanceId, ExecutionHostId, ExternalNetworkPolicy,
    ExternalSearchPolicy, InstanceRevision, ModelCatalogEntry, ModelId, ModelRouteId,
    ModelRouteRevision, ProviderApprovalPolicy, ProviderSessionCatalogueBounds,
};
use swallowtail_runtime::{
    CallbackPayload, CallbackRequest, CallbackRequestKind, CallbackResponse, CallbackResult,
    Deadline, DiscoveryCancellation, EnvironmentRef, HostServices, InstalledExecutableTarget,
    InteractiveSessionHandle, LoadedSession, OperationContent, PreparationFailure,
    PreparedAccessEvidence, ProviderSessionCandidate, ProviderSessionCatalogueId,
    ProviderSessionCatalogueOutcome, ProviderSessionImportOutcome,
    ProviderSessionManagementBinding, ProviderSessionManagementOutcome, RequestId, RunHandle,
    RuntimeFailure, ScopeId, SessionOptions, WorkingResourceRef,
};

async fn prepare_installed_codex(
    host: ExecutionHostId,
    services: HostServices,
    target: InstalledExecutableTarget,
    environment: EnvironmentRef,
    access_status: AccessStatus,
    deadline: Deadline,
) -> Result<CodexPreparedIntegration, PreparationFailure> {
    let access_profile =
        codex_chatgpt_subscription_access_profile(access_status.profile_id().clone());
    let input = CodexPreparationInput::new(
        CodexPreparedDriver::AppServer,
        ConfiguredInstanceId::new("codex.local").expect("instance id is valid"),
        InstanceRevision::new("1").expect("instance revision is valid"),
        host,
        target,
        environment,
        access_profile,
        PreparedAccessEvidence::caller_asserted(access_status),
    );
    let probe = CodexPreparationProbe::new(
        RequestId::new("codex-prepare").expect("request id is valid"),
        ScopeId::new("codex-prepare").expect("scope id is valid"),
        deadline,
        DiscoveryCancellation::new(),
    );
    prepare_codex(input, probe, services).await
}

fn prepare_read_only_session(
    prepared: &CodexPreparedIntegration,
    model: CodexModelSelection,
    working_resource: WorkingResourceRef,
) -> Result<CodexPreparedSession, PreparationFailure> {
    prepared.prepare_read_only_session(CodexSessionProfileInput::new(
        RequestId::new("codex-session").expect("request id is valid"),
        model,
        working_resource,
        None,
        SessionOptions::default(),
    ))
}

fn prepare_native_project(
    prepared_local_unauthenticated: &CodexPreparedIntegration,
    model: CodexModelSelection,
    approved_checkout: WorkingResourceRef,
    approval: ProviderApprovalPolicy,
) -> Result<CodexPreparedTrustedProjectSession, PreparationFailure> {
    prepared_local_unauthenticated.prepare_trusted_project_session(
        CodexSessionProfileInput::new(
            RequestId::new("native-codex-session").expect("valid request id"),
            model,
            approved_checkout,
            None,
            SessionOptions::default(),
        ),
        approval,
    )
}

fn prepare_signed_in_native_project(
    prepared_chatgpt_subscription: &CodexPreparedIntegration,
    model: CodexModelSelection,
    approved_checkout: WorkingResourceRef,
    approval: ProviderApprovalPolicy,
) -> Result<CodexPreparedSignedInTrustedProjectSession, PreparationFailure> {
    prepared_chatgpt_subscription.prepare_signed_in_trusted_project_session(
        CodexSessionProfileInput::new(
            RequestId::new("signed-in-native-codex-session").expect("valid request id"),
            model,
            approved_checkout,
            None,
            SessionOptions::default(),
        ),
        approval,
    )
}

async fn open_signed_in_native_project(
    session: &CodexPreparedSignedInTrustedProjectSession,
    services: HostServices,
) -> Result<
    (
        CodexSignedInTrustedProjectSessionHandle,
        CodexSignedInAuthEvidence,
    ),
    RuntimeFailure,
> {
    let handle = session.open_session(services).await?;
    // Inspect redacted auth observations and explicit unknowns before prompting.
    let evidence = handle.auth_evidence().clone();
    let _continuity_verified = evidence.account_continuity_verified();
    let _entitlement_proven = evidence.proves_entitlement_or_execution();
    let _effective_metering = evidence.effective_metering();
    Ok((handle, evidence))
}

fn prepare_signed_in_read_only_native_project(
    prepared_chatgpt_subscription: &CodexPreparedIntegration,
    model: CodexModelSelection,
    approved_checkout: WorkingResourceRef,
) -> Result<CodexPreparedSignedInTrustedProjectSession, PreparationFailure> {
    prepared_chatgpt_subscription.prepare_signed_in_read_only_trusted_project_session(
        CodexSessionProfileInput::new(
            RequestId::new("signed-in-read-only-codex-session").expect("valid request id"),
            model,
            approved_checkout,
            None,
            SessionOptions::default(),
        ),
    )
}

// Works for both signed-in modes. Account evidence stays a separate claim.
#[cfg(unix)]
async fn inspect_native_context(
    handle: &mut CodexSignedInTrustedProjectSessionHandle,
    deadline: Deadline,
    services: HostServices,
) -> Result<CodexNativeDiscoveryEvidence, RuntimeFailure> {
    let request = CodexNativeDiscoveryRequest::new(deadline)
        .with_skill("project-authoring", ["references/guide.md"]);
    let evidence = handle
        .discover_native_context(request, services.clone())
        .await?;
    for source in evidence.instruction_sources() {
        println!("Codex loaded {}", source.display());
    }
    for skill in evidence.skills() {
        println!(
            "{} is enabled at {}",
            skill.name(),
            skill.descriptor().display()
        );
    }
    assert!(!evidence.model_invocation_verified());
    assert!(!handle.auth_evidence().account_continuity_verified());
    // Repeat before relying on evidence that was shown earlier.
    handle
        .revalidate_native_context(&evidence, deadline, services)
        .await?;
    Ok(evidence)
}

async fn resume_signed_in_native_project(
    session: &CodexPreparedSignedInTrustedProjectSession,
    binding: swallowtail_runtime::SessionResumeBinding,
    expected_account: CodexAccountFingerprint,
    services: HostServices,
) -> Result<CodexSignedInTrustedProjectSessionHandle, RuntimeFailure> {
    session
        .resume_session(
            RequestId::new("signed-in-native-codex-resume").expect("valid request id"),
            binding,
            expected_account,
            services,
        )
        .map_err(|failure| RuntimeFailure::new(failure.diagnostic().safe().clone()))?
        .await
}

// Call after displaying the provider's command and receiving a decline.
fn decline_native_command(request: &CallbackRequest) -> Option<CallbackResponse> {
    let CallbackRequestKind::Extension(extension) = request.kind() else {
        return None;
    };
    if extension.namespace() != &codex_native_command_approval_extension() {
        return None;
    }
    let payload = serde_json::json!({ "decision": CODEX_NATIVE_COMMAND_DECISION_DECLINE })
        .to_string()
        .into_bytes();
    Some(CallbackResponse::for_request(
        request,
        CallbackResult::Success(CallbackPayload::new(payload, 64).expect("bounded decision")),
    ))
}

fn prepare_thread_catalogue(
    prepared: &CodexPreparedIntegration,
    working_resource: WorkingResourceRef,
    bounds: ProviderSessionCatalogueBounds,
) -> Result<CodexPreparedSessionCatalogue, PreparationFailure> {
    prepared.prepare_session_catalogue(CodexSessionCatalogueInput::new(
        RequestId::new("codex-thread-catalogue").expect("request id is valid"),
        ProviderSessionCatalogueId::new("codex-thread-catalogue").expect("catalogue id is valid"),
        working_resource,
        bounds,
    ))
}

async fn list_threads(
    catalogue: &CodexPreparedSessionCatalogue,
    services: HostServices,
) -> Result<ProviderSessionCatalogueOutcome, swallowtail_runtime::ProviderSessionOperationFailure> {
    catalogue.list_sessions(services).await
}

fn prepare_thread_import(
    prepared: &CodexPreparedIntegration,
    catalogue: &CodexPreparedSessionCatalogue,
    candidate: ProviderSessionCandidate,
    model: CodexModelSelection,
    working_resource: WorkingResourceRef,
) -> Result<CodexPreparedSessionImport, PreparationFailure> {
    prepared.prepare_read_only_session_import(
        catalogue,
        candidate,
        CodexSessionProfileInput::new(
            RequestId::new("codex-thread-import").expect("request id is valid"),
            model,
            working_resource,
            None,
            SessionOptions::default(),
        ),
    )
}

async fn import_thread(
    import: &CodexPreparedSessionImport,
    services: HostServices,
) -> Result<ProviderSessionImportOutcome, swallowtail_runtime::ProviderSessionOperationFailure> {
    import.import_session(services).await
}

async fn load_imported_thread(
    session: &CodexPreparedSession,
    import: &ProviderSessionImportOutcome,
    services: HostServices,
) -> Result<LoadedSession, RuntimeFailure> {
    session
        .load_session(
            RequestId::new("codex-imported-load").expect("request id is valid"),
            import.binding().clone(),
            services,
        )
        .map_err(|failure| RuntimeFailure::new(failure.diagnostic().safe().clone()))?
        .await
}

fn prepare_offline_exec(
    prepared: &CodexPreparedIntegration,
    model: CodexModelSelection,
    working_resource: WorkingResourceRef,
) -> Result<CodexPreparedExec, PreparationFailure> {
    prepared.prepare_structured_exec(CodexExecProfileInput::new(
        RequestId::new("codex-exec").expect("request id is valid"),
        OperationContent::new("consumer-owned prompt").expect("prompt is valid"),
        model,
        working_resource,
        ExternalNetworkPolicy::Denied,
        ExternalSearchPolicy::Disabled,
    ))
}

async fn list_models(
    catalogue: &CodexPreparedCatalogue,
    services: HostServices,
) -> Result<Vec<ModelCatalogEntry>, RuntimeFailure> {
    catalogue.list_models(services).await
}

async fn open_session(
    session: &CodexPreparedSession,
    services: HostServices,
) -> Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure> {
    session.open_session(services).await
}

async fn start_exec(
    exec: &CodexPreparedExec,
    services: HostServices,
) -> Result<Box<dyn RunHandle>, RuntimeFailure> {
    exec.start_run(services).await
}

fn prepare_archive(
    prepared: &CodexPreparedIntegration,
    request_id: RequestId,
    binding: ProviderSessionManagementBinding,
) -> Result<CodexPreparedArchive, PreparationFailure> {
    prepared.prepare_archive_session(CodexSessionManagementInput::new(request_id, binding))
}

fn prepare_restore(
    prepared: &CodexPreparedIntegration,
    request_id: RequestId,
    binding: ProviderSessionManagementBinding,
) -> Result<CodexPreparedRestore, PreparationFailure> {
    prepared.prepare_restore_session(CodexSessionManagementInput::new(request_id, binding))
}

fn prepare_delete(
    prepared: &CodexPreparedIntegration,
    request_id: RequestId,
    binding: ProviderSessionManagementBinding,
) -> Result<CodexPreparedDelete, PreparationFailure> {
    prepared.prepare_delete_session(CodexSessionManagementInput::new(request_id, binding))
}

async fn execute_archive(
    prepared: &CodexPreparedArchive,
    services: HostServices,
) -> Result<ProviderSessionManagementOutcome, RuntimeFailure> {
    prepared.execute(services).await
}

fn main() {
    let _ = prepare_installed_codex;
    let _ = prepare_read_only_session;
    let _ = prepare_native_project;
    let _ = prepare_signed_in_native_project;
    let _ = prepare_signed_in_read_only_native_project;
    let _ = open_signed_in_native_project;
    #[cfg(unix)]
    let _ = inspect_native_context;
    let _ = resume_signed_in_native_project;
    let _ = decline_native_command;
    let _ = prepare_thread_catalogue;
    let _ = list_threads;
    let _ = prepare_thread_import;
    let _ = import_thread;
    let _ = load_imported_thread;
    let _ = prepare_offline_exec;
    let _ = list_models;
    let _ = open_session;
    let _ = start_exec;
    let _ = prepare_archive;
    let _ = prepare_restore;
    let _ = prepare_delete;
    let _ = execute_archive;
    let _ = CodexModelSelection::new(
        ModelRouteId::new("codex-route").expect("route id is valid"),
        ModelRouteRevision::new("1").expect("route revision is valid"),
        ModelId::new("explicit-model").expect("model id is valid"),
    );
}
