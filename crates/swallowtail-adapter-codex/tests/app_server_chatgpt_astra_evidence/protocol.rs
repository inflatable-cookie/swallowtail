//! Typed test-only wire contract and schema-valid synthetic JSON-RPC envelope
//! builders derived directly from official Codex app-server protocol 0.174.0
//! and 0.179.0 schemas.
//!
//! TEST-ONLY SIMULATION CONTRACT: parses and validates schema-required fields
//! using `serde_json::Value` with zero changes to crate dependencies or public
//! API.

use serde_json::{Value, json};

pub(super) const METHOD_CONFIG_READ: &str = "config/read";
pub(super) const METHOD_GET_AUTH_STATUS: &str = "getAuthStatus";
pub(super) const METHOD_ACCOUNT_READ: &str = "account/read";
pub(super) const METHOD_ACCOUNT_UPDATED: &str = "account/updated";
pub(super) const METHOD_MODEL_LIST: &str = "model/list";
pub(super) const METHOD_MODEL_REROUTED: &str = "model/rerouted";
pub(super) const METHOD_THREAD_START: &str = "thread/start";
pub(super) const METHOD_THREAD_RESUME: &str = "thread/resume";
pub(super) const METHOD_TURN_START: &str = "turn/start";
pub(super) const METHOD_TURN_COMPLETED: &str = "turn/completed";
pub(super) const METHOD_ITEM_COMPLETED: &str = "item/completed";
pub(super) const METHOD_ERROR: &str = "error";

pub(super) const ASTRA_MODEL_ID: &str = "gpt-6.3-astra";
pub(super) const DEFAULT_OPENAI_PROVIDER: &str = "openai";
pub(super) const FIXTURE_WORKSPACE_CWD: &str = "/private/fixture/workspace";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireDecodeError {
    pub(super) field: &'static str,
    pub(super) detail: String,
}

impl WireDecodeError {
    fn new(field: &'static str, detail: impl Into<String>) -> Self {
        Self {
            field,
            detail: detail.into(),
        }
    }
}

/// Official `codex-rs/protocol/src/account.rs` `PlanType` (0.174.0 & 0.179.0).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WirePlanType {
    Free,
    Go,
    Plus,
    Pro,
    ProLite,
    ProMax,
    Team,
    Business,
    Enterprise,
    Edu,
    Sci,
    SciPlus,
    Unknown,
}

impl WirePlanType {
    pub(super) fn from_wire(raw: &str) -> Self {
        match raw {
            "free" => Self::Free,
            "go" => Self::Go,
            "plus" => Self::Plus,
            "pro" => Self::Pro,
            "prolite" => Self::ProLite,
            "promax" => Self::ProMax,
            "team" | "self_serve_business_prolite" | "self_serve_business_usage_based" => {
                Self::Team
            }
            "business"
            | "ent26"
            | "hc_consumption"
            | "law"
            | "finserv"
            | "enterprise_cbp_automation"
            | "enterprise_cbp_usage_based" => Self::Business,
            "enterprise" => Self::Enterprise,
            "edu" | "edu_plus" | "edu_pro" => Self::Edu,
            "sci" => Self::Sci,
            "sci_plus" => Self::SciPlus,
            _ => Self::Unknown,
        }
    }

    /// Mirrors `codex_protocol::account::PlanType::is_workspace_account` in
    /// both 0.174.0 (`account.rs:88-93`) and 0.179.0 (`account.rs:111-116`).
    pub(super) const fn is_workspace_account(self) -> bool {
        matches!(
            self,
            Self::Team | Self::Business | Self::Enterprise | Self::Edu | Self::Sci | Self::SciPlus
        )
    }

    /// Fail-closed rule: every official workspace plan AND any `Unknown` plan
    /// requires explicit `workspaceRouting.chatgptAccountId` because an unknown
    /// plan cannot be proven single-workspace.
    pub(super) const fn requires_workspace_binding(self) -> bool {
        self.is_workspace_account() || matches!(self, Self::Unknown)
    }

