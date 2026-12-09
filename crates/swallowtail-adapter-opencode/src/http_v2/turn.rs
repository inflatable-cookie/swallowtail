use super::callbacks::V2CallbackHub;
use super::events::{InterruptReason, V2Event, parse_event};
use super::models::ModelRef;
use super::sessions::{Session, session_path};
use super::{
    Attachment, Data, EventSubscription, ReadControl, binding_mismatch, complete_before_deadline,
    delete, malformed, post, subscribe_events,
};
use crate::access::AccessLeases;
use crate::activity::OpenCodeActivityProjection;
use crate::activity::{ActivityEvent, ToolStatus};
use crate::driver::input;
use crate::failure::failure;
use crate::managed::{ControlEndpoint, ManagedSession, PromptBudget, RetryEvidence};
use crate::selection::qualified_plan_binding;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;
use swallowtail_core::{
    CancellationScope, InterfaceVersionBinding, PreflightPlan, ResourceAccess, SafeDiagnostic,
    SessionAccessPolicy, SessionRef, TurnRef,
};
use swallowtail_runtime::{
    ActivityStatus, AttachmentRole, BoxEventStream, BoxFuture, CallbackAbandonment,
    CallbackExchange, CallbackOperationId, CancellationAcknowledgement, CancellationControl,
    CleanupOutcome, Deadline, DeadlineObservation, HostServices, InteractiveSessionHandle,
    JoinedTask, OperationContent, OperationDetachmentAcknowledgement, OperationDetachmentControl,
    OperationDetachmentScope, ProviderManagedRecoveryObservation, ProviderObservation, RequestId,
    RuntimeEvent, RuntimeEventKind, RuntimeEventSender, RuntimeEventStream, RuntimeFailure,
    RuntimeSessionId, RuntimeTurnId, ScopeId, SessionCleanupRequest, SessionResumeBinding,
    TerminalOutcome, TerminalOutcomeSender, TerminalStatus, TokenUsage, TurnHandle, TurnRequest,
    WorkingResourceRef, runtime_event_channel, terminal_outcome_channel,
};
use swallowtail_transport_http::HttpTransport;

const EVENT_CAPACITY: usize = 256;
const INTERRUPT_CLEANUP_BUDGET: Duration = Duration::from_millis(500);
const OPEN_CLEANUP_BUDGET: Duration = Duration::from_millis(1000);

pub(crate) struct V2SessionConfig {
    pub(crate) request_id: RequestId,
    pub(crate) runtime_session_id: RuntimeSessionId,
    pub(crate) plan: PreflightPlan,
    pub(crate) deadline: Option<Deadline>,
    pub(crate) resource: WorkingResourceRef,
    pub(crate) directory: String,
    pub(crate) model: ModelRef,
    pub(crate) image_attachments: bool,
    pub(crate) provider_callbacks: bool,
    pub(crate) active_turn_detachment: bool,
    pub(crate) resume_binding: Option<SessionResumeBinding>,
    pub(crate) private_session_id: Option<String>,
}

impl Attachment {
    pub(crate) async fn open_session(
        &self,
        config: V2SessionConfig,
        services: HostServices,
    ) -> Result<V2SessionHandle, RuntimeFailure> {
        if config.provider_callbacks && config.active_turn_detachment {
            return Err(failure(
                "swallowtail.opencode.v2.detachment_requires_callback_free",
                "OpenCode v2 active-turn detachment requires callback-free posture",
            ));
        }
        if config.resume_binding.is_some() && config.private_session_id.is_some() {
            return Err(failure(
                "swallowtail.opencode.v2.private_session_resume_conflict",
                "OpenCode v2 private session ID cannot be combined with a resume binding",
            ));
        }
        self.check_binding(&config.plan, &services)?;
        let policy = config
            .plan
            .requirements()
            .session_access_policy()
            .cloned()
            .unwrap_or_else(|| SessionAccessPolicy::ambient_harness(ResourceAccess::Read));
        let control = ReadControl {
            cancellation: None,
            deadline: config.deadline,
        };
        control.check(&services)?;
        let open_scope = scope("session", config.request_id.as_str())?;
        let mut access = AccessLeases::acquire(
            &config.plan,
            open_scope.clone(),
            &services,
            Some((&config.resource, &policy)),
        )
        .await?;
        if !self.matches_endpoint(&access.endpoint)
            || access
                .resource
                .as_ref()
                .is_none_or(|lease| lease.scope() != &open_scope)
        {
            let _ = access.release(&services).await;
            return Err(binding_mismatch());
        }
        let endpoint = ControlEndpoint {
            url: access.endpoint.clone(),
            auth: None,
        };
        V2SessionHandle::open_bound(config, services, access, endpoint, None).await
    }
}

