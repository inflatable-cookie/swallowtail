use super::events::{V2FormFieldKind, V2FormOption, V2FormRequest, V2PermissionRequest};
use super::{complete_before_deadline, delete, execute_tracked, post};
use crate::driver::callback::permission_namespace;
use crate::failure::failure;
use crate::managed::ControlEndpoint;
use futures_core::Stream;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use swallowtail_core::{ProviderExtension, ProviderRequestRef};
use swallowtail_runtime::{
    BoxCallbackStream, BoxFuture, CallbackAbandonment, CallbackExchange, CallbackId,
    CallbackOperationId, CallbackRequest, CallbackResponder, CallbackResponse, CallbackResult,
    CleanupOutcome, Deadline, HarnessQuestionId, HarnessQuestionOptionId,
    HarnessUserInputChoiceMode, HarnessUserInputOption, HarnessUserInputQuestion,
    HarnessUserInputQuestionKind, HarnessUserInputRequest, HarnessUserInputResponse, HostServices,
    OperationContent, RuntimeFailure, ScopeId,
};
use swallowtail_transport_http::HttpRequest;

const CALLBACK_CAPACITY: usize = 16;
const CALLBACK_BYTES: usize = 64 * 1024;
const CALLBACK_IN_FLIGHT_GRACE: Duration = Duration::from_millis(500);
const CALLBACK_CANCEL_DRAIN: Duration = Duration::from_secs(2);

type FormFieldMapping = (HarnessQuestionId, String, FormWireKind);

enum PendingKind {
    Permission,
    Form {
        request: HarnessUserInputRequest,
        fields: Vec<FormFieldMapping>,
    },
}

#[derive(Clone, Copy)]
enum FormWireKind {
    SingleString,
    MultiString,
}

struct Pending {
    provider_id: String,
    kind: PendingKind,
    operation_id: CallbackOperationId,
}

struct State {
    requests: VecDeque<CallbackRequest>,
    pending: BTreeMap<CallbackId, Pending>,
    provider_ids: BTreeSet<String>,
    closed: bool,
    next_id: u64,
    next_in_flight_id: u64,
    in_flight: BTreeMap<u64, Arc<AtomicBool>>,
    waiter: Option<Waker>,
    drained_waiter: Option<Waker>,
}

#[derive(Clone)]
pub(super) struct V2CallbackHub {
    state: Arc<Mutex<State>>,
    cancelled: Arc<AtomicBool>,
}

struct ResponseContext {
    state: Arc<Mutex<State>>,
    scope: ScopeId,
    session_id: String,
    endpoint: ControlEndpoint,
    services: HostServices,
    cancelled: Arc<AtomicBool>,
}