    pub(super) const fn as_wire(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Go => "go",
            Self::Plus => "plus",
            Self::Pro => "pro",
            Self::ProLite => "prolite",
            Self::ProMax => "promax",
            Self::Team => "team",
            Self::Business => "business",
            Self::Enterprise => "enterprise",
            Self::Edu => "edu",
            Self::Sci => "sci",
            Self::SciPlus => "sci_plus",
            Self::Unknown => "unknown",
        }
    }
}

/// Official `v2/account.rs` `Account` tagged union (`#[serde(tag = "type")]`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum WireAccount {
    ApiKey,
    Chatgpt {
        email: Option<String>,
        plan_type: WirePlanType,
        workspace_name: Option<String>,
    },
    AmazonBedrock {
        uses_codex_managed_credentials: bool,
    },
    Gcp,
}

impl WireAccount {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| WireDecodeError::new("account.type", "missing account type tag"))?;
        match kind {
            "apiKey" => Ok(Self::ApiKey),
            "chatgpt" => {
                let email = optional_string(value, "email", "account.email")?;
                let plan_raw = value
                    .get("planType")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        WireDecodeError::new("account.planType", "missing chatgpt planType")
                    })?;
                let workspace_name =
                    optional_string(value, "workspaceName", "account.workspaceName")?;
                Ok(Self::Chatgpt {
                    email,
                    plan_type: WirePlanType::from_wire(plan_raw),
                    workspace_name,
                })
            }
            "amazonBedrock" => Ok(Self::AmazonBedrock {
                uses_codex_managed_credentials: value
                    .get("usesCodexManagedCredentials")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            }),
            "gcp" => Ok(Self::Gcp),
            other => Err(WireDecodeError::new(
                "account.type",
                format!("unknown account variant {other}"),
            )),
        }
    }
}

/// Official `v2/account.rs` `WorkspaceRouting` (experimental `account/read.workspaceRouting`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireWorkspaceRouting {
    pub(super) chatgpt_account_id: String,
    pub(super) backend_origin: String,
    pub(super) account_routing_override: String,
}

impl WireWorkspaceRouting {
    fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        Ok(Self {
            chatgpt_account_id: required_string(
                value,
                "chatgptAccountId",
                "workspaceRouting.chatgptAccountId",
            )?,
            backend_origin: required_string(
                value,
                "backendOrigin",
                "workspaceRouting.backendOrigin",
            )?,
            account_routing_override: required_string(
                value,
                "accountRoutingOverride",
                "workspaceRouting.accountRoutingOverride",
            )?,
        })
    }
}

/// Official `v2/account.rs` `GetAccountResponse` returned by `account/read`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireGetAccountResponse {
    pub(super) account: Option<WireAccount>,
    pub(super) user_id: Option<String>,
    pub(super) requires_openai_auth: bool,
    pub(super) workspace_routing: Option<WireWorkspaceRouting>,
}

impl WireGetAccountResponse {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let account = match value.get("account") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(WireAccount::from_value(raw)?),
        };
        let user_id = optional_string(value, "userId", "userId")?;
        let requires_openai_auth = value
            .get("requiresOpenaiAuth")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                WireDecodeError::new("requiresOpenaiAuth", "missing boolean requiresOpenaiAuth")
            })?;
        let workspace_routing = match value.get("workspaceRouting") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(WireWorkspaceRouting::from_value(raw)?),
        };
        Ok(Self {
            account,
            user_id,
            requires_openai_auth,
            workspace_routing,
        })
    }
}

/// Official `v1.rs` `GetAuthStatusResponse` returned by `getAuthStatus`.
///
/// Explicitly discards `authToken` so credentials are never retained or logged.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireGetAuthStatusResponse {
    pub(super) auth_method: Option<WireAuthMode>,
    pub(super) requires_openai_auth: Option<bool>,
}

impl WireGetAuthStatusResponse {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let auth_method = match value.get("authMethod") {
            None | Some(Value::Null) => None,
            Some(Value::String(raw)) => Some(WireAuthMode::from_wire(raw)?),
            Some(_) => {
                return Err(WireDecodeError::new(
                    "authMethod",
                    "authMethod must be string or null",
                ));
            }
        };
        let requires_openai_auth = match value.get("requiresOpenaiAuth") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(flag)) => Some(*flag),
            Some(_) => {
                return Err(WireDecodeError::new(
                    "requiresOpenaiAuth",
                    "requiresOpenaiAuth must be boolean or null",
                ));
            }
        };
        Ok(Self {
            auth_method,
            requires_openai_auth,
        })
    }
}