impl V2SessionHandle {
    pub(crate) async fn open_bound(
        config: V2SessionConfig,
        services: HostServices,
        mut access: AccessLeases,
        endpoint: ControlEndpoint,
        mut managed: Option<ManagedSession>,
    ) -> Result<Self, RuntimeFailure> {
        let policy = config
            .plan
            .requirements()
            .session_access_policy()
            .cloned()
            .unwrap_or_else(|| SessionAccessPolicy::ambient_harness(ResourceAccess::Read));
        let open_scope = scope("session", config.request_id.as_str())?;
        let control = ReadControl {
            cancellation: None,
            deadline: config.deadline,
        };
        let mut created = Created::Nothing;
        let result = async {
            let read = super::Read {
                endpoint: &endpoint.url,
                auth: endpoint.auth.as_ref(),
                directory: access.directory.as_deref(),
                scope: open_scope.clone(),
                services: &services,
                control,
            };
            let (version, _) = qualified_plan_binding(&config.plan)?;
            read.verify_version(version).await?;
            let directory = read.directory()?.to_owned();
            if directory != config.directory {
                return Err(binding_mismatch());
            }
            let (provider_session_id, resume_binding) = match config.resume_binding {
                Some(binding) => {
                    if !binding.matches_attachment(&config.plan, &config.resource, &policy) {
                        return Err(binding_mismatch());
                    }
                    let session = read.session(binding.provider_session_ref()).await?;
                    if read.active().await?.contains_key(&session.id) {
                        return Err(failure(
                            "swallowtail.opencode.v2.session_active",
                            "OpenCode v2 cannot attach while the provider session is active",
                        ));
                    }
                    check_permissions(&session, config.provider_callbacks)?;
                    (session.id, binding)
                }
                None => {
                    let mut body = json!({
                        "location": { "directory": directory },
                        "model": &config.model,
                        "title": "Swallowtail session",
                        "permissions": permissions(config.provider_callbacks),
                    });
                    if let Some(private_id) = &config.private_session_id {
                        if !is_valid_session_id(private_id) {
                            return Err(malformed());
                        }
                        body["id"] = Value::String(private_id.clone());
                    }
                    let bytes = serde_json::to_vec(&body).map_err(|_| malformed())?;
                    let response = read.execute_raw(post("/api/session", Some(bytes))).await?;
                    if response.status != 200 {
                        return Err(failure(
                            "swallowtail.opencode.v2.session_create_failed",
                            "OpenCode v2 refused session creation",
                        ));
                    }
                    // The server has created a session from here on. Classify it
                    // before any other check, so every later failure applies the
                    // same reclaim rule to it.
                    created = Created::from_body(&response.body, config.private_session_id.as_deref());
                    let Data { data }: Data<Session> =
                        serde_json::from_slice(&response.body).map_err(|_| malformed())?;
                    data.location.check(&directory)?;
                    if !is_valid_session_id(&data.id) {
                        return Err(malformed());
                    }
                    if let Some(expected_private) = &config.private_session_id
                        && &data.id != expected_private
                    {
                        return Err(failure(
                            "swallowtail.opencode.v2.private_session_ownership_mismatch",
                            "OpenCode v2 returned a different session ID than the requested private session",
                        ));
                    }
                    let session_ref = SessionRef::new(data.id.clone()).map_err(|_| malformed())?;
                    let binding = match (config.plan.model_route_id(), config.plan.model_id()) {
                        (Some(route_id), Some(model_id)) => SessionResumeBinding::new(
                            session_ref,
                            config.plan.instance_id().clone(),
                            config.plan.execution_host_id().clone(),
                            route_id.clone(),
                            model_id.clone(),
                            config.resource.clone(),
                            policy.clone(),
                        ),
                        _ => SessionResumeBinding::without_model(
                            session_ref,
                            config.plan.instance_id().clone(),
                            config.plan.execution_host_id().clone(),
                            config.resource.clone(),
                            policy.clone(),
                        ),
                    };
                    (data.id, binding)
                }
            };
            Ok((directory, provider_session_id, resume_binding, version.clone()))
        }
        .await;
        let (directory, provider_session_id, resume_binding, version) = match result {
            Ok(values) => values,
            Err(error) => {
                // Delete before the managed server or the leases go away, so the
                // reclaim still reaches the server that holds the session.
                let cleanup = match created {
                    Created::Nothing | Created::Foreign => CleanupOutcome::NotApplicable,
                    Created::Unaddressable => CleanupOutcome::Failed(SafeDiagnostic::new(
                        "swallowtail.opencode.v2.session_open_unaddressable",
                        "OpenCode v2 created a session without a safe ID to delete",
                    )),
                    Created::Session(session_id) => {
                        delete_created_session(&endpoint, &session_id, open_scope, &services).await
                    }
                };
                if let Some(owner) = managed.as_mut() {
                    let _ = owner.close().await;
                }
                let _ = access.release(&services).await;
                return Err(open_failure(error, &cleanup));
            }
        };
        let active: ActiveSlot = Arc::new(Mutex::new(None));
        let cancellation = Arc::new(V2SessionCancellation {
            active: Arc::clone(&active),
            requested: AtomicBool::new(false),
        });
        Ok(V2SessionHandle {
            request_id: config.request_id,
            runtime_id: config.runtime_session_id,
            resume_binding,
            provider_session_id,
            directory,
            endpoint,
            version,
            services,
            access: Some(access),
            model: config.model,
            active,
            cancellation,
            image_attachments: config.image_attachments,
            provider_callbacks: config.provider_callbacks,
            active_turn_detachment: config.active_turn_detachment,
            managed,
            #[cfg(test)]
            owned_private_session_id: config.private_session_id,
        })
    }
}

/// What a failed open must reclaim on the server.
enum Created {
    /// The create was refused or never answered, so nothing was created.
    Nothing,
    /// The server created this session under an ID that is safe to address.
    Session(String),
    /// The server answered with no usable session ID, so nothing can be addressed.
    Unaddressable,
    /// The server created a session under an ID this open did not request. It may
    /// belong to someone else, so it is refused and never deleted.
    Foreign,
}