impl V2CallbackHub {
    pub(super) fn new(
        scope: ScopeId,
        session_id: String,
        endpoint: ControlEndpoint,
        services: HostServices,
    ) -> (Self, CallbackExchange) {
        let cancelled = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(State {
            requests: VecDeque::new(),
            pending: BTreeMap::new(),
            provider_ids: BTreeSet::new(),
            closed: false,
            next_id: 1,
            next_in_flight_id: 1,
            in_flight: BTreeMap::new(),
            waiter: None,
            drained_waiter: None,
        }));
        let requests: BoxCallbackStream = Box::pin(RequestStream {
            state: Arc::clone(&state),
        });
        let responder: Arc<dyn CallbackResponder> = Arc::new(ResponseContext {
            state: Arc::clone(&state),
            scope,
            session_id,
            endpoint,
            services,
            cancelled: Arc::clone(&cancelled),
        });
        (
            Self { state, cancelled },
            CallbackExchange::new(requests, responder),
        )
    }

    pub(super) fn enqueue_permission(
        &self,
        operation_id: CallbackOperationId,
        sequence: u64,
        deadline: Option<Deadline>,
        permission: V2PermissionRequest,
    ) -> Result<CallbackId, RuntimeFailure> {
        let payload = serde_json::to_vec(&json!({
            "permission": permission.action,
            "patterns": permission.resources,
            "replies": ["once", "reject"]
        }))
        .map_err(|_| malformed())?;
        let mut state = self
            .state
            .lock()
            .expect("OpenCode v2 callback lock poisoned");
        let callback_id = allocate_callback(&mut state, &permission.id)?;
        let provider_ref = ProviderRequestRef::new(&permission.id).map_err(|_| malformed())?;
        let request = match &operation_id {
            CallbackOperationId::Turn(turn_id) => CallbackRequest::extension(
                callback_id.clone(),
                turn_id.clone(),
                sequence,
                deadline,
                ProviderExtension::new(permission_namespace(), payload),
                CALLBACK_BYTES,
            )
            .map_err(|_| malformed())?,
            CallbackOperationId::Run(run_id) => CallbackRequest::run_extension(
                callback_id.clone(),
                run_id.clone(),
                sequence,
                deadline,
                ProviderExtension::new(permission_namespace(), payload),
                CALLBACK_BYTES,
            )
            .map_err(|_| malformed())?,
        }
        .with_provider_request_ref(provider_ref);
        state.pending.insert(
            callback_id.clone(),
            Pending {
                provider_id: permission.id,
                kind: PendingKind::Permission,
                operation_id,
            },
        );
        state.requests.push_back(request);
        wake(&mut state);
        Ok(callback_id)
    }

    pub(super) fn enqueue_form(
        &self,
        operation_id: CallbackOperationId,
        sequence: u64,
        deadline: Option<Deadline>,
        form: V2FormRequest,
    ) -> Result<CallbackId, RuntimeFailure> {
        let (user_input, fields) = build_form_request(&form)?;
        let mut state = self
            .state
            .lock()
            .expect("OpenCode v2 callback lock poisoned");
        let callback_id = allocate_callback(&mut state, &form.id)?;
        let provider_ref = ProviderRequestRef::new(&form.id).map_err(|_| malformed())?;
        let request = match &operation_id {
            CallbackOperationId::Turn(turn_id) => CallbackRequest::harness_user_input(
                callback_id.clone(),
                turn_id.clone(),
                sequence,
                deadline,
                user_input.clone(),
            ),
            CallbackOperationId::Run(run_id) => CallbackRequest::run_harness_user_input(
                callback_id.clone(),
                run_id.clone(),
                sequence,
                deadline,
                user_input.clone(),
            ),
        }
        .with_provider_request_ref(provider_ref);
        state.pending.insert(
            callback_id.clone(),
            Pending {
                provider_id: form.id,
                kind: PendingKind::Form {
                    request: user_input,
                    fields,
                },
                operation_id,
            },
        );
        state.requests.push_back(request);
        wake(&mut state);
        Ok(callback_id)
    }

    /// Removes a pending callback when the server reports it was already
    /// replied to or cancelled/expired out of band. A request for it that is
    /// still queued is dropped too, so the consumer never sees a request it
    /// cannot answer. The provider ID stays reserved for this hub's turn, so a
    /// replayed ID is still refused.
    pub(super) fn expire_provider_request(&self, provider_id: &str) {
        let mut state = self
            .state
            .lock()
            .expect("OpenCode v2 callback lock poisoned");
        let expired: BTreeSet<CallbackId> = state
            .pending
            .iter()
            .filter(|(_, pending)| pending.provider_id == provider_id)
            .map(|(callback_id, _)| callback_id.clone())
            .collect();
        state
            .pending
            .retain(|callback_id, _| !expired.contains(callback_id));
        state
            .requests
            .retain(|request| !expired.contains(request.callback_id()));
    }

    pub(super) fn abandon(&self, reason: CallbackAbandonment) {
        let mut state = self
            .state
            .lock()
            .expect("OpenCode v2 callback lock poisoned");
        if matches!(
            reason,
            CallbackAbandonment::TurnCancelled
                | CallbackAbandonment::TimedOut
                | CallbackAbandonment::Closed
        ) {
            self.cancelled.store(true, Ordering::SeqCst);
            for flag in state.in_flight.values() {
                flag.store(true, Ordering::SeqCst);
            }
        }
        state.closed = true;
        state.requests.clear();
        state.pending.clear();
        wake(&mut state);
    }

    pub(super) async fn abandon_and_join(
        &self,
        reason: CallbackAbandonment,
        services: &HostServices,
    ) -> CleanupOutcome {
        self.abandon(reason);
        if self.in_flight_count() == 0 {
            return CleanupOutcome::NotApplicable;
        }
        if !self.all_in_flight_cancelled() {
            let grace = self
                .await_drained(
                    services,
                    CALLBACK_IN_FLIGHT_GRACE,
                    "swallowtail.opencode.v2.callback_grace_timed_out",
                    "OpenCode v2 in-flight callback reply did not finish within grace",
                )
                .await;
            if grace.is_ok() {
                return CleanupOutcome::Clean;
            }
            self.cancel_in_flight();
        }
        match self
            .await_drained(
                services,
                CALLBACK_CANCEL_DRAIN,
                "swallowtail.opencode.v2.callback_cleanup_timed_out",
                "OpenCode v2 in-flight callback reply did not stop before cleanup timeout",
            )
            .await
        {
            Ok(()) => CleanupOutcome::Clean,
            Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
        }
    }

    fn in_flight_count(&self) -> usize {
        self.state
            .lock()
            .expect("OpenCode v2 callback lock poisoned")
            .in_flight
            .len()
    }

    fn all_in_flight_cancelled(&self) -> bool {
        if self.cancelled.load(Ordering::SeqCst) {
            return true;
        }
        let state = self
            .state
            .lock()
            .expect("OpenCode v2 callback lock poisoned");
        state
            .in_flight
            .values()
            .all(|flag| flag.load(Ordering::SeqCst))
    }

    fn cancel_in_flight(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let state = self
            .state
            .lock()
            .expect("OpenCode v2 callback lock poisoned");
        for flag in state.in_flight.values() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    #[cfg(test)]
    pub(super) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(super) fn has_in_flight(&self) -> bool {
        self.in_flight_count() > 0
    }

    async fn wait_drained(&self) {
        std::future::poll_fn(|context| {
            let mut state = self
                .state
                .lock()
                .expect("OpenCode v2 callback lock poisoned");
            if state.in_flight.is_empty() {
                Poll::Ready(())
            } else {
                state.drained_waiter = Some(context.waker().clone());
                Poll::Pending
            }
        })
        .await;
    }

    async fn await_drained(
        &self,
        services: &HostServices,
        budget: Duration,
        timeout_code: &'static str,
        timeout_message: &'static str,
    ) -> Result<(), RuntimeFailure> {
        let deadline = services
            .time()
            .map(|time| Deadline::at(time.now().saturating_add_duration(budget)));
        let drain_aborted = Arc::new(AtomicBool::new(false));
        complete_before_deadline(
            async {
                self.wait_drained().await;
                Ok(())
            },
            deadline,
            services,
            drain_aborted,
            timeout_code,
            timeout_message,
        )
        .await
    }
}