/// Official `common.rs` `AuthMode`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WireAuthMode {
    ApiKey,
    Chatgpt,
    ChatgptAuthTokens,
    Headers,
    AgentIdentity,
    PersonalAccessToken,
    BedrockApiKey,
    BedrockAccessKeys,
}

impl WireAuthMode {
    fn from_wire(raw: &str) -> Result<Self, WireDecodeError> {
        match raw {
            "apikey" => Ok(Self::ApiKey),
            "chatgpt" => Ok(Self::Chatgpt),
            "chatgptAuthTokens" => Ok(Self::ChatgptAuthTokens),
            "headers" => Ok(Self::Headers),
            "agentIdentity" => Ok(Self::AgentIdentity),
            "personalAccessToken" => Ok(Self::PersonalAccessToken),
            "bedrockApiKey" => Ok(Self::BedrockApiKey),
            "bedrockAccessKeys" => Ok(Self::BedrockAccessKeys),
            other => Err(WireDecodeError::new(
                "authMode",
                format!("unknown authMode {other}"),
            )),
        }
    }

    pub(super) const fn as_wire(self) -> &'static str {
        match self {
            Self::ApiKey => "apikey",
            Self::Chatgpt => "chatgpt",
            Self::ChatgptAuthTokens => "chatgptAuthTokens",
            Self::Headers => "headers",
            Self::AgentIdentity => "agentIdentity",
            Self::PersonalAccessToken => "personalAccessToken",
            Self::BedrockApiKey => "bedrockApiKey",
            Self::BedrockAccessKeys => "bedrockAccessKeys",
        }
    }
}

/// Official `v2/account.rs` `AccountUpdateReason`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WireAccountUpdateReason {
    WorkspaceRoutingReady,
    Unknown,
}

/// Official `v2/account.rs` `AccountUpdatedNotification` for `account/updated`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireAccountUpdatedNotification {
    pub(super) auth_mode: Option<WireAuthMode>,
    pub(super) plan_type: Option<WirePlanType>,
    pub(super) reason: Option<WireAccountUpdateReason>,
}

impl WireAccountUpdatedNotification {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let auth_mode = match value.get("authMode") {
            None | Some(Value::Null) => None,
            Some(Value::String(raw)) => Some(WireAuthMode::from_wire(raw)?),
            Some(_) => {
                return Err(WireDecodeError::new(
                    "authMode",
                    "authMode must be string or null",
                ));
            }
        };
        let plan_type = optional_string(value, "planType", "planType")?
            .as_deref()
            .map(WirePlanType::from_wire);
        let reason = optional_string(value, "reason", "reason")?.map(|raw| match raw.as_str() {
            "workspaceRoutingReady" => WireAccountUpdateReason::WorkspaceRoutingReady,
            _ => WireAccountUpdateReason::Unknown,
        });
        Ok(Self {
            auth_mode,
            plan_type,
            reason,
        })
    }
}

/// Effective fields extracted from official `v2/config.rs` `ConfigReadResponse`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireConfigReadResponse {
    pub(super) model: Option<String>,
    pub(super) model_provider: Option<String>,
    pub(super) model_reasoning_effort: Option<String>,
    pub(super) forced_login_method: Option<String>,
}

impl WireConfigReadResponse {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let config = value
            .get("config")
            .and_then(Value::as_object)
            .ok_or_else(|| WireDecodeError::new("config", "missing config object"))?;
        if !value.get("origins").is_some_and(Value::is_object) {
            return Err(WireDecodeError::new("origins", "missing origins object"));
        }
        let config_val = Value::Object(config.clone());
        Ok(Self {
            model: optional_string(&config_val, "model", "config.model")?,
            model_provider: optional_string(
                &config_val,
                "model_provider",
                "config.model_provider",
            )?,
            model_reasoning_effort: optional_string(
                &config_val,
                "model_reasoning_effort",
                "config.model_reasoning_effort",
            )?,
            forced_login_method: optional_string(
                &config_val,
                "forced_login_method",
                "config.forced_login_method",
            )?,
        })
    }
}

