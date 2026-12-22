//! TEST-ONLY SIMULATION HARNESS: isolated offline JSON-RPC driver for the
//! proposed trusted ChatGPT account and `gpt-6.3-astra` opt-in.
//!
//! Intentionally does NOT import or modify `tests/support/app_server.rs`
//! (owned by #433) or `src/selection*` (owned by #432). Records every JSON-RPC
//! method dispatched so tests can prove zero prompt effects on preflight
//! failure and zero fallback retries on reroute/quota/entitlement failures.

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
    METHOD_ACCOUNT_READ, METHOD_ACCOUNT_UPDATED, METHOD_CONFIG_READ, METHOD_ERROR,
    METHOD_ITEM_COMPLETED, METHOD_MODEL_LIST, METHOD_MODEL_REROUTED, METHOD_THREAD_RESUME,
    METHOD_THREAD_START, METHOD_TURN_COMPLETED, METHOD_TURN_START, WireAccountUpdatedNotification,
    WireConfigReadResponse, WireDecodeError, WireGetAccountResponse, WireModelListResponse,
    WireModelReroutedNotification, WireThreadEffectiveResponse, WireTurnError,
};
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum SimulationError {
    WireDecode(WireDecodeError),
    Account(AccountGateError),
    AstraPreflight(AstraPreflightError),
    AstraTurn(AstraTurnFailure),
}

/// Scripted offline JSON-RPC server (test-only simulation).
pub(super) struct ScriptedEvidenceServer {
    config_read_responses: VecDeque<Value>,
    account_read_responses: VecDeque<Value>,
    model_list_responses: VecDeque<Value>,
    thread_start_responses: VecDeque<Value>,
    thread_resume_responses: VecDeque<Value>,
    turn_notifications: VecDeque<Vec<Value>>,
    dispatched_methods: Vec<String>,
    turn_start_prompts: Vec<String>,
}

impl ScriptedEvidenceServer {
    pub(super) fn new(
        config_read: Value,
        account_read: Value,
        model_list: Value,
        thread_start: Value,
    ) -> Self {
        Self {
            config_read_responses: VecDeque::from([config_read]),
            account_read_responses: VecDeque::from([account_read]),
            model_list_responses: VecDeque::from([model_list]),
            thread_start_responses: VecDeque::from([thread_start]),
            thread_resume_responses: VecDeque::new(),
            turn_notifications: VecDeque::new(),
            dispatched_methods: Vec::new(),
            turn_start_prompts: Vec::new(),
        }
    }

    pub(super) fn push_config_read(&mut self, response: Value) {
        self.config_read_responses.push_back(response);
    }

    pub(super) fn push_account_read(&mut self, response: Value) {
        self.account_read_responses.push_back(response);
    }

    pub(super) fn push_thread_resume(&mut self, response: Value) {
        self.thread_resume_responses.push_back(response);
    }

    pub(super) fn push_turn_notifications(&mut self, notifications: Vec<Value>) {
        self.turn_notifications.push_back(notifications);
    }

    pub(super) fn dispatched_methods(&self) -> &[String] {
        &self.dispatched_methods
    }

    pub(super) fn turn_start_count(&self) -> usize {
        self.turn_start_prompts.len()
    }

    pub(super) fn has_prompt_effect(&self) -> bool {
        !self.turn_start_prompts.is_empty()
    }

