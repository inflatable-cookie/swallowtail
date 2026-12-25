use super::{
    LifecycleNotification, MAX_RETAINED_LIFECYCLE_NOTIFICATIONS, RpcConnection, failure,
    line_too_large, malformed_inbound,
};
use crate::limits::MAX_STDOUT_LINE_BYTES;
use crate::safe_excerpt::{normalized_ascii, sanitize_stderr};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::Poll;
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, DebugObservation, DebugObservationKind, RuntimeFailure,
    TerminalStatus,
};
impl RpcConnection {
    pub(crate) async fn pump(self: Arc<Self>) {
        // Race the entire pump lifecycle (stdout reads, pump-owned dispatch
        // writes, protocol-error force-stop, and process wait) against the
        // abort signal so a refused stop can never strand the pump task on any
        // pending host future.
        let aborted = {
            let mut body = std::pin::pin!(self.pump_body());
            std::future::poll_fn(|context| {
                if self.pump_stop.poll_stopped(context).is_ready() {
                    return Poll::Ready(true);
                }
                match body.as_mut().poll(context) {
                    Poll::Ready(()) => Poll::Ready(false),
                    Poll::Pending => Poll::Pending,
                }
            })
            .await
        };
        if aborted {
            self.finish_pump_aborted();
        }
    }

    async fn pump_body(&self) {
        let mut sink = RpcPumpSink {
            connection: self,
            pending_bytes: Vec::new(),
        };
        let end =
            swallowtail_runtime::run_line_pump(self.process.as_ref(), &mut sink, |_| {}).await;
        self.finish_pump(end.exit.is_ok(), end.failure);
    }

    fn finish_pump_aborted(&self) {
        self.finish_pump(false, None);
    }

    fn finish_pump(&self, exit_ok: bool, protocol_failure: Option<RuntimeFailure>) {
        {
            // Setting `closed` under the pending lock orders it against
            // request registration: a request either lands before this drain
            // or observes the closed flag and is refused.
            let _pending = self.pending.lock_unpoisoned();
            self.closed.store(true, Ordering::SeqCst);
        }
        let cleanup = if exit_ok {
            CleanupOutcome::Clean
        } else {
            CleanupOutcome::Failed(SafeDiagnostic::new(
                "swallowtail.codex.app_server.process_cleanup_failed",
                "Codex app-server process cleanup failed",
            ))
        };
        *self.cleanup.lock_unpoisoned() = Some(cleanup.clone());

        let terminal = if self.session_cancelled.load(Ordering::SeqCst) {
            TerminalStatus::Cancelled
        } else if let Some(error) = &protocol_failure {
            TerminalStatus::RuntimeFailed(self.protocol_terminal(error))
        } else if !self.closing.load(Ordering::SeqCst) {
            TerminalStatus::HostFailed(SafeDiagnostic::new(
                "swallowtail.codex.app_server.connection_ended",
                "Codex app-server connection ended unexpectedly",
            ))
        } else {
            TerminalStatus::Cancelled
        };
        if let Some(turn) = self.active_turn.lock_unpoisoned().take() {
            turn.finish_on_pump_end(terminal, cleanup);
        } else if self.strict_turn_observation()
            && let Some(error) = protocol_failure
        {
            self.record_idle_protocol_failure(error);
        }
        self.fail_pending(failure(
            "swallowtail.codex.app_server.connection_ended",
            "Codex app-server connection ended",
        ));
    }