/// Official `v2/model.rs` `Model` entry in `model/list`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireModelEntry {
    pub(super) id: String,
    pub(super) model: String,
    pub(super) hidden: bool,
    pub(super) supported_reasoning_efforts: Vec<String>,
    pub(super) default_reasoning_effort: String,
    pub(super) availability_nux_message: Option<String>,
    pub(super) upgrade: Option<String>,
}

impl WireModelEntry {
    fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let efforts_raw = value
            .get("supportedReasoningEfforts")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                WireDecodeError::new(
                    "supportedReasoningEfforts",
                    "missing supportedReasoningEfforts array",
                )
            })?;
        let mut supported_reasoning_efforts = Vec::with_capacity(efforts_raw.len());
        for entry in efforts_raw {
            supported_reasoning_efforts.push(required_string(
                entry,
                "reasoningEffort",
                "supportedReasoningEfforts[].reasoningEffort",
            )?);
        }
        let availability_nux_message = value
            .get("availabilityNux")
            .and_then(|nux| nux.get("message"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        Ok(Self {
            id: required_string(value, "id", "model.id")?,
            model: required_string(value, "model", "model.model")?,
            hidden: value
                .get("hidden")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            supported_reasoning_efforts,
            default_reasoning_effort: required_string(
                value,
                "defaultReasoningEffort",
                "model.defaultReasoningEffort",
            )?,
            availability_nux_message,
            upgrade: optional_string(value, "upgrade", "model.upgrade")?,
        })
    }
}

/// Official `v2/model.rs` `ModelListResponse`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireModelListResponse {
    pub(super) data: Vec<WireModelEntry>,
    pub(super) next_cursor: Option<String>,
}

impl WireModelListResponse {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let raw_entries = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| WireDecodeError::new("data", "missing model list data array"))?;
        let mut data = Vec::with_capacity(raw_entries.len());
        for entry in raw_entries {
            data.push(WireModelEntry::from_value(entry)?);
        }
        Ok(Self {
            data,
            next_cursor: optional_string(value, "nextCursor", "nextCursor")?,
        })
    }
}

/// Official `v2/model.rs` `ModelReroutedNotification`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireModelReroutedNotification {
    pub(super) thread_id: String,
    pub(super) turn_id: String,
    pub(super) from_model: String,
    pub(super) to_model: String,
    pub(super) reason: String,
}

impl WireModelReroutedNotification {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        Ok(Self {
            thread_id: required_string(value, "threadId", "model/rerouted.threadId")?,
            turn_id: required_string(value, "turnId", "model/rerouted.turnId")?,
            from_model: required_string(value, "fromModel", "model/rerouted.fromModel")?,
            to_model: required_string(value, "toModel", "model/rerouted.toModel")?,
            reason: required_string(value, "reason", "model/rerouted.reason")?,
        })
    }
}

/// Shared effective fields of `ThreadStartResponse` and `ThreadResumeResponse`
/// (`v2/ThreadStartResponse.json`), validating all schema-required `Thread`
/// fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireThreadEffectiveResponse {
    pub(super) thread_id: String,
    pub(super) model: String,
    pub(super) model_provider: String,
    pub(super) reasoning_effort: Option<String>,
}

impl WireThreadEffectiveResponse {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        // Validate top-level required fields from ThreadStartResponse.json.
        let _ = required_string(value, "cwd", "cwd")?;
        if value.get("approvalPolicy").is_none_or(Value::is_null) {
            return Err(WireDecodeError::new(
                "approvalPolicy",
                "missing required approvalPolicy",
            ));
        }
        let _ = required_string(value, "approvalsReviewer", "approvalsReviewer")?;
        if !value.get("sandbox").is_some_and(Value::is_object) {
            return Err(WireDecodeError::new(
                "sandbox",
                "missing required sandbox object",
            ));
        }

