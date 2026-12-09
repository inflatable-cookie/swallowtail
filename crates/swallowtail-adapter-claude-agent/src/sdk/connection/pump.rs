use super::{CommandResult, SdkConnection};
use crate::sdk::failure::{failure, protocol_failure};
use crate::sdk::turn::AdmissionDisposition;
use crate::sdk::wire::{
    ClaudeAgentSdkDecoder, ClaudeAgentSdkDiagnostic, ClaudeAgentSdkDiagnosticEvidence,
    ClaudeAgentSdkRecord, ClaudeAgentSdkToolDecision,
};
use serde_json::json;
use std::sync::Arc;
use swallowtail_runtime::{
    BoxFuture, DebugObservation, DebugObservationKind, PumpSink, RuntimeFailure, run_line_pump,
};

/// Decodes one sidecar's stdout into records and dispatches them.
struct SdkPumpSink<'a> {
    connection: &'a Arc<SdkConnection>,
    decoder: ClaudeAgentSdkDecoder,
}

impl PumpSink for SdkPumpSink<'_> {
    fn stdout<'a>(&'a mut self, bytes: &'a [u8]) -> BoxFuture<'a, Result<(), RuntimeFailure>> {
        Box::pin(async move {
            let records = match self.decoder.push(bytes) {
                Ok(records) => records,
                Err(_) => {
                    let error = protocol_failure();
                    self.connection
                        .emit_protocol_debug(&error, "sdk.pump.decode");
                    return Err(error);
                }
            };
            for record in records {
                if let Err(error) = self.connection.dispatch(record).await {
                    self.connection
                        .emit_protocol_debug(&error, "sdk.pump.dispatch");
                    return Err(error);
                }
            }
            Ok(())
        })
    }

    // Sidecar stderr is retained only in a bounded host-owned tail. It is
    // sanitized when attached to the terminal diagnostic and never enters the
    // wire or debug payload.
    fn stderr(&mut self, bytes: &[u8]) {
        self.connection.record_stderr(bytes);
    }

    fn read_failed(&mut self, error: &RuntimeFailure) {
        self.connection.emit_protocol_debug(error, "sdk.pump.read");
    }

    fn finish(&mut self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let decoder = std::mem::replace(&mut self.decoder, ClaudeAgentSdkDecoder::new());
        let result = if decoder.finish().is_err() {
            let error = protocol_failure();
            self.connection
                .emit_protocol_debug(&error, "sdk.pump.finish");
            Err(error)
        } else {
            Ok(())
        };
        Box::pin(async move { result })
    }
}

impl SdkConnection {
    /// Drains the sidecar stdout wire until it ends or fails, then joins the
    /// sidecar process and records whether its exit was actually observed.
    pub(crate) async fn pump(self: Arc<Self>) {
        let mut sink = SdkPumpSink {
            connection: &self,
            decoder: ClaudeAgentSdkDecoder::new(),
        };
        let end = run_line_pump(self.process.as_ref(), &mut sink, |observed| {
            let error = observed.cloned().unwrap_or_else(|| {
                failure(
                    "swallowtail.claude-agent.sdk.connection_ended",
                    "Claude Agent SDK sidecar connection ended",
                )
            });
            let error = self.terminal_error_with_stderr(error);
            // No response can arrive after this pump has ended. Close command
            // admission and resolve existing waiters before force-stop or
            // process wait can suspend, so cleanup cannot wait on a dead
            // reader.
            self.fail_connection(&error);
        })
        .await;
        // An observed exit is the only evidence of exit, and it carries the
        // host's own owned-tree completion evidence. A wait failure records no
        // exit at all, never a clean stop.
        *self.exit.lock().expect("SDK sidecar exit lock poisoned") = end.exit.ok();
    }

