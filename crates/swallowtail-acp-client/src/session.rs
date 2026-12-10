use crate::connection::{AcpConnection, AcpConnectionHooks, StandardAcpHooks};
use crate::diagnostics::AcpDiagnostics;
use crate::transport::AcpTransport;
use crate::turn::{
    AcpTurnHandle, AcpTurnSink, ActiveSlot, ActiveTask, ActiveTurn, ActiveTurnConfig,
    TurnCancellation,
};
use futures_channel::oneshot;
use futures_util::{
    future::{AbortHandle, Abortable, Either, select},
    lock::Mutex as AsyncMutex,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{CancellationScope, ExecutionHostId, SafeDiagnostic, SessionRef};
use swallowtail_runtime::{
    BoxFuture, CancellationAcknowledgement, CancellationControl, CleanupOutcome, CredentialLease,
    HostServices, InteractiveSessionHandle, JoinedTask, NegotiatedSessionModelOptions, RequestId,
    ResourceLease, RuntimeFailure, RuntimeSessionId, ScopeId, SessionCleanupRequest,
    SessionResumeBinding, TurnHandle, TurnRequest, bound_session_cleanup,
};

/// Turn request validation policy for [`AcpSessionHandle`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TurnValidationPolicy {
    /// Reject turn deadlines, attachments, and structured output.
    #[default]
    RejectDeadlineAttachmentsStructured,
}

/// Configuration for [`AcpSessionHandle`] and [`open_acp_session`].
#[derive(Clone, Copy, Debug)]
pub struct AcpSessionConfig {
    /// Prefix for `RuntimeSessionId` and turn `ScopeId` values (e.g. `"kiro-acp"`).
    pub scope_prefix: &'static str,
    /// Turn configuration (diagnostics, stop reason policy, usage progress policy).
    pub turn_config: ActiveTurnConfig,
    /// Turn validation policy.
    pub turn_validation: TurnValidationPolicy,
}

impl AcpSessionConfig {
    /// Creates a standard session configuration for a pure-ACP adapter.
    #[must_use]
    pub const fn new(scope_prefix: &'static str, diagnostics: AcpDiagnostics) -> Self {
        Self {
            scope_prefix,
            turn_config: ActiveTurnConfig::new(diagnostics),
            turn_validation: TurnValidationPolicy::RejectDeadlineAttachmentsStructured,
        }
    }

    /// Replaces the turn configuration used for active turns on this session.
    #[must_use]
    pub const fn with_turn_config(mut self, turn_config: ActiveTurnConfig) -> Self {
        self.turn_config = turn_config;
        self
    }
}

/// Session-level cancellation controller backed by [`AcpConnection::cancel_session`].
pub struct SessionCancellation {
    connection: Arc<AcpConnection>,
    requested: AsyncMutex<bool>,
}

impl SessionCancellation {
    /// Creates a new session cancellation controller.
    #[must_use]
    pub fn new(connection: Arc<AcpConnection>) -> Self {
        Self {
            connection,
            requested: AsyncMutex::new(false),
        }
    }
}

impl CancellationControl for SessionCancellation {
    fn scope(&self) -> CancellationScope {
        CancellationScope::InteractiveSession
    }

    fn request(&self) -> BoxFuture<'_, Result<CancellationAcknowledgement, RuntimeFailure>> {
        Box::pin(async move {
            let mut requested = self.requested.lock().await;
            if *requested {
                Ok(CancellationAcknowledgement::AlreadyRequested)
            } else {
                self.connection.cancel_session().await?;
                *requested = true;
                Ok(CancellationAcknowledgement::Requested)
            }
        })
    }
}

/// Shared [`InteractiveSessionHandle`] implementation for ACP v1 adapters.
///
/// The session owns prompt dispatch and settlement until the caller claims the turn.
pub struct AcpSessionHandle {
    config: AcpSessionConfig,
    request_id: RequestId,
    runtime_id: RuntimeSessionId,
    provider_ref: SessionRef,
    provider_id: String,
    execution_host_id: ExecutionHostId,
    connection: Arc<AcpConnection>,
    cancellation: SessionCancellation,
    pump_task: Option<Box<dyn JoinedTask>>,
    services: HostServices,
    resource: Option<ResourceLease>,
    credential: Option<CredentialLease>,
    active: ActiveSlot,
    pending_start: Option<PendingStart>,
    negotiated_model_options: Option<NegotiatedSessionModelOptions>,
}

struct PendingStart {
    abort: AbortHandle,
    settled: oneshot::Receiver<()>,
}