impl Created {
    /// Classifies the created session from its raw `data.id`, so the ownership
    /// rule holds whatever the rest of the body does: an ID other than the one
    /// requested is `Foreign` and is never deleted.
    fn from_body(body: &[u8], requested_private: Option<&str>) -> Self {
        let session_id = serde_json::from_slice::<Value>(body)
            .ok()
            .and_then(|value| {
                value
                    .pointer("/data/id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
        match session_id {
            Some(session_id)
                if requested_private.is_some_and(|expected| expected != session_id) =>
            {
                Self::Foreign
            }
            Some(session_id) if is_valid_session_id(&session_id) => Self::Session(session_id),
            _ => Self::Unaddressable,
        }
    }
}

/// Deletes a session this open created. The delete is bounded by its own budget
/// and returns its outcome, so the caller can report it rather than drop it.
async fn delete_created_session(
    endpoint: &ControlEndpoint,
    session_id: &str,
    scope: ScopeId,
    services: &HostServices,
) -> CleanupOutcome {
    let Some(time) = services.time() else {
        return CleanupOutcome::Failed(SafeDiagnostic::new(
            "swallowtail.opencode.v2.session_open_cleanup_time_missing",
            "Bounded OpenCode v2 session cleanup requires a time service",
        ));
    };
    let deadline = Deadline::at(time.now().saturating_add_duration(OPEN_CLEANUP_BUDGET));
    let cancelled = Arc::new(AtomicBool::new(false));
    let response = complete_before_deadline(
        async {
            HttpTransport::new()
                .execute(
                    scope,
                    &endpoint.url,
                    endpoint.request(delete(format!("/api/session/{session_id}"))),
                    services,
                    Arc::clone(&cancelled),
                )
                .await
                .map_err(crate::transport::transport_failure)
        },
        Some(deadline),
        services,
        Arc::clone(&cancelled),
        "swallowtail.opencode.v2.session_open_cleanup_timed_out",
        "OpenCode v2 session cleanup did not finish within its bound",
    )
    .await;
    match response {
        Ok(response) if response.status == 204 => CleanupOutcome::Clean,
        Ok(_) => CleanupOutcome::Failed(SafeDiagnostic::new(
            "swallowtail.opencode.v2.session_open_cleanup_unconfirmed",
            "OpenCode v2 did not confirm deletion of the session its failed open created",
        )),
        Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
    }
}

/// Keeps the open's own failure unless reclaiming its session was not confirmed.
/// Then the caller learns that a session may remain, and which failure caused it.
fn open_failure(error: RuntimeFailure, cleanup: &CleanupOutcome) -> RuntimeFailure {
    match cleanup.diagnostic() {
        None => error,
        Some(diagnostic) => failure(
            "swallowtail.opencode.v2.session_open_cleanup_unconfirmed",
            format!(
                "OpenCode v2 open failed ({}) and the session it created was not confirmed deleted ({})",
                error.diagnostic().code(),
                diagnostic.code()
            ),
        ),
    }
}

fn permissions(callbacks: bool) -> Value {
    json!([
        {"action": "*", "resource": "*", "effect": if callbacks { "ask" } else { "deny" }},
        {"action": "read", "resource": "*", "effect": "allow"},
        {"action": "glob", "resource": "*", "effect": "allow"},
        {"action": "grep", "resource": "*", "effect": "allow"},
        {"action": "question", "resource": "*", "effect": if callbacks { "allow" } else { "deny" }}
    ])
}

fn check_permissions(session: &Session, callbacks: bool) -> Result<(), RuntimeFailure> {
    // Rules are ordered. An empty or missing ruleset leaves the provider's
    // defaults in control, and a different ruleset can override mediation.
    if session.permissions.as_ref() == Some(&permissions(callbacks)) {
        return Ok(());
    }
    Err(failure(
        "swallowtail.opencode.v2.session_permissions_mismatch",
        "OpenCode v2 session permissions do not match the selected callback posture",
    ))
}

struct ActiveTurn {
    task: Option<Box<dyn JoinedTask>>,
    cancellation: Arc<V2TurnCancellation>,
    detachment: Option<Arc<V2TurnDetachment>>,
    terminal: Arc<AtomicBool>,
    attachment: input::SharedAttachment,
}

type ActiveSlot = Arc<Mutex<Option<ActiveTurn>>>;

struct V2SessionCancellation {
    active: ActiveSlot,
    requested: AtomicBool,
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
                .lock()
                .expect("OpenCode v2 active turn lock poisoned")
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

pub(crate) struct V2SessionHandle {
    request_id: RequestId,
    runtime_id: RuntimeSessionId,
    resume_binding: SessionResumeBinding,
    provider_session_id: String,
    directory: String,
    endpoint: ControlEndpoint,
    version: InterfaceVersionBinding,
    services: HostServices,
    access: Option<AccessLeases>,
    model: ModelRef,
    active: ActiveSlot,
    cancellation: Arc<V2SessionCancellation>,
    image_attachments: bool,
    provider_callbacks: bool,
    active_turn_detachment: bool,
    managed: Option<ManagedSession>,
    #[cfg(test)]
    owned_private_session_id: Option<String>,
}

impl V2SessionHandle {
    /// Closes this handle and deletes the operation-private session it created,
    /// confirming HTTP 204 cleanup while leaving the attached server intact.
    #[cfg(test)]
    pub(crate) async fn close_private(mut self) -> Result<CleanupOutcome, RuntimeFailure> {
        let Some(private_id) = self.owned_private_session_id.clone() else {
            let _ = self.stop_active_turn().await;
            if let Some(mut access) = self.access.take() {
                let _ = access.release(&self.services).await;
            }
            return Err(failure(
                "swallowtail.opencode.v2.not_private_session",
                "OpenCode v2 session is not an owned private session",
            ));
        };
        if private_id != self.provider_session_id {
            let _ = self.stop_active_turn().await;
            if let Some(mut access) = self.access.take() {
                let _ = access.release(&self.services).await;
            }
            return Err(failure(
                "swallowtail.opencode.v2.private_session_ownership_mismatch",
                "OpenCode v2 private session ownership did not match the bound session ID",
            ));
        }
        let turn_cleanup = self.stop_active_turn().await;
        let delete_scope = scope("private-cleanup", self.request_id.as_str())?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let response = HttpTransport::new()
            .execute(
                delete_scope,
                &self.endpoint.url,
                self.endpoint
                    .request(delete(format!("/api/session/{private_id}"))),
                &self.services,
                cancelled,
            )
            .await
            .map_err(crate::transport::transport_failure);
        let delete_cleanup = match response {
            Ok(response) if response.status == 204 => CleanupOutcome::Clean,
            Ok(_) => CleanupOutcome::Failed(SafeDiagnostic::new(
                "swallowtail.opencode.v2.private_cleanup_unconfirmed",
                "OpenCode v2 private session deletion did not confirm HTTP 204",
            )),
            Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
        };
        let access_cleanup = match self.access.take() {
            Some(mut access) => access.release(&self.services).await,
            None => CleanupOutcome::NotApplicable,
        };
        Ok(CleanupOutcome::merge(
            CleanupOutcome::merge(turn_cleanup, delete_cleanup),
            access_cleanup,
        ))
    }

    async fn stop_active_turn(&mut self) -> CleanupOutcome {
        let active = self
            .active
            .lock()
            .expect("OpenCode v2 active turn lock poisoned")
            .as_ref()
            .map(|turn| {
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

impl InteractiveSessionHandle for V2SessionHandle {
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

    fn start_turn<'a>(
        &'a mut self,
        request: TurnRequest,
        services: HostServices,
    ) -> BoxFuture<'a, Result<Box<dyn TurnHandle>, RuntimeFailure>> {
        Box::pin(async move {
            services.require_execution_host(self.resume_binding.execution_host_id())?;
            validate_turn(&request, &services, self.image_attachments)?;
            let turn_scope = scope("turn", request.turn_id().as_str())?;
            if self.cancellation.requested.load(Ordering::SeqCst) {
                return Err(failure(
                    "swallowtail.opencode.v2.session_cancelled",
                    "OpenCode v2 session was cancelled",
                ));
            }
            reap_finished(&self.active).await?;
            if self
                .active
                .lock()
                .expect("OpenCode v2 active turn lock poisoned")
                .is_some()
            {
                return Err(failure(
                    "swallowtail.opencode.v2.turn_active",
                    "OpenCode v2 session already has an active turn",
                ));
            }
            let inbox_id = make_inbox_id(request.turn_id());
            let read = super::Read {
                endpoint: &self.endpoint.url,
                auth: self.endpoint.auth.as_ref(),
                directory: Some(&self.directory),
                scope: turn_scope.clone(),
                services: &services,
                control: ReadControl {
                    cancellation: None,
                    deadline: request.deadline(),
                },
            };
            read.verify_version(&self.version).await?;
            let provider_ref = self.resume_binding.provider_session_ref();
            let session = read.session(provider_ref).await?;
            if read.active().await?.contains_key(&session.id) {
                return Err(failure(
                    "swallowtail.opencode.v2.session_active",
                    "OpenCode v2 cannot start a turn on an already active provider session",
                ));
            }
            check_permissions(&session, self.provider_callbacks)?;
            if !session
                .model
                .as_ref()
                .is_some_and(|current| self.model.matches_current(current))
            {
                if self.managed.is_some() {
                    return Err(binding_mismatch());
                }
                let body =
                    serde_json::to_vec(&json!({"model": &self.model})).map_err(|_| malformed())?;
                let switch_path = format!("{}/model", session_path(provider_ref)?);
                let response = read.execute_raw(post(switch_path, Some(body))).await?;
                if response.status != 204 {
                    return Err(failure(
                        "swallowtail.opencode.v2.model_switch_failed",
                        "OpenCode v2 rejected session model switch",
                    ));
                }
            }
            let provider_turn_ref = TurnRef::new(inbox_id.clone()).map_err(|_| malformed())?;
            let (event_sender, event_stream) = runtime_event_channel(EVENT_CAPACITY)?;
            let events_dropped = Arc::new(AtomicBool::new(false));
            let event_stream = ObservedEventStream {
                inner: event_stream,
                dropped: Arc::clone(&events_dropped),
            };
            let (terminal_sender, terminal) = terminal_outcome_channel();
            let terminal_flag = Arc::new(AtomicBool::new(false));
            let (file, attachment) = input::prepare(
                request.attachments().next().cloned(),
                &services,
                turn_scope.clone(),
            )
            .await?;
            let prompt_body =
                encode_prompt_body(&inbox_id, request.content().as_str(), file.as_ref())?;
            let stream_cancelled = Arc::new(AtomicBool::new(false));
            let mut subscription = match subscribe_events(
                turn_scope.clone(),
                &self.endpoint,
                &services,
                Arc::clone(&stream_cancelled),
            ) {
                Ok(subscription) => subscription,
                Err(error) => {
                    let _ = attachment.release().await;
                    return Err(error);
                }
            };
            // Wait for `server.connected` before enqueuing the prompt so the
            // volatile `/api/event` stream is live before execution starts.
            if let Err(error) = wait_for_sse_connected(
                &mut subscription,
                &self.provider_session_id,
                request.deadline(),
                &services,
                &stream_cancelled,
            )
            .await
            {
                stream_cancelled.store(true, Ordering::SeqCst);
                let _ = subscription.close().await;
                let _ = attachment.release().await;
                return Err(error);
            }
            if let Err(error) = event_sender.send(RuntimeEvent::new(1, RuntimeEventKind::Started)) {
                stream_cancelled.store(true, Ordering::SeqCst);
                let _ = subscription.close().await;
                let _ = attachment.release().await;
                return Err(error);
            }
            let (callback_hub, callback_exchange) = if self.provider_callbacks {
                let (hub, exchange) = V2CallbackHub::new(
                    turn_scope.clone(),
                    self.provider_session_id.clone(),
                    self.endpoint.clone(),
                    services.clone(),
                );
                (Some(hub), Some(exchange))
            } else {
                (None, None)
            };
            let detachment_stream = Arc::clone(&stream_cancelled);
            let budget = self
                .managed
                .as_ref()
                .map(|owner| owner.new_budget(request.deadline()));
            let cancellation = Arc::new(V2TurnCancellation {
                scope: turn_scope.clone(),
                session_id: self.provider_session_id.clone(),
                endpoint: self.endpoint.clone(),
                services: services.clone(),
                stream_cancelled: Arc::clone(&stream_cancelled),
                requested: AtomicBool::new(false),
                callbacks: callback_hub.clone(),
                budget: budget.clone(),
            });
            let detachment = self.active_turn_detachment.then(|| {
                Arc::new(V2TurnDetachment {
                    stream_cancelled: detachment_stream,
                    terminal: Arc::clone(&terminal_flag),
                    cancellation: Arc::clone(&cancellation),
                    requested: AtomicBool::new(false),
                })
            });
            let task_service = services.task().cloned().expect("validated task service");
            let deadline = request.deadline();
            let turn_id = request.turn_id().clone();
            let callback_operation = CallbackOperationId::Turn(turn_id.clone());
            let subscription_slot = Arc::new(Mutex::new(Some(subscription)));
            let pump_subscription_slot = Arc::clone(&subscription_slot);
            let pump_cancellation = Arc::clone(&cancellation);
            let pump_detachment = detachment.clone();
            let pump_terminal = Arc::clone(&terminal_flag);
            let pump_services = services.clone();
            let pump_callback_hub = callback_hub.clone();
            let pump_turn_id = turn_id.clone();
            let pump_inbox_id = inbox_id.clone();
            let pump_directory = self.directory.clone();
            let task = match task_service.spawn(
                turn_scope.clone(),
                Box::pin(async move {
                    let Some(subscription) = pump_subscription_slot
                        .lock()
                        .expect("OpenCode v2 subscription slot lock poisoned")
                        .take()
                    else {
                        return;
                    };
                    pump_turn(V2TurnPump {
                        turn_id: pump_turn_id,
                        inbox_id: pump_inbox_id,
                        directory: pump_directory,
                        subscription,
                        deadline,
                        services: pump_services,
                        cancellation: pump_cancellation,
                        detachment: pump_detachment,
                        events: event_sender,
                        events_dropped,
                        terminal: terminal_sender,
                        terminal_flag: pump_terminal,
                        callback_hub: pump_callback_hub,
                        callback_operation,
                    })
                    .await;
                }),
            ) {
                Ok(task) => task,
                Err(error) => {
                    stream_cancelled.store(true, Ordering::SeqCst);
                    let unspawned = subscription_slot
                        .lock()
                        .expect("OpenCode v2 subscription slot lock poisoned")
                        .take();
                    if let Some(subscription) = unspawned {
                        let _ = subscription.close().await;
                    }
                    if let Some(callbacks) = callback_hub {
                        callbacks.abandon(CallbackAbandonment::Closed);
                    }
                    let _ = attachment.release().await;
                    return Err(error);
                }
            };
            let prompt_path = format!("/api/session/{}/prompt", self.provider_session_id);
            if let (Some(owner), Some(budget)) = (&self.managed, budget) {
                owner.arm(budget);
            }
            let prompt_cancelled = Arc::new(AtomicBool::new(false));
            let prompt_req_cancelled = Arc::clone(&prompt_cancelled);
            let prompt_response = complete_before_deadline(
                async {
                    HttpTransport::new()
                        .execute(
                            turn_scope.clone(),
                            &self.endpoint.url,
                            self.endpoint.request(post(prompt_path, Some(prompt_body))),
                            &services,
                            prompt_req_cancelled,
                        )
                        .await
                        .map_err(crate::transport::transport_failure)
                },
                deadline,
                &services,
                prompt_cancelled,
                "swallowtail.opencode.v2.prompt_timed_out",
                "OpenCode v2 prompt submission timed out",
            )
            .await;
            let prompt_result = match prompt_response {
                Ok(response) => {
                    verify_prompt_response(&response, &inbox_id, &self.provider_session_id)
                }
                Err(error) => Err(error),
            };
            let mut task = Some(task);
            let start_result = prompt_result.and_then(|()| {
                let mut active = self
                    .active
                    .lock()
                    .expect("OpenCode v2 active turn lock poisoned");
                if self.cancellation.requested.load(Ordering::SeqCst) {
                    return Err(failure(
                        "swallowtail.opencode.v2.session_cancelled",
                        "OpenCode v2 session was cancelled",
                    ));
                }
                *active = Some(ActiveTurn {
                    task: task.take(),
                    cancellation: Arc::clone(&cancellation),
                    detachment: detachment.clone(),
                    terminal: Arc::clone(&terminal_flag),
                    attachment: attachment.clone(),
                });
                Ok(())
            });
            if let Err(error) = start_result {
                let _ = cancellation.request_bounded().await;
                if let Some(task) = task {
                    let _ = task.join().await;
                }
                let _ = attachment.release().await;
                return Err(error);
            }
            let handle: Box<dyn TurnHandle> = Box::new(V2TurnHandle {
                runtime_id: turn_id,
                provider_turn_ref,
                events: Some(Box::pin(event_stream)),
                terminal: Some(Box::pin(terminal)),
                cancellation,
                detachment,
                terminal_flag,
                active: Arc::clone(&self.active),
                callbacks: callback_exchange,
                attachment,
            });
            Ok(handle)
        })
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        self.cancellation.as_ref()
    }

    fn close(
        mut self: Box<Self>,
        request: SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        let owned = self.managed.is_some();
        let host = self.resume_binding.execution_host_id().clone();
        let cleanup = Box::pin(async move {
            let turn_cleanup = self.stop_active_turn().await;
            let owned_cleanup = match self.managed.take() {
                Some(mut owner) => cleanup_from_result(owner.close().await),
                None => CleanupOutcome::NotApplicable,
            };
            let access_cleanup = match self.access.take() {
                Some(mut access) => access.release(&self.services).await,
                None => CleanupOutcome::NotApplicable,
            };
            CleanupOutcome::merge(
                CleanupOutcome::merge(turn_cleanup, owned_cleanup),
                access_cleanup,
            )
        });
        if owned {
            swallowtail_runtime::bound_session_cleanup(host, request, services, cleanup)
        } else {
            cleanup
        }
    }
}

struct V2TurnHandle {
    runtime_id: RuntimeTurnId,
    provider_turn_ref: TurnRef,
    events: Option<BoxEventStream>,
    terminal: Option<BoxFuture<'static, TerminalOutcome>>,
    cancellation: Arc<V2TurnCancellation>,
    detachment: Option<Arc<V2TurnDetachment>>,
    terminal_flag: Arc<AtomicBool>,
    active: ActiveSlot,
    callbacks: Option<CallbackExchange>,
    attachment: input::SharedAttachment,
}

impl TurnHandle for V2TurnHandle {
    fn turn_id(&self) -> &RuntimeTurnId {
        &self.runtime_id
    }

    fn provider_turn_ref(&self) -> Option<&TurnRef> {
        Some(&self.provider_turn_ref)
    }

    fn take_events(&mut self) -> Option<BoxEventStream> {
        self.events.take()
    }

    fn take_callbacks(&mut self) -> Option<CallbackExchange> {
        self.callbacks.take()
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        self.cancellation.as_ref()
    }

    fn detachment(&self) -> Option<&dyn OperationDetachmentControl> {
        self.detachment
            .as_deref()
            .map(|control| control as &dyn OperationDetachmentControl)
    }

    fn take_terminal_outcome(&mut self) -> Option<BoxFuture<'static, TerminalOutcome>> {
        self.terminal.take()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, CleanupOutcome> {
        Box::pin(async move {
            let cancellation = if !self.terminal_flag.load(Ordering::SeqCst)
                && !self
                    .detachment
                    .as_ref()
                    .is_some_and(|detachment| detachment.is_requested())
            {
                cancellation_cleanup(self.cancellation.request_bounded().await)
            } else {
                CleanupOutcome::NotApplicable
            };
            let active = join_active(&self.active).await;
            CleanupOutcome::merge(
                CleanupOutcome::merge(cancellation, active),
                self.attachment.release().await,
            )
        })
    }
}

struct V2TurnCancellation {
    scope: ScopeId,
    session_id: String,
    endpoint: ControlEndpoint,
    services: HostServices,
    stream_cancelled: Arc<AtomicBool>,
    requested: AtomicBool,
    callbacks: Option<V2CallbackHub>,
    budget: Option<Arc<PromptBudget>>,
}

impl V2TurnCancellation {
    fn is_requested(&self) -> bool {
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

    async fn request_bounded(&self) -> Result<CancellationAcknowledgement, RuntimeFailure> {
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

struct V2TurnDetachment {
    stream_cancelled: Arc<AtomicBool>,
    terminal: Arc<AtomicBool>,
    cancellation: Arc<V2TurnCancellation>,
    requested: AtomicBool,
}

impl V2TurnDetachment {
    fn is_requested(&self) -> bool {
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

struct ObservedEventStream {
    inner: RuntimeEventStream,
    dropped: Arc<AtomicBool>,
}

impl futures_core::Stream for ObservedEventStream {
    type Item = Result<RuntimeEvent, RuntimeFailure>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> Poll<Option<Self::Item>> {
        std::pin::Pin::new(&mut self.inner).poll_next(context)
    }
}

impl Drop for ObservedEventStream {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

struct V2TurnPump {
    turn_id: RuntimeTurnId,
    inbox_id: String,
    directory: String,
    subscription: EventSubscription,
    deadline: Option<Deadline>,
    services: HostServices,
    cancellation: Arc<V2TurnCancellation>,
    detachment: Option<Arc<V2TurnDetachment>>,
    events: RuntimeEventSender,
    events_dropped: Arc<AtomicBool>,
    terminal: TerminalOutcomeSender,
    terminal_flag: Arc<AtomicBool>,
    callback_hub: Option<V2CallbackHub>,
    callback_operation: CallbackOperationId,
}

enum TurnSignal {
    Deadline,
    Closed,
    Failure(RuntimeFailure),
    Data(Vec<u8>),
}

async fn wait_for_sse_connected(
    subscription: &mut EventSubscription,
    session_id: &str,
    deadline: Option<Deadline>,
    services: &HostServices,
    stream_cancelled: &Arc<AtomicBool>,
) -> Result<(), RuntimeFailure> {
    let mut deadline_wait =
        deadline.and_then(|deadline| services.time().map(|time| time.wait_until(deadline)));
    loop {
        match next_signal(subscription, &mut deadline_wait).await {
            TurnSignal::Deadline => {
                stream_cancelled.store(true, Ordering::SeqCst);
                return Err(failure(
                    "swallowtail.opencode.v2.sse_connect_timed_out",
                    "OpenCode v2 SSE stream did not connect before deadline",
                ));
            }
            TurnSignal::Closed => {
                return Err(failure(
                    "swallowtail.opencode.v2.sse_disconnected",
                    "OpenCode v2 SSE stream closed before server.connected",
                ));
            }
            TurnSignal::Failure(error) => return Err(error),
            TurnSignal::Data(data) => match parse_event(&data, session_id)? {
                V2Event::Connected => return Ok(()),
                V2Event::Foreign | V2Event::Ignored | V2Event::Unknown(_) => {}
                _ => {}
            },
        }
    }
}

async fn next_signal(
    subscription: &mut EventSubscription,
    deadline: &mut Option<BoxFuture<'static, DeadlineObservation>>,
) -> TurnSignal {
    std::future::poll_fn(|context| {
        if let Some(wait) = deadline.as_mut()
            && wait.as_mut().poll(context).is_ready()
        {
            return Poll::Ready(TurnSignal::Deadline);
        }
        match subscription.poll_next(context) {
            Poll::Ready(Some(Ok(data))) => Poll::Ready(TurnSignal::Data(data)),
            Poll::Ready(Some(Err(error))) => Poll::Ready(TurnSignal::Failure(error)),
            Poll::Ready(None) => Poll::Ready(TurnSignal::Closed),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

async fn pump_turn(pump: V2TurnPump) {
    let V2TurnPump {
        turn_id,
        inbox_id,
        directory,
        mut subscription,
        deadline,
        services,
        cancellation,
        detachment,
        events,
        events_dropped,
        terminal,
        terminal_flag,
        callback_hub,
        callback_operation,
    } = pump;
    let mut deadline_wait =
        deadline.and_then(|deadline| services.time().map(|time| time.wait_until(deadline)));
    let mut sequence = 2_u64;
    let mut delivered = false;
    let mut output: Option<OperationContent> = None;
    let mut usage: Option<TokenUsage> = None;
    let mut usage_step_ids = BTreeSet::new();
    let mut tool_names: BTreeMap<String, String> = BTreeMap::new();
    let mut activity = OpenCodeActivityProjection::new(turn_id);
    let mut retry_evidence = RetryEvidence::default();

    let status = loop {
        let signal = next_signal(&mut subscription, &mut deadline_wait).await;
        if let TurnSignal::Data(data) = &signal
            && let Some(budget) = &cancellation.budget
        {
            let evidence =
                retry_evidence.observe(data, &cancellation.session_id, &inbox_id, budget);
            let projected = match evidence {
                Ok(Some(observation)) => {
                    let event = RuntimeEventKind::ProviderObservation(
                        ProviderObservation::ManagedRecovery(observation),
                    );
                    match events.send(RuntimeEvent::new(sequence, event)) {
                        Ok(()) => {
                            sequence += 1;
                            continue;
                        }
                        Err(error) => Err(error),
                    }
                }
                Ok(None) => Ok(()),
                Err(error) => Err(error),
            };
            if let Err(error) = projected {
                let abort = cancellation.request_bounded().await;
                break (
                    TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                    cleanup_from_result(abort.map(|_| ())),
                );
            }
        }
        match signal {
            TurnSignal::Deadline => {
                let abort = cancellation.request_bounded().await;
                break (
                    TerminalStatus::TimedOut,
                    cleanup_from_result(abort.map(|_| ())),
                );
            }
            TurnSignal::Closed => {
                if cancellation.is_requested() {
                    break (TerminalStatus::Cancelled, CleanupOutcome::Clean);
                }
                if detachment
                    .as_ref()
                    .is_some_and(|detachment| detachment.is_requested())
                {
                    break (TerminalStatus::Detached, CleanupOutcome::Clean);
                }
                break (
                    TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                        "swallowtail.opencode.v2.sse_disconnected",
                        "OpenCode v2 SSE stream disconnected before terminal state",
                    )),
                    CleanupOutcome::Clean,
                );
            }
            TurnSignal::Failure(error) => {
                if cancellation.is_requested() {
                    break (TerminalStatus::Cancelled, CleanupOutcome::Clean);
                }
                if detachment
                    .as_ref()
                    .is_some_and(|detachment| detachment.is_requested())
                {
                    break (TerminalStatus::Detached, CleanupOutcome::Clean);
                }
                break (
                    TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                    CleanupOutcome::Clean,
                );
            }
            TurnSignal::Data(data) => match parse_event(&data, &cancellation.session_id) {
                Ok(V2Event::Connected | V2Event::Foreign | V2Event::Ignored) => {}
                Ok(V2Event::Unknown(name)) => {
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::Unknown(name),
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::SessionUsageUpdated) => {
                    // Session-cumulative usage must never be imported into turn usage.
                }
                Ok(V2Event::SessionDeleted) => {
                    break (
                        TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                            "swallowtail.opencode.v2.session_deleted",
                            "OpenCode v2 session was deleted while a turn was active",
                        )),
                        CleanupOutcome::Clean,
                    );
                }
                Ok(V2Event::SessionMoved {
                    directory: observed_dir,
                }) => {
                    if observed_dir != directory {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                                "swallowtail.opencode.v2.binding_mismatch",
                                "OpenCode v2 session moved outside its bound working resource",
                            )),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::InboxDelivered {
                    inbox_id: observed_id,
                }) => {
                    if observed_id == inbox_id {
                        delivered = true;
                    }
                }
                Ok(V2Event::InboxCancelled {
                    inbox_id: observed_id,
                }) => {
                    if observed_id == inbox_id {
                        if cancellation.is_requested() {
                            break (TerminalStatus::Cancelled, CleanupOutcome::Clean);
                        }
                        break (
                            TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                                "swallowtail.opencode.v2.inbox_cancelled",
                                "OpenCode v2 cancelled the queued turn before execution",
                            )),
                            CleanupOutcome::Clean,
                        );
                    }
                }
                Ok(_) if !delivered => {
                    // Ignore events belonging to an earlier execution window on the same session.
                }
                Ok(V2Event::ExecutionStarted) => {
                    if let Err(error) =
                        events.send(RuntimeEvent::new(sequence, RuntimeEventKind::Progress))
                    {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                    sequence += 1;
                }
                Ok(V2Event::TextDelta {
                    assistant_message_id,
                    ordinal,
                    delta,
                }) => {
                    let part_id = format!("{assistant_message_id}:text:{ordinal}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::Output { part_id },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                    if let Ok(content) = OperationContent::new(delta) {
                        if let Err(error) = events.send(RuntimeEvent::with_content(
                            sequence,
                            RuntimeEventKind::OutputDelta,
                            content,
                        )) {
                            let abort = cancellation.request_bounded().await;
                            break (
                                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                cleanup_from_result(abort.map(|_| ())),
                            );
                        }
                        sequence += 1;
                    }
                }
                Ok(V2Event::TextEnded {
                    assistant_message_id,
                    ordinal,
                    text,
                }) => {
                    let part_id = format!("{assistant_message_id}:text:{ordinal}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::Output { part_id },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                    if let Ok(content) = OperationContent::new(text) {
                        output = Some(content.clone());
                        if let Err(error) = events.send(RuntimeEvent::with_content(
                            sequence,
                            RuntimeEventKind::OutputAvailable,
                            content,
                        )) {
                            let abort = cancellation.request_bounded().await;
                            break (
                                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                cleanup_from_result(abort.map(|_| ())),
                            );
                        }
                        sequence += 1;
                    }
                }
                Ok(V2Event::ReasoningDelta {
                    assistant_message_id,
                    ordinal,
                    delta,
                }) => {
                    let part_id = format!("{assistant_message_id}:reasoning:{ordinal}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::ReasoningSnapshot {
                            part_id,
                            text: delta.clone(),
                        },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                    if let Ok(content) = OperationContent::new(delta) {
                        if let Err(error) = events.send(RuntimeEvent::with_content(
                            sequence,
                            RuntimeEventKind::ReasoningProgress,
                            content,
                        )) {
                            let abort = cancellation.request_bounded().await;
                            break (
                                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                cleanup_from_result(abort.map(|_| ())),
                            );
                        }
                        sequence += 1;
                    }
                }
                Ok(V2Event::ReasoningEnded {
                    assistant_message_id,
                    ordinal,
                    text,
                }) => {
                    let part_id = format!("{assistant_message_id}:reasoning:{ordinal}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::ReasoningSnapshot {
                            part_id,
                            text: text.clone(),
                        },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                    if let Ok(content) = OperationContent::new(text) {
                        if let Err(error) = events.send(RuntimeEvent::with_content(
                            sequence,
                            RuntimeEventKind::ReasoningProgress,
                            content,
                        )) {
                            let abort = cancellation.request_bounded().await;
                            break (
                                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                cleanup_from_result(abort.map(|_| ())),
                            );
                        }
                        sequence += 1;
                    }
                }
                Ok(V2Event::ToolStarted {
                    assistant_message_id,
                    id,
                    name,
                }) => {
                    tool_names.insert(id.clone(), name.clone());
                    let part_id = format!("{assistant_message_id}:tool:{id}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::ToolState {
                            part_id,
                            call_id: id,
                            name,
                            status: ToolStatus::Pending,
                        },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::ToolCalled {
                    assistant_message_id,
                    id,
                }) => {
                    let name = tool_names
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| "tool".to_owned());
                    let part_id = format!("{assistant_message_id}:tool:{id}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::ToolState {
                            part_id,
                            call_id: id,
                            name,
                            status: ToolStatus::Running,
                        },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::ToolCompleted {
                    assistant_message_id,
                    id,
                }) => {
                    let name = tool_names
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| "tool".to_owned());
                    let part_id = format!("{assistant_message_id}:tool:{id}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::ToolState {
                            part_id,
                            call_id: id,
                            name,
                            status: ToolStatus::Completed,
                        },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::ToolFailed {
                    assistant_message_id,
                    id,
                }) => {
                    let name = tool_names
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| "tool".to_owned());
                    let part_id = format!("{assistant_message_id}:tool:{id}");
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::ToolState {
                            part_id,
                            call_id: id,
                            name,
                            status: ToolStatus::Failed,
                        },
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::StepEnded {
                    assistant_message_id,
                    usage: observed,
                }) => {
                    if let Err(diagnostic) = accumulate_usage(
                        &mut usage,
                        &mut usage_step_ids,
                        assistant_message_id.clone(),
                        observed,
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(diagnostic),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                    if let Err(error) = project_activity(
                        &mut activity,
                        &events,
                        &mut sequence,
                        &ActivityEvent::StepFinished(assistant_message_id),
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::StepFailed {
                    assistant_message_id,
                    usage: Some(observed),
                }) => {
                    if let Err(diagnostic) = accumulate_usage(
                        &mut usage,
                        &mut usage_step_ids,
                        assistant_message_id,
                        observed,
                    ) {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(diagnostic),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    }
                }
                Ok(V2Event::StepFailed { usage: None, .. }) => {}
                Ok(V2Event::PermissionAsked(permission)) => {
                    let Some(callbacks) = &callback_hub else {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                                "swallowtail.opencode.v2.provider_request_rejected",
                                "OpenCode v2 requested unsupported permission interaction",
                            )),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    };
                    match callbacks.enqueue_permission(
                        callback_operation.clone(),
                        sequence,
                        deadline,
                        permission,
                    ) {
                        Ok(callback_id) => {
                            if let Err(error) = events.send(RuntimeEvent::new(
                                sequence,
                                RuntimeEventKind::CallbackRequested(callback_id),
                            )) {
                                let abort = cancellation.request_bounded().await;
                                break (
                                    TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                    cleanup_from_result(abort.map(|_| ())),
                                );
                            }
                            sequence += 1;
                        }
                        Err(error) => {
                            let abort = cancellation.request_bounded().await;
                            break (
                                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                cleanup_from_result(abort.map(|_| ())),
                            );
                        }
                    }
                }
                Ok(V2Event::FormCreated(form)) => {
                    let Some(callbacks) = &callback_hub else {
                        let abort = cancellation.request_bounded().await;
                        break (
                            TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                                "swallowtail.opencode.v2.provider_request_rejected",
                                "OpenCode v2 requested unsupported form interaction",
                            )),
                            cleanup_from_result(abort.map(|_| ())),
                        );
                    };
                    match callbacks.enqueue_form(
                        callback_operation.clone(),
                        sequence,
                        deadline,
                        form,
                    ) {
                        Ok(callback_id) => {
                            if let Err(error) = events.send(RuntimeEvent::new(
                                sequence,
                                RuntimeEventKind::CallbackRequested(callback_id),
                            )) {
                                let abort = cancellation.request_bounded().await;
                                break (
                                    TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                    cleanup_from_result(abort.map(|_| ())),
                                );
                            }
                            sequence += 1;
                        }
                        Err(error) => {
                            let abort = cancellation.request_bounded().await;
                            break (
                                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                cleanup_from_result(abort.map(|_| ())),
                            );
                        }
                    }
                }
                Ok(V2Event::PermissionReplied { request_id }) => {
                    if let Some(callbacks) = &callback_hub {
                        callbacks.expire_provider_request(&request_id);
                    }
                }
                Ok(V2Event::FormReplied { form_id } | V2Event::FormCancelled { form_id }) => {
                    if let Some(callbacks) = &callback_hub {
                        callbacks.expire_provider_request(&form_id);
                    }
                }
                Ok(V2Event::ExecutionSucceeded) => {
                    if cancellation
                        .budget
                        .as_ref()
                        .is_some_and(|budget| budget.exhausted())
                    {
                        break (
                            TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                                "swallowtail.opencode.managed.settlement_invalid",
                                "OpenCode reported success after the gateway rejected a provider request",
                            )),
                            CleanupOutcome::Clean,
                        );
                    }
                    if usage.is_some() {
                        break (TerminalStatus::Completed, CleanupOutcome::Clean);
                    }
                    break (
                        TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                            "swallowtail.opencode.v2.usage_missing",
                            "OpenCode v2 completed without per-step token usage",
                        )),
                        CleanupOutcome::Clean,
                    );
                }
                Ok(V2Event::ExecutionFailed) => {
                    if let Some(budget) = &cancellation.budget
                        && budget.exhausted()
                    {
                        let event = RuntimeEventKind::ProviderObservation(
                            ProviderObservation::ManagedRecovery(
                                ProviderManagedRecoveryObservation::BudgetExhausted {
                                    maximum_requests: budget.maximum(),
                                },
                            ),
                        );
                        if let Err(error) = events.send(RuntimeEvent::new(sequence, event)) {
                            break (
                                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                                CleanupOutcome::Clean,
                            );
                        }
                        sequence += 1;
                        break (
                            TerminalStatus::ProviderFailed(SafeDiagnostic::new(
                                "swallowtail.opencode.managed.budget_exhausted",
                                "OpenCode model gateway refused a request beyond the prompt budget",
                            )),
                            CleanupOutcome::Clean,
                        );
                    }
                    break (
                        TerminalStatus::ProviderFailed(SafeDiagnostic::new(
                            "swallowtail.opencode.v2.provider_failed",
                            "OpenCode v2 reported a provider failure",
                        )),
                        CleanupOutcome::Clean,
                    );
                }
                Ok(V2Event::ExecutionInterrupted { reason }) => {
                    if reason == InterruptReason::User || cancellation.is_requested() {
                        break (TerminalStatus::Cancelled, CleanupOutcome::Clean);
                    }
                    break (
                        TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                            "swallowtail.opencode.v2.execution_interrupted",
                            "OpenCode v2 execution was interrupted before settlement",
                        )),
                        CleanupOutcome::Clean,
                    );
                }
                Err(error) => {
                    let abort = cancellation.request_bounded().await;
                    break (
                        TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                        cleanup_from_result(abort.map(|_| ())),
                    );
                }
            },
        }
    };

    if let Some(budget) = &cancellation.budget {
        budget.close();
        budget.join().await;
    }
    let stream_cleanup = cleanup_from_result(subscription.close().await);
    let callback_cleanup = match &callback_hub {
        Some(callbacks) => {
            let reason = match &status.0 {
                TerminalStatus::TimedOut => CallbackAbandonment::TimedOut,
                TerminalStatus::Cancelled => CallbackAbandonment::TurnCancelled,
                _ => CallbackAbandonment::TurnTerminated,
            };
            callbacks.abandon_and_join(reason, &services).await
        }
        None => CleanupOutcome::NotApplicable,
    };
    let cleanup = CleanupOutcome::merge(
        CleanupOutcome::merge(status.1, stream_cleanup),
        callback_cleanup,
    );
    let final_status = finalize_turn_events(
        &mut activity,
        &events,
        &events_dropped,
        sequence,
        status.0,
        usage,
    );
    events.mark_terminal();
    let mut outcome = TerminalOutcome::new(final_status, cleanup);
    if let Some(output) = output {
        outcome = outcome.with_output(output);
    }
    terminal_flag.store(true, Ordering::SeqCst);
    let _ = terminal.complete(outcome);
}