    pub(crate) async fn dispatch(&self, line: &[u8]) -> Result<(), RuntimeFailure> {
        if line.iter().all(u8::is_ascii_whitespace) {
            return Ok(());
        }
        let message: Value = serde_json::from_slice(line).map_err(|_| {
            self.record_inbound_decode_failure();
            malformed_inbound()
        })?;
        if let Some(id_value) = message.get("id") {
            if message.get("method").is_some() {
                return self.dispatch_server_request(&message).await;
            }
            let id = id_value.as_u64().ok_or_else(malformed_inbound)?;
            if self.ignored_responses.lock_unpoisoned().remove(&id) {
                return Ok(());
            }
            let sender = self.pending.lock_unpoisoned().remove(&id).ok_or_else(|| {
                failure(
                    "swallowtail.codex.app_server.unknown_response",
                    "Codex app-server returned an unknown response id",
                )
            })?;
            let response = if message.get("error").is_some() {
                Err(failure(
                    "swallowtail.codex.app_server.request_failed",
                    "Codex app-server rejected a request",
                ))
            } else {
                message.get("result").cloned().ok_or_else(malformed_inbound)
            };
            sender.complete(response);
            return Ok(());
        }
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(malformed_inbound)?;
        #[cfg(unix)]
        if method == "skills/changed" {
            // Even a malformed notification can only invalidate evidence.
            self.skills_generation.fetch_add(1, Ordering::SeqCst);
        }
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let active_turn = if method == "account/updated" {
            self.record_account_updated_and_active_turn(&params)
        } else {
            self.active_turn.lock_unpoisoned().clone()
        };
        if self.strict_turn_observation()
            && method == "turn/completed"
            && self.try_consume_retained_turn_completed(&params)?
        {
            if let Some(turn) = active_turn
                && turn.is_finished()
            {
                self.clear_active_turn(&turn);
            }
            return Ok(());
        }
        if let Some(turn) = active_turn {
            if self.strict_turn_observation() && method == "turn/completed" && turn.is_finished() {
                return Err(crate::turn_state::unexpected_terminal_notification());
            }
            turn.handle_notification(method, &params)?;
            self.reject_abandoned_callbacks(turn.abandon_invalidated_native_approvals())
                .await?;
            if turn.is_finished() {
                if self.strict_turn_observation()
                    && method == "turn/completed"
                    && turn.wire_terminal_observed()
                    && let (Some(thread_id), Some(turn_id)) = (
                        params.get("threadId").and_then(Value::as_str),
                        params
                            .get("turn")
                            .and_then(|turn_obj| turn_obj.get("id"))
                            .and_then(Value::as_str),
                    )
                {
                    self.record_wire_terminal_observed(thread_id, turn_id);
                }
                self.reject_abandoned_callbacks(turn.take_abandoned_provider_requests())
                    .await?;
                self.clear_active_turn(&turn);
            }
        } else if let Some(notification) = LifecycleNotification::from_message(method, &params) {
            let mut retained = self.lifecycle_notifications.lock_unpoisoned();
            if retained.len() >= MAX_RETAINED_LIFECYCLE_NOTIFICATIONS {
                retained.pop_front();
            }
            retained.push_back(notification);
        } else if self.strict_turn_observation() {
            if method == "turn/completed" {
                return Err(crate::turn_state::unexpected_terminal_notification());
            } else if method == "model/rerouted"
                || (method == "error" && params.get("turnId").is_some())
            {
                return Err(crate::turn_state::unexpected_turn_notification());
            }
        }
        Ok(())
    }

    async fn dispatch_server_request(&self, message: &Value) -> Result<(), RuntimeFailure> {
        let id = message.get("id").ok_or_else(malformed_inbound)?;
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(malformed_inbound)?;
        let turn = self.active_turn.lock_unpoisoned().clone().ok_or_else(|| {
            failure(
                "swallowtail.codex.app_server.callback_without_turn",
                "Codex app-server requested a callback without an active turn",
            )
        });
        let turn = match turn {
            Ok(turn) => turn,
            Err(error) => {
                self.reject_server_request(id, -32602, "Dynamic tool callback rejected")
                    .await?;
                return Err(error);
            }
        };
        let params = match message.get("params") {
            Some(params) => params,
            None => {
                self.reject_server_request(id, -32602, "Dynamic tool callback rejected")
                    .await?;
                return Err(malformed_inbound());
            }
        };
        let callback_id = self.allocate_callback_id(turn.runtime_id());
        if method == "item/tool/call" {
            if let Err(error) = turn.handle_tool_call(id.clone(), params, callback_id) {
                self.reject_server_request(id, -32602, "Dynamic tool callback rejected")
                    .await?;
                if turn.is_stopping() {
                    return Ok(());
                }
                return Err(error);
            }
            return Ok(());
        }

        let disposition = match turn.handle_provider_request(id, method, params, callback_id) {
            Ok(disposition) => disposition,
            Err(error) => {
                self.reject_server_request(id, -32601, "Client callback unsupported")
                    .await?;
                if turn.is_stopping() {
                    return Ok(());
                }
                return Err(error);
            }
        };
        let crate::turn_state::ProviderRequestDisposition::Observed(observation) = disposition
        else {
            return Ok(());
        };
        self.reject_server_request(id, -32001, "Provider request observed; turn stopped")
            .await?;
        self.request_without_waiting(
            "turn/interrupt",
            serde_json::json!({
                "threadId": params["threadId"].clone(),
                "turnId": params["turnId"].clone()
            }),
        )
        .await?;
        turn.finish(
            TerminalStatus::ProviderRequestObserved(observation),
            CleanupOutcome::NotApplicable,
        );
        self.clear_active_turn(&turn);
        Ok(())
    }

    pub(super) async fn reject_server_request(
        &self,
        id: &Value,
        code: i64,
        message: &str,
    ) -> Result<(), RuntimeFailure> {
        self.write_message(&serde_json::json!({
            "id": id,
            "error": {
                "code": code,
                "message": message
            }
        }))
        .await
    }

    fn fail_pending(&self, error: RuntimeFailure) {
        let pending = std::mem::take(&mut *self.pending.lock_unpoisoned());
        for (_, sender) in pending {
            sender.complete(Err(error.clone()));
        }
    }

    fn record_stderr(&self, bytes: &[u8]) {
        self.stderr_tail.lock_unpoisoned().append(bytes);
    }