impl AcpSessionHandle {
    /// Attaches negotiated model options observed during `session/new`.
    #[must_use]
    pub fn with_negotiated_model_options(
        mut self,
        options: Option<NegotiatedSessionModelOptions>,
    ) -> Self {
        self.negotiated_model_options = options;
        self
    }

    /// Attaches a delegated credential lease released when the session closes.
    #[must_use]
    pub fn with_credential_lease(mut self, lease: Option<CredentialLease>) -> Self {
        self.credential = lease;
        self
    }
}

/// Bound runtime context required to open an [`AcpSessionHandle`].
pub struct AcpSessionOpenContext {
    /// Operation scope owning the session pump task.
    pub scope: ScopeId,
    /// Originating open-session request id.
    pub request_id: RequestId,
    /// Execution host bound by preflight.
    pub execution_host_id: ExecutionHostId,
    /// Resolved working-resource lease owned by the session.
    pub resource: ResourceLease,
    /// Host services for task spawning and cleanup.
    pub services: HostServices,
    /// Adapter session and turn configuration.
    pub config: AcpSessionConfig,
}

/// Reaps a transport that never reached its pump task.
///
/// Closing only the write side leaves a spawned stdio child unreaped and a
/// remote connection open, so the same force-stop, wait and close path the
/// pump uses runs here as well.
async fn reap_unstarted_transport(transport: AcpTransport, diagnostics: &AcpDiagnostics) {
    let (writer, reader) = transport.split();
    writer.begin_close().await;
    let _ = reader.finish_and_cleanup(true, diagnostics).await;
}

/// Opens a standard ACP session over `transport`, ensuring no process or pump leak on failure.
///
/// Validates `runtime_id` before spawning the pump task, and reaps the transport when that
/// validation or task lookup fails. A failed handshake or session creation closes the
/// connection and joins the pump task.
pub async fn open_acp_session<F, Fut>(
    transport: AcpTransport,
    context: AcpSessionOpenContext,
    handshake: F,
) -> Result<AcpSessionHandle, Box<(RuntimeFailure, ResourceLease)>>
where
    F: FnOnce(Arc<AcpConnection>) -> Fut,
    Fut: Future<Output = Result<String, RuntimeFailure>>,
{
    open_acp_session_with_hooks(transport, context, Arc::new(StandardAcpHooks), handshake).await
}

/// Opens an ACP session with custom [`AcpConnectionHooks`], ensuring no transport/pump leak on failure.
pub async fn open_acp_session_with_hooks<F, Fut>(
    transport: AcpTransport,
    context: AcpSessionOpenContext,
    hooks: Arc<dyn AcpConnectionHooks>,
    handshake: F,
) -> Result<AcpSessionHandle, Box<(RuntimeFailure, ResourceLease)>>
where
    F: FnOnce(Arc<AcpConnection>) -> Fut,
    Fut: Future<Output = Result<String, RuntimeFailure>>,
{
    let AcpSessionOpenContext {
        scope,
        request_id,
        execution_host_id,
        resource,
        services,
        config,
    } = context;
    let diagnostics = config.turn_config.diagnostics;
    let runtime_id =
        match RuntimeSessionId::new(format!("{}:{}", config.scope_prefix, request_id.as_str())) {
            Ok(id) => id,
            Err(_) => {
                reap_unstarted_transport(transport, &diagnostics).await;
                return Err(Box::new(((diagnostics.malformed)(), resource)));
            }
        };
    let task_service = match services.task().cloned() {
        Some(task_service) => task_service,
        None => {
            reap_unstarted_transport(transport, &diagnostics).await;
            return Err(Box::new(((diagnostics.task_service_missing)(), resource)));
        }
    };
    let connection = AcpConnection::new(transport, services.clone(), diagnostics, hooks);
    let pump_connection = Arc::clone(&connection);
    let pump_task =
        match task_service.spawn(scope, Box::pin(async move { pump_connection.pump().await })) {
            Ok(task) => task,
            Err(error) => {
                let _ = connection.cancel_session().await;
                connection.pump().await;
                return Err(Box::new((error, resource)));
            }
        };
    let provider_id = match handshake(Arc::clone(&connection)).await {
        Ok(provider_id) => provider_id,
        Err(error) => {
            connection.begin_close().await;
            let _ = pump_task.join().await;
            return Err(Box::new((error, resource)));
        }
    };
    if let Err(error) = connection.set_session_id(provider_id.clone()) {
        connection.begin_close().await;
        let _ = pump_task.join().await;
        return Err(Box::new((error, resource)));
    }
    let provider_ref = match SessionRef::new(&provider_id) {
        Ok(provider_ref) => provider_ref,
        Err(_) => {
            connection.begin_close().await;
            let _ = pump_task.join().await;
            return Err(Box::new(((diagnostics.malformed)(), resource)));
        }
    };
    Ok(AcpSessionHandle {
        config,
        request_id,
        runtime_id,
        provider_ref,
        provider_id,
        execution_host_id,
        connection: Arc::clone(&connection),
        cancellation: SessionCancellation::new(connection),
        pump_task: Some(pump_task),
        services,
        resource: Some(resource),
        credential: None,
        active: Arc::new(Mutex::new(None)),
        pending_start: None,
        negotiated_model_options: None,
    })
}