/// Tracks the lifetime of the host blocking worker executing a callback HTTP
/// reply, even if the caller drops the `respond` future before completion.
struct WorkerGuard {
    id: u64,
    state: Arc<Mutex<State>>,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        let waiter = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.in_flight.remove(&self.id);
            if state.in_flight.is_empty() {
                state.drained_waiter.take()
            } else {
                None
            }
        };
        if let Some(waiter) = waiter {
            waiter.wake();
        }
    }
}

/// Cancels an in-flight callback request when the caller drops its `respond`
/// future before completion so the blocking worker exits promptly.
struct FutureCancelGuard {
    cancelled: Arc<AtomicBool>,
    active: bool,
}

impl Drop for FutureCancelGuard {
    fn drop(&mut self) {
        if self.active {
            self.cancelled.store(true, Ordering::SeqCst);
        }
    }
}

impl CallbackResponder for ResponseContext {
    fn respond(&self, response: CallbackResponse) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        Box::pin(async move {
            let (request, request_cancelled, in_flight_id) = {
                let mut state = self
                    .state
                    .lock()
                    .expect("OpenCode v2 callback lock poisoned");
                if state.closed {
                    return Err(closed());
                }
                let pending = state.pending.get(response.callback_id()).ok_or_else(|| {
                    callback_failure(
                        "unknown_or_duplicate",
                        "OpenCode v2 callback response was unknown or already used",
                    )
                })?;
                if &pending.operation_id != response.operation_id() {
                    return Err(callback_failure(
                        "operation_mismatch",
                        "OpenCode v2 callback response belongs to another operation",
                    ));
                }
                let http_request = encode_reply(&self.session_id, pending, response.result())?;
                state
                    .pending
                    .remove(response.callback_id())
                    .expect("validated callback remains pending");
                let id = state.next_in_flight_id;
                state.next_in_flight_id += 1;
                let request_cancelled =
                    Arc::new(AtomicBool::new(self.cancelled.load(Ordering::SeqCst)));
                state.in_flight.insert(id, Arc::clone(&request_cancelled));
                (http_request, request_cancelled, id)
            };
            let mut future_guard = FutureCancelGuard {
                cancelled: Arc::clone(&request_cancelled),
                active: true,
            };
            let worker_guard = WorkerGuard {
                id: in_flight_id,
                state: Arc::clone(&self.state),
            };
            let response = execute_tracked(
                self.scope.clone(),
                self.endpoint.url.clone(),
                self.endpoint.request(request),
                &self.services,
                request_cancelled,
                worker_guard,
            )
            .await;
            future_guard.active = false;
            let response = response?;
            if response.status == 204 {
                Ok(())
            } else {
                Err(callback_failure(
                    "provider_rejected",
                    "OpenCode v2 rejected the callback response",
                ))
            }
        })
    }
}