        // Validate nested Thread required fields from ThreadStartResponse.json:
        // cliVersion, createdAt, cwd, ephemeral, id, modelProvider, preview,
        // projectId, sessionId, source, status, turns, updatedAt.
        let thread = value
            .get("thread")
            .ok_or_else(|| WireDecodeError::new("thread", "missing thread object"))?;
        let thread_id = required_string(thread, "id", "thread.id")?;
        let _ = required_string(thread, "sessionId", "thread.sessionId")?;
        if thread.get("projectId").is_none() {
            return Err(WireDecodeError::new(
                "thread.projectId",
                "missing required thread.projectId (nullable string)",
            ));
        }
        let _ = required_string(thread, "preview", "thread.preview")?;
        if !thread.get("ephemeral").is_some_and(Value::is_boolean) {
            return Err(WireDecodeError::new(
                "thread.ephemeral",
                "missing required boolean thread.ephemeral",
            ));
        }
        let _ = required_string(thread, "modelProvider", "thread.modelProvider")?;
        let _ = required_i64(thread, "createdAt", "thread.createdAt")?;
        let _ = required_i64(thread, "updatedAt", "thread.updatedAt")?;
        if !thread
            .get("status")
            .and_then(|s| s.get("type"))
            .is_some_and(Value::is_string)
        {
            return Err(WireDecodeError::new(
                "thread.status",
                "missing required tagged thread.status",
            ));
        }
        let _ = required_string(thread, "cliVersion", "thread.cliVersion")?;
        if thread.get("source").is_none_or(Value::is_null) {
            return Err(WireDecodeError::new(
                "thread.source",
                "missing required thread.source",
            ));
        }
        let _ = required_string(thread, "cwd", "thread.cwd")?;
        if !thread.get("turns").is_some_and(Value::is_array) {
            return Err(WireDecodeError::new(
                "thread.turns",
                "missing required thread.turns array",
            ));
        }

        Ok(Self {
            thread_id,
            model: required_string(value, "model", "model")?,
            model_provider: required_string(value, "modelProvider", "modelProvider")?,
            reasoning_effort: optional_string(value, "reasoningEffort", "reasoningEffort")?,
        })
    }
}

/// Official `v2/TurnStartResponse.json` (`{ "turn": Turn }`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireTurnStartResponse {
    pub(super) turn_id: String,
    pub(super) status: String,
}

impl WireTurnStartResponse {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let turn = value
            .get("turn")
            .ok_or_else(|| WireDecodeError::new("turn", "missing turn object"))?;
        validate_turn_required_fields(turn)?;
        Ok(Self {
            turn_id: required_string(turn, "id", "turn.id")?,
            status: required_string(turn, "status", "turn.status")?,
        })
    }
}

/// Official `v2/ItemCompletedNotification.json`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireItemCompletedNotification {
    pub(super) thread_id: String,
    pub(super) turn_id: String,
    pub(super) completed_at_ms: i64,
    pub(super) item_type: String,
    pub(super) agent_message_text: Option<String>,
}

impl WireItemCompletedNotification {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let thread_id = required_string(value, "threadId", "item/completed.threadId")?;
        let turn_id = required_string(value, "turnId", "item/completed.turnId")?;
        let completed_at_ms = required_i64(value, "completedAtMs", "item/completed.completedAtMs")?;
        let item = value
            .get("item")
            .ok_or_else(|| WireDecodeError::new("item/completed.item", "missing item object"))?;
        let item_type = required_string(item, "type", "item/completed.item.type")?;
        let _ = required_string(item, "id", "item/completed.item.id")?;
        let agent_message_text = if item_type == "agentMessage" {
            Some(required_string(item, "text", "item/completed.item.text")?)
        } else {
            None
        };
        Ok(Self {
            thread_id,
            turn_id,
            completed_at_ms,
            item_type,
            agent_message_text,
        })
    }
}

/// Official `v2/TurnCompletedNotification.json`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireTurnCompletedNotification {
    pub(super) thread_id: String,
    pub(super) turn_id: String,
    pub(super) status: String,
    pub(super) error: Option<WireTurnError>,
}

impl WireTurnCompletedNotification {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let thread_id = required_string(value, "threadId", "turn/completed.threadId")?;
        let turn = value
            .get("turn")
            .ok_or_else(|| WireDecodeError::new("turn/completed.turn", "missing turn object"))?;
        validate_turn_required_fields(turn)?;
        let turn_id = required_string(turn, "id", "turn/completed.turn.id")?;
        let status = required_string(turn, "status", "turn/completed.turn.status")?;
        let error = match turn.get("error") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(WireTurnError::from_value(raw)?),
        };
        Ok(Self {
            thread_id,
            turn_id,
            status,
            error,
        })
    }
}