fn accumulate_usage(
    usage: &mut Option<TokenUsage>,
    seen_steps: &mut BTreeSet<String>,
    step_id: String,
    observed: TokenUsage,
) -> Result<(), SafeDiagnostic> {
    if !seen_steps.insert(step_id) {
        return Err(SafeDiagnostic::new(
            "swallowtail.opencode.v2.usage_duplicate",
            "OpenCode v2 repeated one step token-usage record",
        ));
    }
    *usage = match *usage {
        Some(current) => Some(current.checked_add_disjoint(observed).ok_or_else(|| {
            SafeDiagnostic::new(
                "swallowtail.opencode.v2.usage_overflow",
                "OpenCode v2 token usage exceeded the supported range",
            )
        })?),
        None => Some(observed),
    };
    Ok(())
}

fn project_activity(
    activity: &mut OpenCodeActivityProjection,
    events: &RuntimeEventSender,
    sequence: &mut u64,
    event: &ActivityEvent,
) -> Result<(), RuntimeFailure> {
    for observation in activity.project(event)? {
        events.send(RuntimeEvent::new(
            *sequence,
            RuntimeEventKind::Activity(observation),
        ))?;
        *sequence += 1;
    }
    Ok(())
}

fn finalize_turn_events(
    activity: &mut OpenCodeActivityProjection,
    events: &RuntimeEventSender,
    events_dropped: &AtomicBool,
    mut sequence: u64,
    mut status: TerminalStatus,
    usage: Option<TokenUsage>,
) -> TerminalStatus {
    let activity_status = match &status {
        TerminalStatus::Detached => None,
        TerminalStatus::Completed => Some(ActivityStatus::Completed),
        TerminalStatus::Cancelled | TerminalStatus::TimedOut => Some(ActivityStatus::Cancelled),
        TerminalStatus::ProviderRequestObserved(_)
        | TerminalStatus::ProviderFailed(_)
        | TerminalStatus::HostFailed(_)
        | TerminalStatus::RuntimeFailed(_) => Some(ActivityStatus::Failed),
    };
    if let Some(activity_status) = activity_status {
        match activity.complete(activity_status) {
            Ok(observations) => {
                for observation in observations {
                    if let Err(error) = events.send(RuntimeEvent::new(
                        sequence,
                        RuntimeEventKind::Activity(observation),
                    )) {
                        if !events_dropped.load(Ordering::SeqCst) {
                            status = TerminalStatus::RuntimeFailed(error.diagnostic().clone());
                        }
                        break;
                    }
                    sequence += 1;
                }
            }
            Err(error) => {
                if matches!(status, TerminalStatus::Completed) {
                    status = TerminalStatus::RuntimeFailed(error.diagnostic().clone());
                }
            }
        }
    }
    if let Some(usage) = usage
        && let Err(error) = events.send(RuntimeEvent::new(
            sequence,
            RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(usage)),
        ))
        && !events_dropped.load(Ordering::SeqCst)
    {
        status = TerminalStatus::RuntimeFailed(error.diagnostic().clone());
    }
    status
}

