use crate::rpc::{RpcConnection, failure};
use futures_core::Stream;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{
    BoxCallbackStream, BoxFuture, CallbackAbandonment, CallbackExchange, CallbackFailureKind,
    CallbackId, CallbackOperationId, CallbackRequest, CallbackResponder, CallbackResponse,
    CallbackResult, HarnessUserInputRequest, RuntimeFailure,
};

const CALLBACK_CAPACITY: usize = 64;

struct PendingCallback {
    provider_request_id: Value,
    provider_call_id: String,
    operation_id: CallbackOperationId,
    kind: PendingCallbackKind,
}

enum PendingCallbackKind {
    DynamicTool,
    UserInput(HarnessUserInputRequest),
    NativeCommand(crate::native_command_approval::Decisions),
}

struct CallbackState {
    requests: VecDeque<CallbackRequest>,
    pending: BTreeMap<CallbackId, PendingCallback>,
    /// Call ids of outstanding callbacks only. An id is released when its
    /// callback is answered or abandoned, so the set is bounded by the pending
    /// callbacks (at most `CALLBACK_CAPACITY`) rather than the session length.
    provider_call_ids: BTreeSet<String>,
    approval_items: BTreeSet<String>,
    approval_requests: BTreeSet<swallowtail_core::ProviderRequestRef>,
    abandoned_provider_requests: Vec<Value>,
    closed: bool,
    waiter: Option<Waker>,
}

pub(crate) struct CallbackHub {
    state: Arc<Mutex<CallbackState>>,
}

impl CallbackHub {
    pub(crate) fn new(connection: Weak<RpcConnection>) -> (Self, CallbackExchange) {
        let state = Arc::new(Mutex::new(CallbackState {
            requests: VecDeque::new(),
            pending: BTreeMap::new(),
            provider_call_ids: BTreeSet::new(),
            approval_items: BTreeSet::new(),
            approval_requests: BTreeSet::new(),
            abandoned_provider_requests: Vec::new(),
            closed: false,
            waiter: None,
        }));
        let stream: BoxCallbackStream = Box::pin(CallbackRequestStream {
            state: Arc::clone(&state),
        });
        let responder: Arc<dyn CallbackResponder> = Arc::new(CodexCallbackResponder {
            state: Arc::clone(&state),
            connection,
        });
        (Self { state }, CallbackExchange::new(stream, responder))
    }

    pub(crate) fn enqueue_tool(
        &self,
        request: CallbackRequest,
        provider_request_id: Value,
        provider_call_id: String,
    ) -> Result<(), RuntimeFailure> {
        self.enqueue(
            request,
            provider_request_id,
            provider_call_id,
            PendingCallbackKind::DynamicTool,
            "Codex app-server reused a dynamic tool call id",
        )
    }

    pub(crate) fn enqueue_user_input(
        &self,
        request: CallbackRequest,
        provider_request_id: Value,
        provider_call_id: String,
        user_input: HarnessUserInputRequest,
    ) -> Result<(), RuntimeFailure> {
        self.enqueue(
            request,
            provider_request_id,
            provider_call_id,
            PendingCallbackKind::UserInput(user_input),
            "Codex app-server reused a user-input item id",
        )
    }

    pub(crate) fn enqueue_native_command(
        &self,
        request: CallbackRequest,
        provider_request_id: Value,
        item_id: String,
        decisions: crate::native_command_approval::Decisions,
    ) -> Result<(), RuntimeFailure> {
        self.enqueue(
            request,
            provider_request_id,
            item_id,
            PendingCallbackKind::NativeCommand(decisions),
            "Codex app-server reused a command approval item or request id",
        )
    }

    pub(crate) fn resolve_native_command(&self, provider_request_id: &Value) {
        let mut state = self.state.lock_unpoisoned();
        let id = state.pending.iter().find_map(|(id, pending)| {
            (pending.provider_request_id == *provider_request_id
                && matches!(pending.kind, PendingCallbackKind::NativeCommand(_)))
            .then(|| id.clone())
        });
        if let Some(id) = id
            && let Some(pending) = state.pending.remove(&id)
        {
            state.provider_call_ids.remove(&pending.provider_call_id);
            state
                .requests
                .retain(|request| request.callback_id() != &id);
        }
    }

