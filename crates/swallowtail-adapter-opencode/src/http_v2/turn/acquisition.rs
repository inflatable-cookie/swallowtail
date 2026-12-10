use super::interruption::{ActiveSlot, V2SessionCancellation, reap_finished};
use super::{V2SessionHandle, scope};
use crate::access::AccessLeases;
use crate::failure::{failure, with_cleanup_failure};
use crate::http_v2::{
    Attachment, Data, Read, ReadControl, binding_mismatch, complete_before_deadline, delete,
    malformed,
    models::ModelRef,
    post,
    sessions::{Session, session_path},
};
use crate::managed::{ControlEndpoint, ManagedSession};
use crate::selection::qualified_plan_binding;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{
    PreflightPlan, ResourceAccess, SafeDiagnostic, SessionAccessPolicy, SessionRef,
};
use swallowtail_runtime::{
    AttachmentRole, CleanupOutcome, Deadline, DiscoveryCancellation, HostServices, RequestId,
    RuntimeFailure, RuntimeSessionId, ScopeId, SessionReplayItem, SessionResumeBinding,
    TurnRequest, WorkingResourceRef,
};
use swallowtail_transport_http::HttpTransport;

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

enum Acquisition<'a> {
    Open(Option<&'a DiscoveryCancellation>),
    Load(&'a DiscoveryCancellation),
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
        V2SessionHandle::open_bound(config, services, access, endpoint, open_scope, None, None)
            .await
    }
}

impl V2SessionHandle {
    pub(crate) async fn open_bound(
        config: V2SessionConfig,
        services: HostServices,
        access: AccessLeases,
        endpoint: ControlEndpoint,
        open_scope: ScopeId,
        managed: Option<ManagedSession>,
        cancellation: Option<&DiscoveryCancellation>,
    ) -> Result<Self, RuntimeFailure> {
        Self::acquire_bound(
            config,
            services,
            access,
            endpoint,
            open_scope,
            managed,
            Acquisition::Open(cancellation),
        )
        .await
        .map(|(handle, _)| handle)
    }

    pub(crate) async fn load_owned_bound(
        config: V2SessionConfig,
        services: HostServices,
        access: AccessLeases,
        endpoint: ControlEndpoint,
        open_scope: ScopeId,
        managed: ManagedSession,
        cancellation: &DiscoveryCancellation,
    ) -> Result<swallowtail_runtime::LoadedSession, RuntimeFailure> {
        let (handle, replay) = Self::acquire_bound(
            config,
            services,
            access,
            endpoint,
            open_scope,
            Some(managed),
            Acquisition::Load(cancellation),
        )
        .await?;
        Ok(swallowtail_runtime::LoadedSession::new(
            replay,
            Box::new(handle),
        ))
    }