struct RequestStream {
    state: Arc<Mutex<State>>,
}

impl Stream for RequestStream {
    type Item = Result<CallbackRequest, RuntimeFailure>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut state = self
            .state
            .lock()
            .expect("OpenCode v2 callback lock poisoned");
        if let Some(request) = state.requests.pop_front() {
            Poll::Ready(Some(Ok(request)))
        } else if state.closed {
            Poll::Ready(None)
        } else {
            state.waiter = Some(context.waker().clone());
            Poll::Pending
        }
    }
}

fn allocate_callback(state: &mut State, provider_id: &str) -> Result<CallbackId, RuntimeFailure> {
    if state.closed {
        return Err(closed());
    }
    if state.pending.len() >= CALLBACK_CAPACITY || state.requests.len() >= CALLBACK_CAPACITY {
        return Err(callback_failure(
            "capacity",
            "OpenCode v2 callback capacity was exceeded",
        ));
    }
    if !state.provider_ids.insert(provider_id.to_owned()) {
        return Err(callback_failure(
            "provider_id_reused",
            "OpenCode v2 reused a provider request identity",
        ));
    }
    let callback_id = CallbackId::new(format!("opencode-v2-callback-{}", state.next_id))
        .map_err(|_| malformed())?;
    state.next_id += 1;
    Ok(callback_id)
}

fn build_form_request(
    form: &V2FormRequest,
) -> Result<(HarnessUserInputRequest, Vec<FormFieldMapping>), RuntimeFailure> {
    let mut questions = Vec::with_capacity(form.fields.len());
    let mut mapping = Vec::with_capacity(form.fields.len());
    for (index, field) in form.fields.iter().enumerate() {
        let question_id =
            HarnessQuestionId::new(format!("question-{index}")).map_err(|_| malformed())?;
        let header_text = field.title.as_deref().unwrap_or(&form.title);
        let prompt_text = field
            .description
            .as_deref()
            .or(field.title.as_deref())
            .unwrap_or(&form.title);
        let header = OperationContent::new(header_text).map_err(|_| malformed())?;
        let prompt = OperationContent::new(prompt_text).map_err(|_| malformed())?;
        let (kind, options, wire_kind) = match &field.kind {
            V2FormFieldKind::StringText => (
                HarnessUserInputQuestionKind::Text { secret: false },
                Vec::new(),
                FormWireKind::SingleString,
            ),
            V2FormFieldKind::StringChoice {
                options,
                allow_other,
            } => (
                HarnessUserInputQuestionKind::Choice {
                    mode: HarnessUserInputChoiceMode::Single,
                    allow_other: *allow_other,
                },
                project_options(options)?,
                FormWireKind::SingleString,
            ),
            V2FormFieldKind::Multiselect {
                options,
                allow_other,
            } => (
                HarnessUserInputQuestionKind::Choice {
                    mode: HarnessUserInputChoiceMode::Multiple,
                    allow_other: *allow_other,
                },
                project_options(options)?,
                FormWireKind::MultiString,
            ),
        };
        let question =
            HarnessUserInputQuestion::new(question_id.clone(), header, prompt, kind, options)
                .map_err(|_| malformed())?;
        questions.push(question);
        mapping.push((question_id, field.key.clone(), wire_kind));
    }
    let request = HarnessUserInputRequest::new(questions, None, 32, 32, 256 * 1024)
        .map_err(|_| malformed())?;
    Ok((request, mapping))
}

fn project_options(
    options: &[V2FormOption],
) -> Result<Vec<HarnessUserInputOption>, RuntimeFailure> {
    options
        .iter()
        .map(|option| {
            let id = HarnessQuestionOptionId::new(&option.value).map_err(|_| malformed())?;
            let label = OperationContent::new(&option.label).map_err(|_| malformed())?;
            let description = option
                .description
                .as_deref()
                .map(OperationContent::new)
                .transpose()
                .map_err(|_| malformed())?;
            Ok(HarnessUserInputOption::new(id, label, description))
        })
        .collect()
}