    fn enqueue(
        &self,
        request: CallbackRequest,
        provider_request_id: Value,
        provider_call_id: String,
        kind: PendingCallbackKind,
        duplicate_message: &'static str,
    ) -> Result<(), RuntimeFailure> {
        let mut state = self.state.lock_unpoisoned();
        if state.closed {
            return Err(callback_closed());
        }
        if state.pending.len() >= CALLBACK_CAPACITY || state.requests.len() >= CALLBACK_CAPACITY {
            return Err(failure(
                "swallowtail.codex.app_server.callback_capacity_exceeded",
                "Codex app-server exceeded the bounded callback capacity",
            ));
        }
        if matches!(kind, PendingCallbackKind::NativeCommand(_)) {
            // Keep the turn's consumed identities as well as its pending callbacks.
            if state.approval_items.len() >= CALLBACK_CAPACITY {
                return Err(failure(
                    "swallowtail.codex.app_server.callback_capacity_exceeded",
                    "Codex app-server exceeded the turn's native approval capacity",
                ));
            }
            let identity = crate::turn_state::canonical_provider_request_id(&provider_request_id)?;
            if !state.approval_items.insert(provider_call_id.clone())
                || !state.approval_requests.insert(identity)
            {
                return Err(failure(
                    "swallowtail.codex.app_server.callback_provider_id_reused",
                    duplicate_message,
                ));
            }
        }
        if !state.provider_call_ids.insert(provider_call_id.clone()) {
            return Err(failure(
                "swallowtail.codex.app_server.callback_provider_id_reused",
                duplicate_message,
            ));
        }
        state.pending.insert(
            request.callback_id().clone(),
            PendingCallback {
                provider_request_id,
                provider_call_id,
                operation_id: request.operation_id().clone(),
                kind,
            },
        );
        state.requests.push_back(request);
        wake(&mut state);
        Ok(())
    }

    pub(crate) fn observe_and_close(&self, request: CallbackRequest) -> Result<(), RuntimeFailure> {
        let mut state = self.state.lock_unpoisoned();
        if state.closed {
            return Err(callback_closed());
        }
        if state.requests.len() >= CALLBACK_CAPACITY {
            return Err(failure(
                "swallowtail.codex.app_server.callback_capacity_exceeded",
                "Codex app-server exceeded the bounded callback capacity",
            ));
        }
        state.requests.push_back(request);
        state.closed = true;
        wake(&mut state);
        Ok(())
    }

    pub(crate) fn abandon(&self, _reason: CallbackAbandonment) {
        let mut state = self.state.lock_unpoisoned();
        if state.closed {
            return;
        }
        state.closed = true;
        state.requests.clear();
        state.provider_call_ids.clear();
        let pending = std::mem::take(&mut state.pending);
        state
            .abandoned_provider_requests
            .extend(pending.into_values().map(|value| value.provider_request_id));
        wake(&mut state);
    }

    pub(crate) fn take_abandoned_provider_requests(&self) -> Vec<Value> {
        std::mem::take(&mut self.state.lock_unpoisoned().abandoned_provider_requests)
    }
}

struct CallbackRequestStream {
    state: Arc<Mutex<CallbackState>>,
}

impl Stream for CallbackRequestStream {
    type Item = Result<CallbackRequest, RuntimeFailure>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut state = self.state.lock_unpoisoned();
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

struct CodexCallbackResponder {
    state: Arc<Mutex<CallbackState>>,
    connection: Weak<RpcConnection>,
}

impl CallbackResponder for CodexCallbackResponder {
    fn respond(&self, response: CallbackResponse) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let state = Arc::clone(&self.state);
        let connection = self.connection.clone();
        Box::pin(async move {
            let (provider_request_id, result, invalid_success) = claim_response(&state, &response)?;
            let connection = connection.upgrade().ok_or_else(callback_closed)?;
            connection
                .respond_server_request(provider_request_id, result)
                .await?;
            if invalid_success {
                Err(failure(
                    "swallowtail.codex.app_server.callback_result_not_utf8",
                    "Codex dynamic tool result is not valid UTF-8",
                ))
            } else {
                Ok(())
            }
        })
    }
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn claim_response(
    state: &Arc<Mutex<CallbackState>>,
    response: &CallbackResponse,
) -> Result<(Value, Value, bool), RuntimeFailure> {
    let mut state = state.lock_unpoisoned();
    if state.closed {
        return Err(callback_closed());
    }
    let pending = state.pending.get(response.callback_id()).ok_or_else(|| {
        failure(
            "swallowtail.codex.app_server.callback_unknown_or_duplicate",
            "Callback response id is unknown or was already used",
        )
    })?;
    if &pending.operation_id != response.operation_id() {
        return Err(failure(
            "swallowtail.codex.app_server.callback_turn_mismatch",
            "Callback response belongs to a different turn",
        ));
    }
    let provider_request_id = pending.provider_request_id.clone();
    let (result, invalid_success) = provider_result(&pending.kind, response.result())?;
    let answered = state
        .pending
        .remove(response.callback_id())
        .expect("validated callback remains pending");
    state.provider_call_ids.remove(&answered.provider_call_id);
    Ok((provider_request_id, result, invalid_success))
}

fn provider_result(
    pending: &PendingCallbackKind,
    result: &CallbackResult,
) -> Result<(Value, bool), RuntimeFailure> {
    match pending {
        PendingCallbackKind::NativeCommand(decisions) => Ok((
            crate::native_command_approval::response(*decisions, result)?,
            false,
        )),
        PendingCallbackKind::UserInput(request) => {
            Ok((crate::user_input::response(request, result)?, false))
        }
        PendingCallbackKind::DynamicTool => match result {
            CallbackResult::Success(payload) => match std::str::from_utf8(payload.as_bytes()) {
                Ok(text) => Ok((dynamic_tool_result(true, text), false)),
                Err(_) => Ok((
                    dynamic_tool_result(false, "Callback result was not valid text"),
                    true,
                )),
            },
            CallbackResult::UserInput(_) => Err(failure(
                "swallowtail.codex.app_server.callback_result_kind_mismatch",
                "Codex dynamic tool callback received a user-input response",
            )),
            CallbackResult::Failure { kind, detail } => {
                let detail = detail
                    .as_ref()
                    .and_then(|value| std::str::from_utf8(value.as_bytes()).ok())
                    .unwrap_or_else(|| callback_failure_text(*kind));
                Ok((dynamic_tool_result(false, detail), false))
            }
        },
    }
}

pub(crate) fn dynamic_tool_result(success: bool, text: &str) -> Value {
    serde_json::json!({
        "success": success,
        "contentItems": [{"type": "inputText", "text": text}]
    })
}

fn callback_failure_text(kind: CallbackFailureKind) -> &'static str {
    match kind {
        CallbackFailureKind::UnknownDeclaration => "Unknown tool declaration",
        CallbackFailureKind::Unsupported => "Callback kind is unsupported",
        CallbackFailureKind::ConsumerFailed => "Tool execution failed",
        CallbackFailureKind::Cancelled => "Tool execution was cancelled",
        CallbackFailureKind::TimedOut => "Tool execution timed out",
    }
}