    fn protocol_terminal(&self, error: &RuntimeFailure) -> SafeDiagnostic {
        let diagnostic = error.diagnostic();
        let tail = self.stderr_tail.lock_unpoisoned().take();
        // The stderr tail is raw provider output: it goes only to the opt-in
        // debug observer, never into the public diagnostic.
        if let Some(excerpt) = sanitize_stderr(&tail, false) {
            self.services.emit_debug_observation(
                &DebugObservation::new(
                    DebugObservationKind::StderrRing,
                    format!("stderr={excerpt}"),
                )
                .with_route("codex.app_server")
                .with_stage("rpc.pump.protocol_terminal")
                .with_correlated_code(diagnostic.code()),
            );
        }
        diagnostic.clone()
    }

    fn emit_malformed_inbound_debug(&self, error: &RuntimeFailure, line: &[u8]) {
        let diagnostic = error.diagnostic();
        if !matches!(
            diagnostic.code(),
            "swallowtail.codex.app_server.malformed_notification"
                | "swallowtail.codex.app_server.malformed_message"
        ) {
            return;
        }
        let method = match serde_json::from_slice::<Value>(line) {
            Ok(message) => message
                .get("method")
                .and_then(Value::as_str)
                .map_or_else(|| "<absent>".to_owned(), bounded_method),
            Err(_) => "<unparseable>".to_owned(),
        };
        let excerpt = sanitize_stderr(line, false).unwrap_or_else(|| "<empty>".to_owned());
        self.services.emit_debug_observation(
            &DebugObservation::new(
                DebugObservationKind::WireInbound,
                format!("method={method}"),
            )
            .with_route("codex.app_server")
            .with_stage("rpc.pump.inbound")
            .with_correlated_code(diagnostic.code()),
        );
        self.services.emit_debug_observation(
            &DebugObservation::new(
                DebugObservationKind::ProtocolParse,
                format!("method={method}; excerpt={excerpt}"),
            )
            .with_route("codex.app_server")
            .with_stage("rpc.pump.inbound")
            .with_correlated_code(diagnostic.code()),
        );
    }
}

const MAX_METHOD_CHARS: usize = 64;

fn with_inbound_context(error: RuntimeFailure, line: &[u8]) -> RuntimeFailure {
    let diagnostic = error.diagnostic();
    if !matches!(
        diagnostic.code(),
        "swallowtail.codex.app_server.malformed_notification"
            | "swallowtail.codex.app_server.malformed_message"
    ) {
        return error;
    }
    let method = match serde_json::from_slice::<Value>(line) {
        Ok(message) => message
            .get("method")
            .and_then(Value::as_str)
            .map_or_else(|| "<absent>".to_owned(), bounded_method),
        Err(_) => "<unparseable>".to_owned(),
    };
    // The public message carries the bounded method name only; the raw line is
    // kept for the opt-in debug observer.
    RuntimeFailure::new(
        SafeDiagnostic::new(
            diagnostic.code(),
            format!("{} (method `{method}`)", diagnostic.message()),
        )
        .with_failure_classification(diagnostic.failure_classification()),
    )
}

fn bounded_method(method: &str) -> String {
    let normalized = normalized_ascii(method.as_bytes());
    let mut bounded: String = normalized.chars().take(MAX_METHOD_CHARS).collect();
    if normalized.chars().count() > MAX_METHOD_CHARS {
        bounded.push_str("...");
    }
    bounded
}

/// Feeds one app-server's stdout through line framing into request dispatch.
struct RpcPumpSink<'a> {
    connection: &'a RpcConnection,
    /// The trailing partial line held between chunks.
    pending_bytes: Vec<u8>,
}

impl RpcPumpSink<'_> {
    async fn dispatch_line(&self, line: &[u8]) -> Result<(), RuntimeFailure> {
        match self.connection.dispatch(line).await {
            Ok(()) => Ok(()),
            Err(error) => {
                let error = with_inbound_context(error, line);
                self.connection.emit_malformed_inbound_debug(&error, line);
                Err(error)
            }
        }
    }
}

impl swallowtail_runtime::PumpSink for RpcPumpSink<'_> {
    fn stdout<'a>(&'a mut self, bytes: &'a [u8]) -> BoxFuture<'a, Result<(), RuntimeFailure>> {
        Box::pin(async move {
            let mut lines = Vec::new();
            let scanned = swallowtail_runtime::scan_lines(
                &mut self.pending_bytes,
                bytes,
                MAX_STDOUT_LINE_BYTES,
                line_too_large,
                |line| {
                    lines.push(swallowtail_runtime::strip_carriage_return(line).to_vec());
                    Ok(())
                },
            );
            // Every line that completed before an oversized line is
            // dispatched in arrival order, so the framing bound is the only
            // thing that ends a chunk early.
            for line in lines {
                self.dispatch_line(&line).await?;
            }
            scanned
        })
    }

    fn stderr(&mut self, bytes: &[u8]) {
        self.connection.record_stderr(bytes);
    }

    fn finish(&mut self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        Box::pin(async move {
            if self.pending_bytes.is_empty() {
                return Ok(());
            }
            let line = std::mem::take(&mut self.pending_bytes);
            self.dispatch_line(&line).await
        })
    }
}