fn encode_reply(
    session_id: &str,
    pending: &Pending,
    result: &CallbackResult,
) -> Result<HttpRequest, RuntimeFailure> {
    match &pending.kind {
        PendingKind::Permission => {
            let approved = match result {
                CallbackResult::Failure { .. } => false,
                CallbackResult::UserInput(_) => return Err(malformed()),
                CallbackResult::Success(payload) => {
                    let value: Value =
                        serde_json::from_slice(payload.as_bytes()).map_err(|_| malformed())?;
                    let object = value
                        .as_object()
                        .filter(|object| object.len() == 1)
                        .ok_or_else(malformed)?;
                    match object.get("reply").and_then(Value::as_str) {
                        Some("once") => true,
                        Some("reject") => false,
                        _ => return Err(malformed()),
                    }
                }
            };
            let body = if approved {
                json!({"decision": "once"})
            } else {
                json!({
                    "decision": "reject",
                    "message": "Consumer rejected the one-shot request."
                })
            };
            let bytes = serde_json::to_vec(&body).map_err(|_| malformed())?;
            Ok(post(
                format!(
                    "/api/session/{session_id}/permission/{}/reply",
                    pending.provider_id
                ),
                Some(bytes),
            ))
        }
        PendingKind::Form { request, fields } => match result {
            CallbackResult::Failure { .. } => Ok(delete(format!(
                "/api/session/{session_id}/form/{}",
                pending.provider_id
            ))),
            CallbackResult::UserInput(response) => {
                if !request.accepts(response) {
                    return Err(malformed());
                }
                let answer = encode_form_answers(fields, response)?;
                let bytes =
                    serde_json::to_vec(&json!({"answer": answer})).map_err(|_| malformed())?;
                Ok(post(
                    format!(
                        "/api/session/{session_id}/form/{}/reply",
                        pending.provider_id
                    ),
                    Some(bytes),
                ))
            }
            CallbackResult::Success(_) => Err(malformed()),
        },
    }
}

fn encode_form_answers(
    fields: &[FormFieldMapping],
    response: &HarnessUserInputResponse,
) -> Result<Map<String, Value>, RuntimeFailure> {
    let mut answers = Map::with_capacity(fields.len());
    for (question_id, key, wire_kind) in fields {
        let answer = response
            .answers()
            .find(|answer| answer.question_id() == question_id)
            .ok_or_else(malformed)?;
        if answer.is_skipped() {
            return Err(malformed());
        }
        let value = match wire_kind {
            FormWireKind::SingleString => {
                let selected: Vec<&str> = answer
                    .selected_options()
                    .map(HarnessQuestionOptionId::as_str)
                    .collect();
                match (selected.as_slice(), answer.text()) {
                    ([only], None) => Value::String((*only).to_owned()),
                    ([], Some(text)) if !text.as_str().is_empty() => {
                        Value::String(text.as_str().to_owned())
                    }
                    _ => return Err(malformed()),
                }
            }
            FormWireKind::MultiString => {
                let mut values: Vec<Value> = answer
                    .selected_options()
                    .map(|id| Value::String(id.as_str().to_owned()))
                    .collect();
                if let Some(text) = answer.text()
                    && !text.as_str().is_empty()
                {
                    values.push(Value::String(text.as_str().to_owned()));
                }
                if values.is_empty() {
                    return Err(malformed());
                }
                Value::Array(values)
            }
        };
        answers.insert(key.clone(), value);
    }
    Ok(answers)
}

fn wake(state: &mut State) {
    if let Some(waiter) = state.waiter.take() {
        waiter.wake();
    }
}

fn malformed() -> RuntimeFailure {
    callback_failure("malformed", "OpenCode v2 callback data was malformed")
}

fn closed() -> RuntimeFailure {
    callback_failure("closed", "OpenCode v2 callback exchange is closed")
}

fn callback_failure(suffix: &str, message: &str) -> RuntimeFailure {
    let code = match suffix {
        "capacity" => "swallowtail.opencode.v2.callback_capacity",
        "provider_id_reused" => "swallowtail.opencode.v2.callback_provider_id_reused",
        "unknown_or_duplicate" => "swallowtail.opencode.v2.callback_unknown_or_duplicate",
        "operation_mismatch" => "swallowtail.opencode.v2.callback_operation_mismatch",
        "provider_rejected" => "swallowtail.opencode.v2.callback_provider_rejected",
        "malformed" => "swallowtail.opencode.v2.callback_malformed",
        "closed" => "swallowtail.opencode.v2.callback_closed",
        _ => "swallowtail.opencode.v2.callback_failed",
    };
    failure(code, message)
}