fn encode_prompt_body(
    inbox_id: &str,
    text: &str,
    file: Option<&input::FilePart>,
) -> Result<Vec<u8>, RuntimeFailure> {
    let mut body = json!({
        "id": inbox_id,
        "text": text,
    });
    if let Some(file) = file {
        body["files"] = json!([{
            "uri": file.data_url,
            "source": { "type": "inline" },
            "name": file.filename,
        }]);
    }
    serde_json::to_vec(&body).map_err(|_| malformed())
}

fn verify_prompt_response(
    response: &swallowtail_transport_http::HttpResponse,
    expected_inbox_id: &str,
    expected_session_id: &str,
) -> Result<(), RuntimeFailure> {
    if response.status != 200 {
        return Err(failure(
            "swallowtail.opencode.v2.prompt_failed",
            "OpenCode v2 rejected the prompt request",
        ));
    }
    #[derive(Deserialize)]
    struct InboxUser {
        id: String,
        #[serde(rename = "sessionID")]
        session_id: String,
        #[serde(rename = "type")]
        kind: String,
    }
    let Data { data }: Data<InboxUser> =
        serde_json::from_slice(&response.body).map_err(|_| malformed())?;
    if data.id != expected_inbox_id || data.session_id != expected_session_id || data.kind != "user"
    {
        return Err(binding_mismatch());
    }
    Ok(())
}