impl InteractiveSessionHandle for AcpSessionHandle {
    fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    fn session_id(&self) -> &RuntimeSessionId {
        &self.runtime_id
    }

    fn provider_session_ref(&self) -> Option<&SessionRef> {
        Some(&self.provider_ref)
    }

    fn resume_binding(&self) -> Option<&SessionResumeBinding> {
        None
    }

    fn negotiated_model_options(&self) -> Option<&NegotiatedSessionModelOptions> {
        self.negotiated_model_options.as_ref()
    }

    fn start_turn<'a>(
        &'a mut self,
        request: TurnRequest,
        services: HostServices,
    ) -> BoxFuture<'a, Result<Box<dyn TurnHandle>, RuntimeFailure>> {
        Box::pin(async move {
            let diagnostics = self.config.turn_config.diagnostics;
            services.require_execution_host(&self.execution_host_id)?;
            validate_turn(&request, self.config.turn_validation, diagnostics)?;
            if let Some(pending) = &mut self.pending_start {
                // Keep the receiver in the session even if this retry is also dropped.
                let _ = (&mut pending.settled).await;
                self.pending_start = None;
            }
            reap_finished(&self.active).await?;
            if self.active.lock_unpoisoned().is_some() {
                return Err((diagnostics.turn_active)());
            }
            let task_service = services
                .task()
                .cloned()
                .ok_or_else(diagnostics.task_service_missing)?;
            let scope = ScopeId::new(format!(
                "{}:turn:{}",
                self.config.scope_prefix,
                request.turn_id().as_str()
            ))
            .map_err(|_| (diagnostics.malformed)())?;

            let (turn, events, terminal) = ActiveTurn::new(
                request.turn_id().clone(),
                self.provider_id.clone(),
                self.config.turn_config,
            )?;
            let turn_sink: Arc<dyn AcpTurnSink> = turn;
            let connection = Arc::clone(&self.connection);
            let prompt_turn = Arc::clone(&turn_sink);
            let cancellation = Arc::new(TurnCancellation::new(
                Arc::clone(&self.connection),
                self.provider_id.clone(),
                Arc::clone(&turn_sink),
            ));
            let prompt_cancellation = Arc::clone(&cancellation);
            let prompt = json!({
                "sessionId": self.provider_id,
                "prompt": [{"type": "text", "text": request.content().as_str()}]
            });
            // Keep the send alive if the start future is dropped mid-write. Once
            // dispatched, the worker cancels and drains a prompt nobody claimed.
            let (started, dispatch_result) = oneshot::channel();
            let (claim, claimed) = oneshot::channel();
            let (settle, settled) = oneshot::channel();
            let (abort, abort_registration) = AbortHandle::new_pair();
            let task = task_service.spawn(
                scope,
                Box::pin(async move {
                    let prompt = drive_prompt(
                        &connection,
                        &prompt_turn,
                        &prompt_cancellation,
                        prompt,
                        started,
                        claimed,
                    );
                    if Abortable::new(prompt, abort_registration).await.is_err() {
                        prompt_turn.fail(&(diagnostics.connection_ended)());
                    }
                    connection.clear_active_turn(&prompt_turn);
                    let _ = settle.send(());
                }),
            )?;
            *self.active.lock_unpoisoned() = Some(ActiveTask {
                turn: turn_sink,
                task: Some(task),
            });
            self.pending_start = Some(PendingStart { abort, settled });
            dispatch_result
                .await
                .map_err(|_| (diagnostics.connection_ended)())??;
            let _ = claim.send(());
            self.pending_start = None;
            Ok(Box::new(AcpTurnHandle::new(
                request.turn_id().clone(),
                events,
                terminal,
                cancellation,
                Arc::clone(&self.active),
                diagnostics,
            )) as Box<dyn TurnHandle>)
        })
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        &self.cancellation
    }

    fn close(
        mut self: Box<Self>,
        request: SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        let execution_host_id = self.execution_host_id.clone();
        let diagnostics = self.config.turn_config.diagnostics;
        bound_session_cleanup(
            execution_host_id,
            request,
            services,
            Box::pin(async move {
                let mut active = self.active.lock_unpoisoned().take();
                if let Some(mut pending) = self.pending_start.take() {
                    if matches!(pending.settled.try_recv(), Ok(None)) {
                        // Shutdown can interrupt even an abandoned, stalled write.
                        pending.abort.abort();
                        let _ = self.connection.cancel_session().await;
                    }
                } else if let Some(active) = &active
                    && !active.turn.is_finished()
                {
                    active.turn.mark_cancelled();
                    let _ = self
                        .connection
                        .notify("session/cancel", json!({"sessionId": self.provider_id}))
                        .await;
                }
                self.connection.begin_close().await;
                if let Some(task) = active.as_mut().and_then(|active| active.task.take()) {
                    let _ = task.join().await;
                }
                let task_cleanup = match self.pump_task.take() {
                    Some(task) => match task.join().await {
                        Ok(()) => self.connection.cleanup_outcome(),
                        Err(_) => CleanupOutcome::Failed((diagnostics.task_join_failed)()),
                    },
                    None => CleanupOutcome::NotApplicable,
                };
                let resource_cleanup = match self.resource.take() {
                    Some(resource) => match self.services.working_resource() {
                        Some(service) => service.release(resource).await,
                        None => CleanupOutcome::Failed((diagnostics.resource_release_failed)()),
                    },
                    None => CleanupOutcome::NotApplicable,
                };
                let credential_cleanup = match self.credential.take() {
                    Some(credential) => match self.services.credential() {
                        Some(service) => service.release(credential).await,
                        None => CleanupOutcome::Failed(SafeDiagnostic::new(
                            "swallowtail.acp.credential_release_failed",
                            format!(
                                "{} credential service disappeared before lease release",
                                diagnostics.route_name
                            ),
                        )),
                    },
                    None => CleanupOutcome::NotApplicable,
                };
                task_cleanup
                    .merge(resource_cleanup)
                    .merge(credential_cleanup)
            }),
        )
    }
}