/// Official `v2/shared.rs` `CodexErrorInfo` subset relevant to quota, spend,
/// and entitlement classification (including 0.179.0 `GatewaySpendLimitExceeded`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum WireCodexErrorInfo {
    UsageLimitExceeded,
    RateLimitExceeded,
    SessionBudgetExceeded,
    ApiKeySpendLimitExceeded,
    ProjectSpendLimitExceeded,
    OrganizationSpendLimitExceeded,
    /// Added in official Codex protocol 0.179.0 (`v2/shared.rs`).
    GatewaySpendLimitExceeded,
    ModelNotFound,
    Unauthorized,
    PolicyCapacityUnavailable,
    CyberPolicy,
    InferenceHookDenied,
    Other(String),
}

impl WireCodexErrorInfo {
    pub(super) fn from_value(value: &Value) -> Self {
        match value.as_str() {
            Some("usageLimitExceeded") => Self::UsageLimitExceeded,
            Some("rateLimitExceeded") => Self::RateLimitExceeded,
            Some("sessionBudgetExceeded") => Self::SessionBudgetExceeded,
            Some("apiKeySpendLimitExceeded") => Self::ApiKeySpendLimitExceeded,
            Some("projectSpendLimitExceeded") => Self::ProjectSpendLimitExceeded,
            Some("organizationSpendLimitExceeded") => Self::OrganizationSpendLimitExceeded,
            Some("gatewaySpendLimitExceeded") => Self::GatewaySpendLimitExceeded,
            Some("modelNotFound") => Self::ModelNotFound,
            Some("unauthorized") => Self::Unauthorized,
            Some("policyCapacityUnavailable") => Self::PolicyCapacityUnavailable,
            Some("cyberPolicy") => Self::CyberPolicy,
            Some("inferenceHookDenied") => Self::InferenceHookDenied,
            Some(other) => Self::Other(other.to_owned()),
            None => Self::Other(value.to_string()),
        }
    }
}

/// Official `v2/thread_data.rs` `TurnError`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireTurnError {
    pub(super) message: String,
    pub(super) codex_error_info: Option<WireCodexErrorInfo>,
    pub(super) additional_details: Option<String>,
}

impl WireTurnError {
    pub(super) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        Ok(Self {
            message: required_string(value, "message", "error.message")?,
            codex_error_info: value
                .get("codexErrorInfo")
                .filter(|v| !v.is_null())
                .map(WireCodexErrorInfo::from_value),
            additional_details: optional_string(
                value,
                "additionalDetails",
                "error.additionalDetails",
            )?,
        })
    }
}

// ---------------------------------------------------------------------------
// Schema-valid synthetic JSON-RPC envelope builders (offline fixtures only)
// ---------------------------------------------------------------------------

pub(super) fn config_read_envelope(
    model_provider: Option<&str>,
    model: Option<&str>,
    effort: Option<&str>,
) -> Value {
    json!({
        "config": {
            "model": model,
            "model_provider": model_provider,
            "model_reasoning_effort": effort,
            "forced_login_method": Value::Null,
        },
        "origins": {},
    })
}

pub(super) fn get_auth_status_envelope(
    auth_method: Option<WireAuthMode>,
    requires_openai_auth: Option<bool>,
) -> Value {
    json!({
        "authMethod": auth_method.map(WireAuthMode::as_wire),
        "authToken": Value::Null,
        "requiresOpenaiAuth": requires_openai_auth,
    })
}

pub(super) fn account_read_chatgpt_envelope(
    user_id: Option<&str>,
    email: Option<&str>,
    plan_type: WirePlanType,
    workspace_name: Option<&str>,
    workspace_account_id: Option<&str>,
    requires_openai_auth: bool,
) -> Value {
    let workspace_routing = workspace_account_id.map(|chatgpt_account_id| {
        json!({
            "chatgptAccountId": chatgpt_account_id,
            "backendOrigin": "https://chatgpt.com",
            "accountRoutingOverride": "NO_CONSTRAINT",
        })
    });
    json!({
        "account": {
            "type": "chatgpt",
            "email": email,
            "planType": plan_type.as_wire(),
            "workspaceName": workspace_name,
        },
        "userId": user_id,
        "requiresOpenaiAuth": requires_openai_auth,
        "workspaceRouting": workspace_routing,
    })
}