    async fn acquire_bound(
        config: V2SessionConfig,
        services: HostServices,
        mut access: AccessLeases,
        endpoint: ControlEndpoint,
        open_scope: ScopeId,
        mut managed: Option<ManagedSession>,
        acquisition: Acquisition<'_>,
    ) -> Result<(Self, Vec<SessionReplayItem>), RuntimeFailure> {
        let policy = config
            .plan
            .requirements()
            .session_access_policy()
            .cloned()
            .unwrap_or_else(|| SessionAccessPolicy::ambient_harness(ResourceAccess::Read));
        let cancellation = match acquisition {
            Acquisition::Load(cancellation) => Some(cancellation),
            Acquisition::Open(cancellation) => cancellation,
        };
        let control = ReadControl {
            cancellation: cancellation.map(|value| value as &dyn crate::http_v2::ReadCancellation),
            deadline: config.deadline,
        };
        let mut created = Created::Nothing;
        let mut replay = Vec::new();
        let result = async {
            let read = Read {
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
                    if matches!(acquisition, Acquisition::Load(_)) {
                        if !session.model.as_ref().is_some_and(|model| config.model.matches_current(model)) {
                            return Err(binding_mismatch());
                        }
                        replay = read.replay(binding.provider_session_ref()).await?;
                        let after = read.session(binding.provider_session_ref()).await?;
                        if after.time != session.time
                            || after.outcome != session.outcome
                            || after.model != session.model
                            || after.permissions != session.permissions
                            || read.active().await?.contains_key(&session.id)
                        {
                            return Err(failure(
                                "swallowtail.opencode.v2.load_snapshot_changed",
                                "OpenCode v2 session changed during load",
                            ));
                        }
                    }
                    let binding = binding
                        .accepted_by(&config.plan)
                        .ok_or_else(binding_mismatch)?;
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
                    let response = read.execute_observed(post("/api/session", Some(bytes)), |response| {
                        // Classify the reported ID even if startup stopped during the request.
                        if response.status == 200 {
                            created = Created::from_body(&response.body, config.private_session_id.as_deref());
                        }
                    }).await?;
                    if response.status != 200 {
                        return Err(failure(
                            "swallowtail.opencode.v2.session_create_failed",
                            "OpenCode v2 refused session creation",
                        ));
                    }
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
                    let binding = SessionResumeBinding::new(
                        &config.plan,
                        session_ref,
                        config.resource.clone(),
                        policy.clone(),
                    );
                    (data.id, binding)
                }
            };
            Ok((directory, provider_session_id, resume_binding, version.clone()))
        }
        .await;
        let (directory, provider_session_id, resume_binding, version) = match result {
            Ok(values) => values,
            Err(error) => {
                let foreign_session_ref = match &created {
                    Created::Foreign(session_ref) => session_ref.clone(),
                    Created::Nothing | Created::Session(_) | Created::Unaddressable => None,
                };
                // Delete before the managed server or the leases go away, so the
                // reclaim still reaches the server that holds the session.
                let cleanup = match created {
                    Created::Nothing | Created::Foreign(_) => CleanupOutcome::NotApplicable,
                    Created::Unaddressable => CleanupOutcome::Failed(SafeDiagnostic::new(
                        "swallowtail.opencode.v2.session_open_unaddressable",
                        "OpenCode v2 created a session without a safe ID to delete",
                    )),
                    Created::Session(session_id) => {
                        delete_created_session(&endpoint, &session_id, open_scope, &services).await
                    }
                };
                let error = match managed.as_mut() {
                    Some(owner) => {
                        let error =
                            with_cleanup_failure(error, "session deletion", cleanup.diagnostic());
                        let error = owner.close_after_failed_open(error).await;
                        access.release_after_failed_open(&services, error).await
                    }
                    None => {
                        let _ = access.release(&services).await;
                        open_failure(error, &cleanup)
                    }
                };
                return Err(match foreign_session_ref {
                    Some(session_ref) => error.with_provider_session_ref(session_ref),
                    None => error,
                });
            }
        };
        let active: ActiveSlot = Arc::new(Mutex::new(None));
        let cancellation = Arc::new(V2SessionCancellation {
            active: Arc::clone(&active),
            requested: AtomicBool::new(false),
        });
        Ok((
            V2SessionHandle {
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
            },
            replay,
        ))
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
    /// belong to someone else, so it is refused and never deleted. Only safe IDs
    /// are carried as evidence.
    Foreign(Option<SessionRef>),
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
                let session_ref = if is_valid_session_id(&session_id) {
                    SessionRef::new(session_id).ok()
                } else {
                    None
                };
                Self::Foreign(session_ref)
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

    pub(super) async fn prepare_turn_session(
        &mut self,
        request: &TurnRequest,
        services: &HostServices,
        turn_scope: &ScopeId,
    ) -> Result<(), RuntimeFailure> {
        services.require_execution_host(self.resume_binding.execution_host_id())?;
        validate_turn(request, services, self.image_attachments)?;
        if self.cancellation.requested.load(Ordering::SeqCst) {
            return Err(failure(
                "swallowtail.opencode.v2.session_cancelled",
                "OpenCode v2 session was cancelled",
            ));
        }
        reap_finished(&self.active).await?;
        if self.active.lock_unpoisoned().is_some() {
            return Err(failure(
                "swallowtail.opencode.v2.turn_active",
                "OpenCode v2 session already has an active turn",
            ));
        }
        let read = Read {
            endpoint: &self.endpoint.url,
            auth: self.endpoint.auth.as_ref(),
            directory: Some(&self.directory),
            scope: turn_scope.clone(),
            services,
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
        Ok(())
    }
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

fn is_valid_session_id(id: &str) -> bool {
    id.starts_with("ses")
        && id.len() <= 256
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~'))
}