fn callback_closed() -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.callback_closed",
        "Callback exchange is closed",
    )
}

fn wake(state: &mut CallbackState) {
    if let Some(waiter) = state.waiter.take() {
        waiter.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::{CallbackHub, PendingCallbackKind, provider_result};
    use serde_json::json;
    use std::sync::Weak;
    use swallowtail_runtime::{
        CallbackFailureKind, CallbackId, CallbackPayload, CallbackRequest, CallbackResponse,
        CallbackResult, RuntimeTurnId,
    };

    fn tool_request(callback: &str) -> CallbackRequest {
        CallbackRequest::tool_call(
            CallbackId::new(callback).expect("callback id is valid"),
            RuntimeTurnId::new("turn-callback").expect("turn id is valid"),
            1,
            None,
            "lookup",
            CallbackPayload::new(b"{}".to_vec(), 64).expect("payload is bounded"),
        )
        .expect("tool call request is valid")
    }

    #[test]
    fn an_answered_callback_releases_its_provider_call_id_for_reuse() {
        // The connection is absent, so the answer cannot reach the provider.
        // The claim still runs first, which is the point of this test.
        let (hub, exchange) = CallbackHub::new(Weak::new());
        hub.enqueue_tool(tool_request("callback-1"), json!(1), "call-1".to_owned())
            .expect("the first call is admitted");
        let duplicate = hub
            .enqueue_tool(tool_request("callback-2"), json!(2), "call-1".to_owned())
            .expect_err("an outstanding call id is refused");
        assert_eq!(
            duplicate.diagnostic().code(),
            "swallowtail.codex.app_server.callback_provider_id_reused"
        );

        let response = CallbackResponse::new(
            CallbackId::new("callback-1").expect("callback id is valid"),
            RuntimeTurnId::new("turn-callback").expect("turn id is valid"),
            CallbackResult::Success(CallbackPayload::new(b"ok".to_vec(), 64).expect("bounded")),
        );
        let responder = exchange.responder();
        let answered = futures_executor::block_on(responder.respond(response));
        assert!(answered.is_err(), "no connection can carry the answer");

        hub.enqueue_tool(tool_request("callback-3"), json!(3), "call-1".to_owned())
            .expect("an answered call id is released for a new callback");
    }

    #[test]
    fn consumer_failure_becomes_a_provider_tool_failure() {
        let (result, invalid) = provider_result(
            &PendingCallbackKind::DynamicTool,
            &CallbackResult::Failure {
                kind: CallbackFailureKind::ConsumerFailed,
                detail: Some(
                    CallbackPayload::new(b"bounded failure".to_vec(), 64)
                        .expect("payload is bounded"),
                ),
            },
        )
        .unwrap();

        assert!(!invalid);
        assert_eq!(result["success"], false);
        assert_eq!(result["contentItems"][0]["text"], "bounded failure");
    }

    #[test]
    fn non_text_success_is_rejected_without_forwarding_raw_bytes() {
        let (result, invalid) = provider_result(
            &PendingCallbackKind::DynamicTool,
            &CallbackResult::Success(
                CallbackPayload::new(vec![0xff], 1).expect("payload is bounded"),
            ),
        )
        .unwrap();

        assert!(invalid);
        assert_eq!(result["success"], false);
        assert_eq!(
            result["contentItems"][0]["text"],
            "Callback result was not valid text"
        );
    }
}
