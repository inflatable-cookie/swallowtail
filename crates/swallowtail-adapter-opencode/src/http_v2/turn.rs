mod acquisition;
mod interruption;
mod settlement;

pub(crate) use acquisition::V2SessionConfig;

use super::callbacks::V2CallbackHub;
use super::models::ModelRef;
use super::{Data, binding_mismatch, complete_before_deadline, malformed, post};
use crate::access::AccessLeases;
use crate::driver::input;
use crate::failure::failure;
use crate::managed::{ControlEndpoint, ManagedSession};
use interruption::{
    ActiveSlot, ActiveTurn, V2SessionCancellation, V2TurnCancellation, V2TurnDetachment,
    cancellation_cleanup, join_active,
};
use serde::Deserialize;
use serde_json::json;
use settlement::{ObservedEventStream, V2TurnPump, spawn_turn_pump};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{InterfaceVersionBinding, SessionRef, TurnRef};
use swallowtail_runtime::{
    BoxEventStream, BoxFuture, CallbackExchange, CallbackOperationId, CancellationControl,
    CleanupOutcome, Deadline, HostServices, InteractiveSessionHandle, OperationDetachmentControl,
    RequestId, RuntimeEvent, RuntimeEventKind, RuntimeFailure, RuntimeSessionId, RuntimeTurnId,
    ScopeId, SessionCleanupRequest, SessionResumeBinding, TerminalOutcome, TurnHandle, TurnRequest,
    runtime_event_channel, terminal_outcome_channel,
};
use swallowtail_transport_http::HttpTransport;

const EVENT_CAPACITY: usize = 256;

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
    fn build_callbacks(
        &self,
        turn_scope: &ScopeId,
        services: &HostServices,
    ) -> (Option<V2CallbackHub>, Option<CallbackExchange>) {
        if self.provider_callbacks {
            let (hub, exchange) = V2CallbackHub::new(
                turn_scope.clone(),
                self.provider_session_id.clone(),
                self.endpoint.clone(),
                services.clone(),
            );
            (Some(hub), Some(exchange))
        } else {
            (None, None)
        }
    }

    async fn submit_prompt(
        &mut self,
        turn_scope: &ScopeId,
        inbox_id: &str,
        prompt_body: Vec<u8>,
        deadline: Option<Deadline>,
        services: &HostServices,
    ) -> Result<(), RuntimeFailure> {
        let prompt_path = format!("/api/session/{}/prompt", self.provider_session_id);
        let prompt_cancelled = Arc::new(AtomicBool::new(false));
        let prompt_req_cancelled = Arc::clone(&prompt_cancelled);
        let response = complete_before_deadline(
            async {
                HttpTransport::new()
                    .execute(
                        turn_scope.clone(),
                        &self.endpoint.url,
                        self.endpoint.request(post(prompt_path, Some(prompt_body))),
                        services,
                        prompt_req_cancelled,
                    )
                    .await
                    .map_err(crate::transport::transport_failure)
            },
            deadline,
            services,
            prompt_cancelled,
            "swallowtail.opencode.v2.prompt_timed_out",
            "OpenCode v2 prompt submission timed out",
        )
        .await?;
        verify_prompt_response(&response, inbox_id, &self.provider_session_id)
    }

    fn install_active_turn(&self, turn: ActiveTurn) -> Result<(), RuntimeFailure> {
        let mut active = self.active.lock_unpoisoned();
        if self.cancellation.requested.load(Ordering::SeqCst) {
            return Err(failure(
                "swallowtail.opencode.v2.session_cancelled",
                "OpenCode v2 session was cancelled",
            ));
        }
        *active = Some(turn);
        Ok(())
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
            let turn_scope = scope("turn", request.turn_id().as_str())?;
            self.prepare_turn_session(&request, &services, &turn_scope)
                .await?;
            let inbox_id = make_inbox_id(request.turn_id());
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
            let subscription = match self
                .open_turn_stream(
                    &turn_scope,
                    request.deadline(),
                    &services,
                    &stream_cancelled,
                )
                .await
            {
                Ok(subscription) => subscription,
                Err(error) => {
                    let _ = attachment.release().await;
                    return Err(error);
                }
            };
            if let Err(error) = event_sender.send(RuntimeEvent::new(1, RuntimeEventKind::Started)) {
                stream_cancelled.store(true, Ordering::SeqCst);
                let _ = subscription.close().await;
                let _ = attachment.release().await;
                return Err(error);
            }
            let (callback_hub, callback_exchange) = self.build_callbacks(&turn_scope, &services);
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
                claim: Mutex::default(),
            });
            let detachment = self.active_turn_detachment.then(|| {
                Arc::new(V2TurnDetachment {
                    stream_cancelled: Arc::clone(&stream_cancelled),
                    terminal: Arc::clone(&terminal_flag),
                    cancellation: Arc::clone(&cancellation),
                    requested: AtomicBool::new(false),
                })
            });
            let deadline = request.deadline();
            let turn_id = request.turn_id().clone();
            let pump = V2TurnPump {
                turn_id: turn_id.clone(),
                inbox_id: inbox_id.clone(),
                directory: self.directory.clone(),
                subscription,
                deadline,
                services: services.clone(),
                cancellation: Arc::clone(&cancellation),
                detachment: detachment.clone(),
                events: event_sender,
                events_dropped,
                terminal: terminal_sender,
                terminal_flag: Arc::clone(&terminal_flag),
                callback_hub: callback_hub.clone(),
                callback_operation: CallbackOperationId::Turn(turn_id.clone()),
            };
            let task = match spawn_turn_pump(
                &services,
                &turn_scope,
                pump,
                &stream_cancelled,
                callback_hub.as_ref(),
            )
            .await
            {
                Ok(task) => task,
                Err(error) => {
                    let _ = attachment.release().await;
                    return Err(error);
                }
            };
            if let (Some(owner), Some(budget)) = (&self.managed, budget) {
                owner.arm(budget);
            }
            let prompt_result = self
                .submit_prompt(&turn_scope, &inbox_id, prompt_body, deadline, &services)
                .await;
            let mut task = Some(task);
            let start_result = prompt_result.and_then(|()| {
                self.install_active_turn(ActiveTurn {
                    task: task.take(),
                    cancellation: Arc::clone(&cancellation),
                    detachment: detachment.clone(),
                    terminal: Arc::clone(&terminal_flag),
                    attachment: attachment.clone(),
                })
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
            let active = join_active(&self.active, Some(&self.cancellation)).await;
            CleanupOutcome::merge(
                CleanupOutcome::merge(cancellation, active),
                self.attachment.release().await,
            )
        })
    }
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

pub(crate) fn scope(operation: &str, id: &str) -> Result<ScopeId, RuntimeFailure> {
    ScopeId::new(format!("opencode-v2.{operation}.{id}")).map_err(|_| binding_mismatch())
}

fn cleanup_from_result(result: Result<(), RuntimeFailure>) -> CleanupOutcome {
    match result {
        Ok(()) => CleanupOutcome::Clean,
        Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn make_inbox_id_hashes_unsafe_names() {
        let safe = RuntimeTurnId::new("turn_1-a").unwrap();
        assert_eq!(make_inbox_id(&safe), "msg_turn_1-a");

        let with_slash = RuntimeTurnId::new("turn/1").unwrap();
        assert!(make_inbox_id(&with_slash).starts_with("msg_~"));
    }
}