pub(super) fn account_read_api_key_envelope(requires_openai_auth: bool) -> Value {
    json!({
        "account": { "type": "apiKey" },
        "userId": Value::Null,
        "requiresOpenaiAuth": requires_openai_auth,
        "workspaceRouting": Value::Null,
    })
}

pub(super) fn account_read_unauthenticated_envelope(requires_openai_auth: bool) -> Value {
    json!({
        "account": Value::Null,
        "userId": Value::Null,
        "requiresOpenaiAuth": requires_openai_auth,
        "workspaceRouting": Value::Null,
    })
}

pub(super) fn account_read_bedrock_envelope(uses_codex_managed_credentials: bool) -> Value {
    json!({
        "account": {
            "type": "amazonBedrock",
            "usesCodexManagedCredentials": uses_codex_managed_credentials,
        },
        "userId": Value::Null,
        "requiresOpenaiAuth": false,
        "workspaceRouting": Value::Null,
    })
}

pub(super) fn account_read_gcp_envelope(requires_openai_auth: bool) -> Value {
    json!({
        "account": {
            "type": "gcp",
        },
        "userId": Value::Null,
        "requiresOpenaiAuth": requires_openai_auth,
        "workspaceRouting": Value::Null,
    })
}

pub(super) fn account_updated_notification(
    auth_mode: Option<&str>,
    plan_type: Option<WirePlanType>,
    reason: Option<&str>,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": METHOD_ACCOUNT_UPDATED,
        "params": {
            "authMode": auth_mode,
            "planType": plan_type.map(WirePlanType::as_wire),
            "reason": reason,
        }
    })
}

pub(super) fn model_entry_json(
    model: &str,
    supported_efforts: &[&str],
    default_effort: &str,
    hidden: bool,
    availability_nux: Option<&str>,
) -> Value {
    let efforts: Vec<Value> = supported_efforts
        .iter()
        .map(|effort| {
            json!({
                "reasoningEffort": effort,
                "description": format!("Reasoning effort {effort}"),
            })
        })
        .collect();
    json!({
        "id": model,
        "model": model,
        "upgrade": Value::Null,
        "upgradeInfo": Value::Null,
        "availabilityNux": availability_nux.map(|message| json!({ "message": message })),
        "displayName": model,
        "description": format!("Synthetic catalog entry for {model}"),
        "hidden": hidden,
        "supportedReasoningEfforts": efforts,
        "defaultReasoningEffort": default_effort,
        "inputModalities": ["text"],
        "supportsPersonality": false,
        "multiAgentVersion": "v2",
        "additionalSpeedTiers": [],
        "serviceTiers": [],
        "defaultServiceTier": Value::Null,
        "availableAccessPrograms": Value::Null,
        "isDefault": false,
    })
}

pub(super) fn model_list_envelope(entries: Vec<Value>) -> Value {
    json!({
        "data": entries,
        "nextCursor": Value::Null,
    })
}

/// Minimal schema-valid `ThreadStartResponse` / `ThreadResumeResponse` matching
/// `codex-rs/app-server-protocol/schema/json/v2/ThreadStartResponse.json`.
pub(super) fn thread_effective_envelope(
    thread_id: &str,
    model: &str,
    model_provider: &str,
    reasoning_effort: Option<&str>,
) -> Value {
    json!({
        "thread": {
            "id": thread_id,
            "sessionId": thread_id,
            "projectId": Value::Null,
            "preview": "",
            "ephemeral": false,
            "modelProvider": model_provider,
            "createdAt": 1_796_344_798_i64,
            "updatedAt": 1_796_344_798_i64,
            "status": { "type": "idle" },
            "cliVersion": "0.179.0",
            "source": "appServer",
            "cwd": FIXTURE_WORKSPACE_CWD,
            "turns": [],
        },
        "model": model,
        "modelProvider": model_provider,
        "serviceTier": Value::Null,
        "cwd": FIXTURE_WORKSPACE_CWD,
        "approvalPolicy": "on-request",
        "approvalsReviewer": "user",
        "sandbox": { "type": "readOnly" },
        "reasoningEffort": reasoning_effort,
    })
}