    async fn dispatch(
        self: &Arc<Self>,
        record: ClaudeAgentSdkRecord,
    ) -> Result<(), RuntimeFailure> {
        match record {
            ClaudeAgentSdkRecord::Response(response) => {
                let mut pending_commands = self
                    .pending
                    .lock()
                    .expect("SDK sidecar pending lock poisoned");
                let pending = pending_commands.get(&response.id).ok_or_else(|| {
                    failure(
                        "swallowtail.claude-agent.sdk.response_unknown",
                        "Claude Agent SDK sidecar returned an unknown command response",
                    )
                })?;
                if pending.command.as_str() != response.command {
                    return Err(failure(
                        "swallowtail.claude-agent.sdk.response_command_mismatch",
                        "Claude Agent SDK sidecar response command did not match its request",
                    ));
                }
                let pending = pending_commands
                    .remove(&response.id)
                    .expect("validated SDK sidecar pending command exists");
                drop(pending_commands);
                pending.sender.complete(Ok(CommandResult {
                    success: response.success,
                    data: response.data,
                    failure_code: response.failure_code,
                    original_failure_code: response.original_failure_code,
                }));
                Ok(())
            }
            ClaudeAgentSdkRecord::Event(event) => self.dispatch_turn_event(event),
            ClaudeAgentSdkRecord::Callback(callback) => {
                let active = self
                    .active_turn
                    .lock()
                    .expect("SDK sidecar active lock poisoned")
                    .clone();
                match active {
                    Some(turn) => match turn.handle_admission(
                        &callback.id,
                        &callback.tool_name,
                        callback.bash_command.as_ref(),
                    )? {
                        AdmissionDisposition::Delegated => Ok(()),
                        // The turn ended before this request was read. The
                        // sidecar had already written it, so it is denied on
                        // the wire - the same fail-closed answer - and the
                        // transport stays usable for the interrupt and close
                        // that follow.
                        AdmissionDisposition::RacedTurnEnd => {
                            let _ = self
                                .respond_admission(&callback.id, ClaudeAgentSdkToolDecision::Deny)
                                .await;
                            Ok(())
                        }
                    },
                    // No turn at all is the same race one step later: the turn
                    // the request belonged to has already been closed. There is
                    // nothing to admit against, so it is denied.
                    None => {
                        let _ = self
                            .respond_admission(&callback.id, ClaudeAgentSdkToolDecision::Deny)
                            .await;
                        Ok(())
                    }
                }
            }
            ClaudeAgentSdkRecord::Terminal(terminal) => {
                Err(crate::sdk::failure::terminal_failure(terminal.code))
            }
            // Diagnostics are bounded, redacted, and observation-only.
            ClaudeAgentSdkRecord::Diagnostic(diagnostic) => {
                self.emit_diagnostic_debug(diagnostic);
                Ok(())
            }
        }
    }

    fn emit_diagnostic_debug(&self, diagnostic: ClaudeAgentSdkDiagnostic) {
        match diagnostic.code.as_str() {
            "supported_model_rejected" => self.emit_model_qualification_debug(diagnostic),
            "sdk_version_mismatch" => self.emit_sdk_identity_debug(diagnostic),
            _ => {}
        }
    }

    fn emit_model_qualification_debug(&self, diagnostic: ClaudeAgentSdkDiagnostic) {
        if diagnostic.code != "supported_model_rejected" {
            return;
        }
        let Some(ClaudeAgentSdkDiagnosticEvidence::ModelQualification(evidence)) =
            diagnostic.evidence
        else {
            return;
        };
        let detail = json!({
            "requestedModel": evidence.requested_model,
            "effectiveModel": evidence.effective_model,
            "catalogueSize": evidence.catalogue_size,
            "catalogueDigest": evidence.catalogue_digest,
            "requestedMembership": evidence.requested_membership,
            "effectiveMembership": evidence.effective_membership,
            "querySource": evidence.query_source,
            "phase": evidence.phase,
            "declaredSdkVersion": evidence.declared_sdk_version,
            "loadedSdkVersion": evidence.loaded_sdk_version,
            "nativeVersion": evidence.native_version,
        })
        .to_string();
        self.services.emit_debug_observation(
            &DebugObservation::new(DebugObservationKind::InterfaceVersion, detail)
                .with_route("claude-agent.sdk")
                .with_stage("first-turn-model-qualification")
                .with_correlated_code("supported_model_rejected"),
        );
    }

    fn emit_sdk_identity_debug(&self, diagnostic: ClaudeAgentSdkDiagnostic) {
        if diagnostic.code != "sdk_version_mismatch" {
            return;
        }
        let Some(ClaudeAgentSdkDiagnosticEvidence::SdkIdentity(evidence)) = diagnostic.evidence
        else {
            return;
        };
        let detail = json!({
            "declaredSdkPackage": evidence.declared_sdk_package,
            "declaredSdkVersion": evidence.declared_sdk_version,
            "loadedSdkPackage": evidence.loaded_sdk_package,
            "loadedSdkVersion": evidence.loaded_sdk_version,
        })
        .to_string();
        self.services.emit_debug_observation(
            &DebugObservation::new(DebugObservationKind::InterfaceVersion, detail)
                .with_route("claude-agent.sdk")
                .with_stage("open-sdk-identity")
                .with_correlated_code("sdk_version_mismatch"),
        );
    }
}