    fn call(&mut self, method: &str) -> Value {
        self.dispatched_methods.push(method.to_owned());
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

    fn start_turn(&mut self, prompt: &str) -> Vec<Value> {
        self.dispatched_methods.push(METHOD_TURN_START.to_owned());
        self.turn_start_prompts.push(prompt.to_owned());
        self.turn_notifications
            .pop_front()
            .expect("scripted turn notifications available")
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
    pub(super) effective_model: String,
    pub(super) text: String,
}

impl SimulatedTrustedSession {
    /// Opens a new trusted session:
    /// `config/read` -> `account/read` -> `model/list` -> `thread/start`.
    /// Fails closed before `thread/start` or `turn/start` on any gate violation.
    pub(super) fn open(
        server: &mut ScriptedEvidenceServer,
        policy: &TrustedChatgptPolicy,
        selection: &AstraSelectionRequest,
    ) -> Result<Self, SimulationError> {
        let config_raw = server.call(METHOD_CONFIG_READ);
        let config =
            WireConfigReadResponse::from_value(&config_raw).map_err(SimulationError::WireDecode)?;

        let account_raw = server.call(METHOD_ACCOUNT_READ);
        let account_read = WireGetAccountResponse::from_value(&account_raw)
            .map_err(SimulationError::WireDecode)?;

        let identity = verify_account_preflight(policy, &config, &account_read)
            .map_err(SimulationError::Account)?;

        let catalog_raw = server.call(METHOD_MODEL_LIST);
        let catalog =
            WireModelListResponse::from_value(&catalog_raw).map_err(SimulationError::WireDecode)?;
        let catalog_evidence = verify_catalog_membership(selection, &catalog)
            .map_err(SimulationError::AstraPreflight)?;

        let thread_raw = server.call(METHOD_THREAD_START);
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
    /// (`config/read` -> `account/read` -> `thread/resume`).
    pub(super) fn resume(
        &self,
        server: &mut ScriptedEvidenceServer,
        selection: &AstraSelectionRequest,
    ) -> Result<Self, SimulationError> {
        let config_raw = server.call(METHOD_CONFIG_READ);
        let config =
            WireConfigReadResponse::from_value(&config_raw).map_err(SimulationError::WireDecode)?;

        let account_raw = server.call(METHOD_ACCOUNT_READ);
        let account_read = WireGetAccountResponse::from_value(&account_raw)
            .map_err(SimulationError::WireDecode)?;

        let unpinned_policy = TrustedChatgptPolicy::cached_chatgpt_only();
        let resumed_identity = verify_account_preflight(&unpinned_policy, &config, &account_read)
            .map_err(SimulationError::Account)?;

        let thread_raw = server.call(METHOD_THREAD_RESUME);
        let thread = WireThreadEffectiveResponse::from_value(&thread_raw)
            .map_err(SimulationError::WireDecode)?;

        verify_resume_drift(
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

    /// Delivers an inter-turn `account/updated` notification to the session.
    pub(super) fn on_account_updated(&mut self, envelope: &Value) -> Result<(), SimulationError> {
        let method = envelope
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(method, METHOD_ACCOUNT_UPDATED);
        let params = envelope.get("params").unwrap_or(&Value::Null);
        let notification = WireAccountUpdatedNotification::from_value(params)
            .map_err(SimulationError::WireDecode)?;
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

    /// Runs one turn on the verified session. Fails closed BEFORE `turn/start`
    /// if the session was invalidated or if re-verification observes drift.
    /// Never retries with a fallback model and never presents rerouted output
    /// as the requested model.
    pub(super) fn run_turn(
        &mut self,
        server: &mut ScriptedEvidenceServer,
        prompt: &str,
    ) -> Result<SimulatedTurnOutput, SimulationError> {
        if let Some(error) = &self.invalidated {
            return Err(SimulationError::Account(error.clone()));
        }
        if self.pending_reverify {
            let config_raw = server.call(METHOD_CONFIG_READ);
            let config = WireConfigReadResponse::from_value(&config_raw)
                .map_err(SimulationError::WireDecode)?;
            let account_raw = server.call(METHOD_ACCOUNT_READ);
            let account_read = WireGetAccountResponse::from_value(&account_raw)
                .map_err(SimulationError::WireDecode)?;
            let pinned_policy = TrustedChatgptPolicy::pinned(self.identity.fingerprint.clone());
            verify_account_preflight(&pinned_policy, &config, &account_read).map_err(|_| {
                let err = AccountGateError::AccountSwitched {
                    detail: "post-routing account/read fingerprint diverged from pinned account",
                };
                self.invalidated = Some(err.clone());
                SimulationError::Account(err)
            })?;
            self.pending_reverify = false;
        }

        let notifications = server.start_turn(prompt);
        let mut reroute_failure: Option<AstraTurnFailure> = None;
        let mut error_failure: Option<AstraTurnFailure> = None;
        let mut collected_text = String::new();

        for envelope in notifications {
            let method = envelope
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let params = envelope.get("params").unwrap_or(&Value::Null);
            match method {
                METHOD_MODEL_REROUTED => {
                    let reroute = WireModelReroutedNotification::from_value(params)
                        .map_err(SimulationError::WireDecode)?;
                    if let Some(failure) = classify_reroute(&reroute) {
                        reroute_failure = Some(failure);
                    }
                }
                METHOD_ACCOUNT_UPDATED => {
                    self.on_account_updated(&envelope)?;
                }
                METHOD_ITEM_COMPLETED => {
                    if let Some(text) = params
                        .get("item")
                        .and_then(|item| item.get("text"))
                        .and_then(Value::as_str)
                    {
                        collected_text.push_str(text);
                    }
                }
                METHOD_ERROR => {
                    let will_retry = params
                        .get("willRetry")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    if !will_retry {
                        let err =
                            WireTurnError::from_value(params.get("error").unwrap_or(&Value::Null))
                                .map_err(SimulationError::WireDecode)?;
                        error_failure = Some(classify_turn_error(&err));
                    }
                }
                METHOD_TURN_COMPLETED => {
                    let turn = params.get("turn").unwrap_or(&Value::Null);
                    let status = turn
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if status == "failed" {
                        let err =
                            WireTurnError::from_value(turn.get("error").unwrap_or(&Value::Null))
                                .map_err(SimulationError::WireDecode)?;
                        error_failure = Some(classify_turn_error(&err));
                    }
                }
                _ => {}
            }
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

        Ok(SimulatedTurnOutput {
            effective_model: self.effective_model.clone(),
            text: collected_text,
        })
    }
}