/// Minimal schema-valid `TurnStartResponse` matching `TurnStartResponse.json`.
pub(super) fn turn_start_response_envelope(turn_id: &str) -> Value {
    json!({
        "turn": {
            "id": turn_id,
            "items": [],
            "status": "inProgress",
            "error": Value::Null,
        }
    })
}

pub(super) fn model_rerouted_notification(
    thread_id: &str,
    turn_id: &str,
    from_model: &str,
    to_model: &str,
    reason: &str,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": METHOD_MODEL_REROUTED,
        "params": {
            "threadId": thread_id,
            "turnId": turn_id,
            "fromModel": from_model,
            "toModel": to_model,
            "reason": reason,
        }
    })
}

/// Minimal schema-valid failed `TurnCompletedNotification` matching
/// `TurnCompletedNotification.json` (including required `turn.items`).
pub(super) fn turn_failed_notification(
    thread_id: &str,
    turn_id: &str,
    codex_error_info: &str,
    message: &str,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": METHOD_TURN_COMPLETED,
        "params": {
            "threadId": thread_id,
            "turn": {
                "id": turn_id,
                "items": [],
                "status": "failed",
                "error": {
                    "message": message,
                    "codexErrorInfo": codex_error_info,
                    "additionalDetails": Value::Null,
                }
            }
        }
    })
}

/// Minimal schema-valid completed `TurnCompletedNotification`.
pub(super) fn turn_completed_notification(thread_id: &str, turn_id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": METHOD_TURN_COMPLETED,
        "params": {
            "threadId": thread_id,
            "turn": {
                "id": turn_id,
                "items": [],
                "status": "completed",
                "error": Value::Null,
            }
        }
    })
}

/// Minimal schema-valid interrupted `TurnCompletedNotification`.
pub(super) fn turn_interrupted_notification(thread_id: &str, turn_id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": METHOD_TURN_COMPLETED,
        "params": {
            "threadId": thread_id,
            "turn": {
                "id": turn_id,
                "items": [],
                "status": "interrupted",
                "error": Value::Null,
            }
        }
    })
}

/// Minimal schema-valid `ItemCompletedNotification` matching
/// `ItemCompletedNotification.json` (including required `completedAtMs`).
pub(super) fn item_completed_agent_message(thread_id: &str, turn_id: &str, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": METHOD_ITEM_COMPLETED,
        "params": {
            "threadId": thread_id,
            "turnId": turn_id,
            "completedAtMs": 1_796_344_800_123_i64,
            "item": {
                "type": "agentMessage",
                "id": "item-1",
                "text": text,
            }
        }
    })
}

pub(super) fn error_notification(
    thread_id: &str,
    turn_id: &str,
    codex_error_info: &str,
    message: &str,
    will_retry: bool,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": METHOD_ERROR,
        "params": {
            "threadId": thread_id,
            "turnId": turn_id,
            "willRetry": will_retry,
            "error": {
                "message": message,
                "codexErrorInfo": codex_error_info,
                "additionalDetails": Value::Null,
            }
        }
    })
}

fn validate_turn_required_fields(turn: &Value) -> Result<(), WireDecodeError> {
    let _ = required_string(turn, "id", "turn.id")?;
    if !turn.get("items").is_some_and(Value::is_array) {
        return Err(WireDecodeError::new(
            "turn.items",
            "missing required turn.items array",
        ));
    }
    let _ = required_string(turn, "status", "turn.status")?;
    Ok(())
}

fn required_string(
    value: &Value,
    key: &str,
    field: &'static str,
) -> Result<String, WireDecodeError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| WireDecodeError::new(field, format!("missing string field {key}")))
}

fn required_i64(value: &Value, key: &str, field: &'static str) -> Result<i64, WireDecodeError> {
    value
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| WireDecodeError::new(field, format!("missing integer field {key}")))
}

fn optional_string(
    value: &Value,
    key: &str,
    field: &'static str,
) -> Result<Option<String>, WireDecodeError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(WireDecodeError::new(
            field,
            format!("field {key} must be string or null"),
        )),
    }
}