async fn drive_prompt(
    connection: &AcpConnection,
    turn: &Arc<dyn AcpTurnSink>,
    cancellation: &TurnCancellation,
    prompt: Value,
    started: oneshot::Sender<Result<(), RuntimeFailure>>,
    claimed: oneshot::Receiver<()>,
) {
    let diagnostics = connection.diagnostics();
    let response = async {
        connection.register_active_turn(Arc::clone(turn)).await?;
        if started.is_canceled() {
            return Err((diagnostics.connection_ended)());
        }
        connection.begin_request("session/prompt", prompt).await
    }
    .await;
    let response = match response {
        Ok(response) => {
            let _ = started.send(Ok(()));
            response
        }
        Err(error) => {
            turn.fail(&error);
            let _ = started.send(Err(error));
            return;
        }
    };
    let result = match select(response, claimed).await {
        Either::Left((result, _)) => result,
        Either::Right((claim, response)) => {
            if claim.is_err() && cancellation.request().await.is_err() {
                let _ = connection.cancel_session().await;
            }
            response.await
        }
    };
    match result {
        Ok(response) => match response.get("stopReason").and_then(Value::as_str) {
            Some(reason) => turn.finish_prompt(reason),
            None => turn.fail(&(diagnostics.malformed)()),
        },
        Err(error) => turn.fail(&error),
    }
}

fn validate_turn(
    request: &TurnRequest,
    policy: TurnValidationPolicy,
    diagnostics: AcpDiagnostics,
) -> Result<(), RuntimeFailure> {
    match policy {
        TurnValidationPolicy::RejectDeadlineAttachmentsStructured => {
            if request.deadline().is_some() {
                return Err((diagnostics.unsupported)("turn deadline"));
            }
            if request.attachments().len() != 0 {
                return Err((diagnostics.unsupported)("turn attachments"));
            }
            if request.structured_output().is_some() {
                return Err((diagnostics.unsupported)("structured output"));
            }
            Ok(())
        }
    }
}

async fn reap_finished(active: &ActiveSlot) -> Result<(), RuntimeFailure> {
    let finished = {
        let mut active = active.lock_unpoisoned();
        if active
            .as_ref()
            .is_some_and(|active| active.turn.is_finished())
        {
            active.take()
        } else {
            None
        }
    };
    if let Some(mut finished) = finished
        && let Some(task) = finished.task.take()
    {
        task.join().await?;
    }
    Ok(())
}