fn validate_turn(
    request: &TurnRequest,
    services: &HostServices,
    image_attachments: bool,
) -> Result<(), RuntimeFailure> {
    if services.task().is_none() {
        return Err(failure(
            "swallowtail.opencode.v2.task_service_missing",
            "OpenCode v2 interactive turns require a task service",
        ));
    }
    if services.blocking_work().is_none() {
        return Err(failure(
            "swallowtail.opencode.v2.blocking_service_missing",
            "OpenCode v2 interactive turns require a blocking-work service",
        ));
    }
    if request.deadline().is_some() && services.time().is_none() {
        return Err(failure(
            "swallowtail.opencode.v2.time_service_missing",
            "OpenCode v2 turn deadline requires a time service",
        ));
    }
    let attachments: Vec<_> = request.attachments().collect();
    if attachments.is_empty() {
        return Ok(());
    }
    if !image_attachments || attachments.len() > 1 {
        return Err(failure(
            "swallowtail.opencode.v2.attachment_unsupported",
            "OpenCode v2 accepts at most one approved PNG input attachment when enabled",
        ));
    }
    let attachment = attachments[0];
    if attachment.role() != AttachmentRole::Input || attachment.media_type() != "image/png" {
        return Err(failure(
            "swallowtail.opencode.v2.attachment_unsupported",
            "OpenCode v2 only accepts image/png input attachments",
        ));
    }
    Ok(())
}

