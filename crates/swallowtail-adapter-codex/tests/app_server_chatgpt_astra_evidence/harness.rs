//! TEST-ONLY SIMULATION HARNESS: isolated offline JSON-RPC driver for the
//! proposed trusted ChatGPT account and `gpt-6.3-astra` opt-in.
//!
//! Intentionally does NOT import or modify `tests/support/app_server.rs`
//! (owned by #433) or `src/selection*` (owned by #432). Records every outbound
//! JSON-RPC request `(method, params)` so tests verify schema-valid payloads,
//! zero prompt effects on preflight failure, active-turn event binding,
//! same-account continuity across preflight RPCs, and zero fallback retries.

use super::astra::{
    AstraPreflightError, AstraSelectionRequest, AstraTurnFailure, CatalogMembershipEvidence,
    classify_reroute, classify_turn_error, verify_catalog_membership,
    verify_effective_thread_binding,
};
use super::identity::{
    AccountGateError, AccountUpdatedDisposition, TrustedChatgptPolicy, VerifiedChatgptIdentity,
    classify_account_updated, verify_account_preflight, verify_resume_drift,
};
use super::protocol::{
    DEFAULT_OPENAI_PROVIDER, FIXTURE_WORKSPACE_CWD, METHOD_ACCOUNT_READ, METHOD_ACCOUNT_UPDATED,
    METHOD_CONFIG_READ, METHOD_ERROR, METHOD_GET_AUTH_STATUS, METHOD_ITEM_COMPLETED,
    METHOD_MODEL_LIST, METHOD_MODEL_REROUTED, METHOD_THREAD_RESUME, METHOD_THREAD_START,
    METHOD_TURN_COMPLETED, METHOD_TURN_START, WireAccountUpdatedNotification,
    WireConfigReadResponse, WireDecodeError, WireGetAccountResponse, WireGetAuthStatusResponse,
    WireItemCompletedNotification, WireModelListResponse, WireModelReroutedNotification,
    WireThreadEffectiveResponse, WireTurnCompletedNotification, WireTurnError,
    WireTurnStartResponse,
};
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum SimulationError {
    WireDecode(WireDecodeError),
    Account(AccountGateError),
    AstraPreflight(AstraPreflightError),
    AstraTurn(AstraTurnFailure),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct RecordedRequest {
    pub(super) method: String,
    pub(super) params: Value,
}

/// Scripted offline JSON-RPC server (test-only simulation).
pub(super) struct ScriptedEvidenceServer {
    config_read_responses: VecDeque<Value>,
    auth_status_responses: VecDeque<Option<Value>>,
    account_read_responses: VecDeque<Value>,
    model_list_responses: VecDeque<Value>,
    thread_start_responses: VecDeque<Value>,
    thread_resume_responses: VecDeque<Value>,
    interleaved_updates_between_auth_and_account: VecDeque<Vec<Value>>,
    turn_scripts: VecDeque<(Value, Vec<Value>)>,
    dispatched_requests: Vec<RecordedRequest>,
    turn_start_prompts: Vec<String>,
}

impl ScriptedEvidenceServer {
    pub(super) fn new(
        config_read: Value,
        auth_status: Option<Value>,
        account_read: Value,
        model_list: Value,
        thread_start: Value,
    ) -> Self {
        Self {
            config_read_responses: VecDeque::from([config_read]),
            auth_status_responses: VecDeque::from([auth_status]),
            account_read_responses: VecDeque::from([account_read]),
            model_list_responses: VecDeque::from([model_list]),
            thread_start_responses: VecDeque::from([thread_start]),
            thread_resume_responses: VecDeque::new(),
            interleaved_updates_between_auth_and_account: VecDeque::new(),
            turn_scripts: VecDeque::new(),
            dispatched_requests: Vec::new(),
            turn_start_prompts: Vec::new(),
        }
    }

    pub(super) fn push_config_read(&mut self, response: Value) {
        self.config_read_responses.push_back(response);
    }

    pub(super) fn push_auth_status(&mut self, response: Option<Value>) {
        self.auth_status_responses.push_back(response);
    }

    pub(super) fn push_account_read(&mut self, response: Value) {
        self.account_read_responses.push_back(response);
    }

    pub(super) fn push_thread_resume(&mut self, response: Value) {
        self.thread_resume_responses.push_back(response);
    }

    pub(super) fn push_interleaved_updates_between_auth_and_account(
        &mut self,
        notifications: Vec<Value>,
    ) {
        self.interleaved_updates_between_auth_and_account
            .push_back(notifications);
    }

    fn take_interleaved_updates_between_auth_and_account(&mut self) -> Vec<Value> {
        self.interleaved_updates_between_auth_and_account
            .pop_front()
            .unwrap_or_default()
    }

    pub(super) fn push_turn(&mut self, turn_start_response: Value, notifications: Vec<Value>) {
        self.turn_scripts
            .push_back((turn_start_response, notifications));
    }

    pub(super) fn dispatched_requests(&self) -> &[RecordedRequest] {
        &self.dispatched_requests
    }

    pub(super) fn dispatched_methods(&self) -> Vec<&str> {
        self.dispatched_requests
            .iter()
            .map(|req| req.method.as_str())
            .collect()
    }

    pub(super) fn turn_start_count(&self) -> usize {
        self.turn_start_prompts.len()
    }

    pub(super) fn has_prompt_effect(&self) -> bool {
        !self.turn_start_prompts.is_empty()
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        self.dispatched_requests.push(RecordedRequest {
            method: method.to_owned(),
            params,
        });
        match method {
            METHOD_CONFIG_READ => self
                .config_read_responses
                .pop_front()
                .expect("scripted config/read response available"),
            METHOD_ACCOUNT_READ => self
                .account_read_responses
                .pop_front()
                .expect("scripted account/read response available"),
            METHOD_MODEL_LIST => self
                .model_list_responses
                .pop_front()
                .expect("scripted model/list response available"),
            METHOD_THREAD_START => self
                .thread_start_responses
                .pop_front()
                .expect("scripted thread/start response available"),
            METHOD_THREAD_RESUME => self
                .thread_resume_responses
                .pop_front()
                .expect("scripted thread/resume response available"),
            other => panic!("unexpected scripted RPC method {other}"),
        }
    }

    fn call_auth_status(&mut self, params: Value) -> Option<Value> {
        self.dispatched_requests.push(RecordedRequest {
            method: METHOD_GET_AUTH_STATUS.to_owned(),
            params,
        });
        self.auth_status_responses
            .pop_front()
            .expect("scripted getAuthStatus response available")
    }

    fn start_turn(&mut self, params: Value, prompt: &str) -> (Value, Vec<Value>) {
        self.dispatched_requests.push(RecordedRequest {
            method: METHOD_TURN_START.to_owned(),
            params,
        });
        self.turn_start_prompts.push(prompt.to_owned());
        self.turn_scripts
            .pop_front()
            .expect("scripted turn response and notifications available")
    }
}

/// Active simulated trusted session holding pinned non-PII identity and
/// effective model/effort binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SimulatedTrustedSession {
    pub(super) thread_id: String,
    pub(super) identity: VerifiedChatgptIdentity,
    pub(super) catalog_evidence: CatalogMembershipEvidence,
    pub(super) effective_model: String,
    pub(super) effective_effort: Option<String>,
    pending_reverify: bool,
    invalidated: Option<AccountGateError>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SimulatedTurnOutput {
    pub(super) turn_id: String,
    pub(super) effective_model: String,
    pub(super) text: String,
}

impl SimulatedTrustedSession {
    /// Reads `config/read` -> `getAuthStatus` -> `account/read` and fails closed
    /// if any interleaved `account/updated` arrived between `getAuthStatus` and
    /// `account/read`, breaking same-account continuity across the two RPCs.
    fn read_coherent_account_snapshot(
        server: &mut ScriptedEvidenceServer,
        policy: &TrustedChatgptPolicy,
    ) -> Result<VerifiedChatgptIdentity, SimulationError> {
        let config_raw = server.call(
            METHOD_CONFIG_READ,
            json!({
                "includeLayers": false,
                "cwd": FIXTURE_WORKSPACE_CWD,
            }),
        );
        let config =
            WireConfigReadResponse::from_value(&config_raw).map_err(SimulationError::WireDecode)?;

        let auth_status = match server.call_auth_status(json!({
            "includeToken": false,
            "refreshToken": false,
        })) {
            Some(raw) => Some(
                WireGetAuthStatusResponse::from_value(&raw).map_err(SimulationError::WireDecode)?,
            ),
            None => None,
        };

        let interleaved = server.take_interleaved_updates_between_auth_and_account();

        let account_raw = server.call(
            METHOD_ACCOUNT_READ,
            json!({
                "refreshToken": false,
            }),
        );
        let account_read = WireGetAccountResponse::from_value(&account_raw)
            .map_err(SimulationError::WireDecode)?;

        if interleaved
            .iter()
            .any(|env| env.get("method").and_then(Value::as_str) == Some(METHOD_ACCOUNT_UPDATED))
        {
            return Err(SimulationError::Account(
                AccountGateError::AccountSwitched {
                    detail: "interleaved account/updated between getAuthStatus and account/read broke same-account continuity",
                },
            ));
        }

        verify_account_preflight(policy, &config, auth_status.as_ref(), &account_read)
            .map_err(SimulationError::Account)
    }

    /// Opens a new trusted session:
    /// `config/read` -> `getAuthStatus(includeToken=false, refreshToken=false)`
    /// -> `account/read(refreshToken=false)` -> `model/list` -> `thread/start`.
    /// Fails closed before `thread/start` or `turn/start` on any gate violation
    /// or interleaved `account/updated` between `getAuthStatus` and `account/read`.
    pub(super) fn open(
        server: &mut ScriptedEvidenceServer,
        policy: &TrustedChatgptPolicy,
        selection: &AstraSelectionRequest,
    ) -> Result<Self, SimulationError> {
        let identity = Self::read_coherent_account_snapshot(server, policy)?;

        let catalog_raw = server.call(
            METHOD_MODEL_LIST,
            json!({
                "includeHidden": false,
            }),
        );
        let catalog =
            WireModelListResponse::from_value(&catalog_raw).map_err(SimulationError::WireDecode)?;
        let catalog_evidence = verify_catalog_membership(selection, &catalog)
            .map_err(SimulationError::AstraPreflight)?;

        let thread_raw = server.call(
            METHOD_THREAD_START,
            json!({
                "model": selection.model,
                "modelProvider": DEFAULT_OPENAI_PROVIDER,
                "cwd": FIXTURE_WORKSPACE_CWD,
            }),
        );
        let thread = WireThreadEffectiveResponse::from_value(&thread_raw)
            .map_err(SimulationError::WireDecode)?;
        verify_effective_thread_binding(selection, &thread)
            .map_err(SimulationError::AstraPreflight)?;

        Ok(Self {
            thread_id: thread.thread_id,
            identity,
            catalog_evidence,
            effective_model: thread.model,
            effective_effort: thread.reasoning_effort,
            pending_reverify: false,
            invalidated: None,
        })
    }

    /// Resumes a previously pinned trusted session with client-side drift checks
    /// (`config/read` -> `getAuthStatus` -> `account/read` -> `thread/resume`),
    /// including exact pinned `threadId` verification.
    pub(super) fn resume(
        &self,
        server: &mut ScriptedEvidenceServer,
        selection: &AstraSelectionRequest,
    ) -> Result<Self, SimulationError> {
        let unpinned_policy = TrustedChatgptPolicy::cached_chatgpt_only();
        let resumed_identity = Self::read_coherent_account_snapshot(server, &unpinned_policy)?;

        let thread_raw = server.call(
            METHOD_THREAD_RESUME,
            json!({
                "threadId": self.thread_id,
                "model": selection.model,
                "modelProvider": DEFAULT_OPENAI_PROVIDER,
            }),
        );
        let thread = WireThreadEffectiveResponse::from_value(&thread_raw)
            .map_err(SimulationError::WireDecode)?;

        verify_resume_drift(
            &self.thread_id,
            &self.identity,
            &resumed_identity,
            &self.effective_model,
            self.effective_effort.as_deref(),
            &thread,
        )
        .map_err(SimulationError::Account)?;

        verify_effective_thread_binding(selection, &thread)
            .map_err(SimulationError::AstraPreflight)?;

        Ok(Self {
            thread_id: thread.thread_id,
            identity: resumed_identity,
            catalog_evidence: self.catalog_evidence.clone(),
            effective_model: thread.model,
            effective_effort: thread.reasoning_effort,
            pending_reverify: false,
            invalidated: None,
        })
    }

    /// Delivers an `account/updated` notification to the session.
    ///
    /// Fail-closed: if the notification cannot be decoded, account certainty is
    /// lost immediately and the session is invalidated BEFORE propagating the
    /// decode error so no subsequent turn can dispatch under stale identity.
    pub(super) fn on_account_updated(&mut self, envelope: &Value) -> Result<(), SimulationError> {
        let method = envelope
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(method, METHOD_ACCOUNT_UPDATED);
        let params = envelope.get("params").unwrap_or(&Value::Null);
        let notification = match WireAccountUpdatedNotification::from_value(params) {
            Ok(notification) => notification,
            Err(decode_err) => {
                self.invalidated = Some(AccountGateError::AccountSwitched {
                    detail: "malformed or unsupported account/updated notification invalidated account certainty",
                });
                return Err(SimulationError::WireDecode(decode_err));
            }
        };
        match classify_account_updated(&notification) {
            AccountUpdatedDisposition::ReverifyViaAccountRead => {
                self.pending_reverify = true;
            }
            AccountUpdatedDisposition::FailClosed(error) => {
                self.invalidated = Some(error);
            }
        }
        Ok(())
    }

    /// Runs one turn on the verified session.
    ///
    /// - Fails closed BEFORE `turn/start` if the session was invalidated or if
    ///   re-verification observes drift or an interleaved account switch.
    /// - Binds `item/completed`, `error`, `model/rerouted`, and `turn/completed`
    ///   strictly to `(self.thread_id, active_turn_id)` returned by `turn/start`.
    /// - Always scans remaining queued `account/updated` notifications and
    ///   revokes account certainty on any turn-frame decode failure.
    /// - Requires a matching `turn/completed(status="completed")` before
    ///   releasing output.
    /// - Never presents rerouted output as requested and never retries fallback.
    pub(super) fn run_turn(
        &mut self,
        server: &mut ScriptedEvidenceServer,
        prompt: &str,
    ) -> Result<SimulatedTurnOutput, SimulationError> {
        if let Some(error) = &self.invalidated {
            return Err(SimulationError::Account(error.clone()));
        }
        if self.pending_reverify {
            let pinned_policy = TrustedChatgptPolicy::pinned(self.identity.fingerprint.clone());
            match Self::read_coherent_account_snapshot(server, &pinned_policy) {
                Ok(_) => {
                    self.pending_reverify = false;
                }
                Err(SimulationError::Account(err @ AccountGateError::AccountSwitched { .. })) => {
                    self.invalidated = Some(err.clone());
                    return Err(SimulationError::Account(err));
                }
                Err(SimulationError::WireDecode(decode_err)) => {
                    self.invalidated = Some(AccountGateError::AccountSwitched {
                        detail: "re-verification decode failure revoked account certainty",
                    });
                    return Err(SimulationError::WireDecode(decode_err));
                }
                Err(_) => {
                    let err = AccountGateError::AccountSwitched {
                        detail: "post-routing account/read fingerprint diverged from pinned account",
                    };
                    self.invalidated = Some(err.clone());
                    return Err(SimulationError::Account(err));
                }
            }
        }

        let turn_params = json!({
            "threadId": self.thread_id,
            "input": [{ "type": "text", "text": prompt }],
            "model": self.effective_model,
            "effort": self.effective_effort,
        });
        let (start_response_raw, notifications) = server.start_turn(turn_params, prompt);
        let start_response = match WireTurnStartResponse::from_value(&start_response_raw) {
            Ok(response) => response,
            Err(decode_err) => {
                for envelope in &notifications {
                    if envelope.get("method").and_then(Value::as_str)
                        == Some(METHOD_ACCOUNT_UPDATED)
                    {
                        let _ = self.on_account_updated(envelope);
                    }
                }
                if self.invalidated.is_none() {
                    self.invalidated = Some(AccountGateError::AccountSwitched {
                        detail: "turn/start decode failure revoked account certainty",
                    });
                }
                return Err(SimulationError::WireDecode(decode_err));
            }
        };
        let active_turn_id = start_response.turn_id;

        let mut reroute_failure: Option<AstraTurnFailure> = None;
        let mut error_failure: Option<AstraTurnFailure> = None;
        let mut matched_terminal_status: Option<String> = None;
        let mut first_decode_err: Option<WireDecodeError> = None;
        let mut collected_text = String::new();

        for envelope in notifications {
            let method = envelope
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let params = envelope.get("params").unwrap_or(&Value::Null);
            // Always process account/updated notifications even after an earlier
            // frame decode error so an in-batch account switch is never dropped.
            if method == METHOD_ACCOUNT_UPDATED {
                if let Err(SimulationError::WireDecode(err)) = self.on_account_updated(&envelope) {
                    first_decode_err.get_or_insert(err);
                }
                continue;
            }
            if first_decode_err.is_some() {
                continue;
            }
            match method {
                METHOD_MODEL_REROUTED => match WireModelReroutedNotification::from_value(params) {
                    Ok(reroute) => {
                        if reroute.thread_id == self.thread_id
                            && reroute.turn_id == active_turn_id
                            && let Some(failure) = classify_reroute(&reroute)
                        {
                            reroute_failure = Some(failure);
                        }
                    }
                    Err(err) => {
                        first_decode_err = Some(err);
                    }
                },
                METHOD_ITEM_COMPLETED => match WireItemCompletedNotification::from_value(params) {
                    Ok(item) => {
                        if item.thread_id == self.thread_id
                            && item.turn_id == active_turn_id
                            && let Some(text) = item.agent_message_text
                        {
                            collected_text.push_str(&text);
                        }
                    }
                    Err(err) => {
                        first_decode_err = Some(err);
                    }
                },
                METHOD_ERROR => {
                    let thread_id = params
                        .get("threadId")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let turn_id = params
                        .get("turnId")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let will_retry = params
                        .get("willRetry")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if thread_id == self.thread_id && turn_id == active_turn_id && !will_retry {
                        match WireTurnError::from_value(params.get("error").unwrap_or(&Value::Null))
                        {
                            Ok(err) => {
                                error_failure = Some(classify_turn_error(&err));
                            }
                            Err(err) => {
                                first_decode_err = Some(err);
                            }
                        }
                    }
                }
                METHOD_TURN_COMPLETED => match WireTurnCompletedNotification::from_value(params) {
                    Ok(completed) => {
                        if completed.thread_id == self.thread_id
                            && completed.turn_id == active_turn_id
                        {
                            if completed.status == "failed" {
                                let err = completed.error.unwrap_or(WireTurnError {
                                    message: "turn failed without error payload".to_owned(),
                                    codex_error_info: None,
                                    additional_details: None,
                                });
                                error_failure = Some(classify_turn_error(&err));
                            }
                            matched_terminal_status = Some(completed.status);
                        }
                    }
                    Err(err) => {
                        first_decode_err = Some(err);
                    }
                },
                _ => {}
            }
        }

        if let Some(decode_err) = first_decode_err {
            if self.invalidated.is_none() {
                self.invalidated = Some(AccountGateError::AccountSwitched {
                    detail: "turn frame decode failure revoked account certainty",
                });
            }
            return Err(SimulationError::WireDecode(decode_err));
        }

        // Reroute ALWAYS overrides any output or completed status: never
        // present rerouted output as the requested model.
        if let Some(reroute) = reroute_failure {
            assert!(!reroute.permits_fallback_retry());
            return Err(SimulationError::AstraTurn(reroute));
        }
        if let Some(failure) = error_failure {
            assert!(!failure.permits_fallback_retry());
            return Err(SimulationError::AstraTurn(failure));
        }
        if let Some(account_err) = &self.invalidated {
            return Err(SimulationError::Account(account_err.clone()));
        }

        match matched_terminal_status.as_deref() {
            Some("completed") => Ok(SimulatedTurnOutput {
                turn_id: active_turn_id,
                effective_model: self.effective_model.clone(),
                text: collected_text,
            }),
            Some("interrupted") => Err(SimulationError::AstraTurn(
                AstraTurnFailure::TurnInterrupted,
            )),
            None => Err(SimulationError::AstraTurn(
                AstraTurnFailure::TurnMissingCompletion,
            )),
            Some(_) => Err(SimulationError::AstraTurn(
                AstraTurnFailure::OtherProviderFailure { code: None },
            )),
        }
    }
}