fn make_inbox_id(turn_id: &RuntimeTurnId) -> String {
    let raw = turn_id.as_str();
    // Keep admissible caller identities exact. Hash names that the wire
    // cannot faithfully carry so different raw IDs cannot alias via sanitization.
    if raw.len() <= 240
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        format!("msg_{raw}")
    } else {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        use sha2::{Digest, Sha256};
        format!("msg_~{}", URL_SAFE_NO_PAD.encode(Sha256::digest(raw)))
    }
}

fn is_valid_session_id(id: &str) -> bool {
    id.starts_with("ses")
        && id.len() <= 256
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~'))
}

fn scope(operation: &str, id: &str) -> Result<ScopeId, RuntimeFailure> {
    ScopeId::new(format!("opencode-v2.{operation}.{id}")).map_err(|_| binding_mismatch())
}

fn cleanup_from_result(result: Result<(), RuntimeFailure>) -> CleanupOutcome {
    match result {
        Ok(()) => CleanupOutcome::Clean,
        Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
    }
}

fn cancellation_cleanup(
    result: Result<CancellationAcknowledgement, RuntimeFailure>,
) -> CleanupOutcome {
    match result {
        Ok(_) => CleanupOutcome::NotApplicable,
        Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
    }
}

async fn reap_finished(active: &ActiveSlot) -> Result<(), RuntimeFailure> {
    let finished = {
        let mut slot = active
            .lock()
            .expect("OpenCode v2 active turn lock poisoned");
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

async fn join_active(active: &ActiveSlot) -> CleanupOutcome {
    let task = {
        let mut slot = active
            .lock()
            .expect("OpenCode v2 active turn lock poisoned");
        slot.take().and_then(|mut turn| turn.task.take())
    };
    match task {
        Some(task) => cleanup_from_result(task.join().await),
        None => CleanupOutcome::NotApplicable,
    }
}
