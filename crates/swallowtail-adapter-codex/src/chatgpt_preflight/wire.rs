//! Wire decoders for Codex `0.179.0` account, config, catalog, and thread
//! preflight responses and notifications.
//!
//! Explicitly discards `authToken`, `account.email`, and `account.workspaceName`
//! at decode time so credentials and mutable PII are never retained.

use super::CodexAccountPlan;
use serde_json::Value;

pub(crate) const DEFAULT_OPENAI_PROVIDER: &str = "openai";
const DEFAULT_CHATGPT_BASE_URL: &str = "https://chatgpt.com/backend-api";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireDecodeError {
    pub(crate) field: &'static str,
}

impl WireDecodeError {
    const fn new(field: &'static str) -> Self {
        Self { field }
    }
}

/// Official `common.rs` `AuthMode` (0.179.0).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WireAuthMode {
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
            _ => Err(WireDecodeError::new("authMode")),
        }
    }

    pub(crate) const fn as_wire(self) -> &'static str {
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

/// Official `v1.rs` `GetAuthStatusResponse`, discarding `authToken`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireGetAuthStatusResponse {
    pub(crate) auth_method: Option<WireAuthMode>,
    pub(crate) requires_openai_auth: Option<bool>,
}

impl WireGetAuthStatusResponse {
    pub(crate) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        if !value.is_object() {
            return Err(WireDecodeError::new("getAuthStatus"));
        }
        let auth_method = match value.get("authMethod") {
            None | Some(Value::Null) => None,
            Some(Value::String(raw)) => Some(WireAuthMode::from_wire(raw)?),
            Some(_) => return Err(WireDecodeError::new("authMethod")),
        };
        let requires_openai_auth = match value.get("requiresOpenaiAuth") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(flag)) => Some(*flag),
            Some(_) => return Err(WireDecodeError::new("requiresOpenaiAuth")),
        };
        Ok(Self {
            auth_method,
            requires_openai_auth,
        })
    }
}

/// Official `v2/account.rs` `Account` tagged union, discarding mutable PII
/// (`email`, `workspaceName`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WireAccount {
    ApiKey,
    Chatgpt { plan: CodexAccountPlan },
    AmazonBedrock,
    Gcp,
}

impl WireAccount {
    fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| WireDecodeError::new("account.type"))?;
        match kind {
            "apiKey" => Ok(Self::ApiKey),
            "chatgpt" => {
                // Validate optional PII field types without retaining their values.
                validate_optional_string(value, "email", "account.email")?;
                validate_optional_string(value, "workspaceName", "account.workspaceName")?;
                let plan_raw = value
                    .get("planType")
                    .and_then(Value::as_str)
                    .ok_or_else(|| WireDecodeError::new("account.planType"))?;
                Ok(Self::Chatgpt {
                    plan: CodexAccountPlan::from_wire(plan_raw),
                })
            }
            "amazonBedrock" => Ok(Self::AmazonBedrock),
            "gcp" => Ok(Self::Gcp),
            _ => Err(WireDecodeError::new("account.type")),
        }
    }
}

/// Official `v2/account.rs` `WorkspaceRouting` (experimental `account/read.workspaceRouting`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireWorkspaceRouting {
    pub(crate) chatgpt_account_id: String,
}

impl WireWorkspaceRouting {
    fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let chatgpt_account_id = required_string(
            value,
            "chatgptAccountId",
            "workspaceRouting.chatgptAccountId",
        )?;
        let _ = required_string(value, "backendOrigin", "workspaceRouting.backendOrigin")?;
        let _ = required_string(
            value,
            "accountRoutingOverride",
            "workspaceRouting.accountRoutingOverride",
        )?;
        Ok(Self { chatgpt_account_id })
    }
}

/// Official `v2/account.rs` `GetAccountResponse`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireGetAccountResponse {
    pub(crate) account: Option<WireAccount>,
    pub(crate) user_id: Option<String>,
    pub(crate) requires_openai_auth: bool,
    pub(crate) workspace_routing: Option<WireWorkspaceRouting>,
}

impl WireGetAccountResponse {
    pub(crate) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        if !value.is_object() {
            return Err(WireDecodeError::new("account/read"));
        }
        let account = match value.get("account") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(WireAccount::from_value(raw)?),
        };
        let user_id = optional_string(value, "userId", "userId")?;
        let requires_openai_auth = value
            .get("requiresOpenaiAuth")
            .and_then(Value::as_bool)
            .ok_or_else(|| WireDecodeError::new("requiresOpenaiAuth"))?;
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

/// Official `v2/account.rs` `AccountUpdateReason`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WireAccountUpdateReason {
    WorkspaceRoutingReady,
    Unknown,
}

/// Official `v2/account.rs` `AccountUpdatedNotification`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireAccountUpdatedNotification {
    pub(crate) auth_mode: Option<WireAuthMode>,
    pub(crate) plan: Option<CodexAccountPlan>,
    pub(crate) reason: Option<WireAccountUpdateReason>,
}

impl WireAccountUpdatedNotification {
    pub(crate) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        if !value.is_object() {
            return Err(WireDecodeError::new("account/updated"));
        }
        let auth_mode = match value.get("authMode") {
            None | Some(Value::Null) => None,
            Some(Value::String(raw)) => Some(WireAuthMode::from_wire(raw)?),
            Some(_) => return Err(WireDecodeError::new("authMode")),
        };
        let plan = optional_string(value, "planType", "planType")?
            .as_deref()
            .map(CodexAccountPlan::from_wire);
        let reason = optional_string(value, "reason", "reason")?.map(|raw| match raw.as_str() {
            "workspaceRoutingReady" => WireAccountUpdateReason::WorkspaceRoutingReady,
            _ => WireAccountUpdateReason::Unknown,
        });
        Ok(Self {
            auth_mode,
            plan,
            reason,
        })
    }
}

/// Effective fields extracted from `v2/config.rs` `ConfigReadResponse`.
///
/// Endpoint URL override values are reduced to booleans at decode time so
/// custom host URLs are never retained or echoed in diagnostics.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireConfigReadResponse {
    pub(crate) model_provider: Option<String>,
    pub(crate) openai_base_url_override: bool,
    pub(crate) chatgpt_base_url_override: bool,
    pub(crate) openai_provider_base_url_override: bool,
}

impl WireConfigReadResponse {
    pub(crate) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let config = value
            .get("config")
            .filter(|entry| entry.is_object())
            .ok_or_else(|| WireDecodeError::new("config"))?;
        if !value.get("origins").is_some_and(Value::is_object) {
            return Err(WireDecodeError::new("origins"));
        }
        let openai_base_url_override =
            optional_string(config, "openai_base_url", "config.openai_base_url")?
                .is_some_and(|url| !url.trim().is_empty());
        let chatgpt_base_url_override =
            optional_string(config, "chatgpt_base_url", "config.chatgpt_base_url")?
                .is_some_and(|url| is_non_default_chatgpt_base_url(&url));
        let openai_provider_base_url_override = match config.get("model_providers") {
            None | Some(Value::Null) => false,
            Some(Value::Object(providers)) => match providers.get(DEFAULT_OPENAI_PROVIDER) {
                None | Some(Value::Null) => false,
                Some(entry) if entry.is_object() => {
                    optional_string(entry, "base_url", "config.model_providers.openai.base_url")?
                        .is_some_and(|url| !url.trim().is_empty())
                }
                Some(_) => return Err(WireDecodeError::new("config.model_providers.openai")),
            },
            Some(_) => return Err(WireDecodeError::new("config.model_providers")),
        };
        Ok(Self {
            model_provider: optional_string(config, "model_provider", "config.model_provider")?,
            openai_base_url_override,
            chatgpt_base_url_override,
            openai_provider_base_url_override,
        })
    }
}

/// Official `v2/model.rs` `Model` entry in `model/list`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireModelEntry {
    pub(crate) id: String,
    pub(crate) model: String,
    pub(crate) hidden: bool,
    pub(crate) supported_reasoning_efforts: Vec<String>,
    pub(crate) availability_nux_present: bool,
}

impl WireModelEntry {
    fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let efforts_raw = value
            .get("supportedReasoningEfforts")
            .and_then(Value::as_array)
            .ok_or_else(|| WireDecodeError::new("supportedReasoningEfforts"))?;
        let mut supported_reasoning_efforts = Vec::with_capacity(efforts_raw.len());
        for entry in efforts_raw {
            supported_reasoning_efforts.push(required_string(
                entry,
                "reasoningEffort",
                "supportedReasoningEfforts[].reasoningEffort",
            )?);
        }
        let _ = required_string(
            value,
            "defaultReasoningEffort",
            "model.defaultReasoningEffort",
        )?;
        let availability_nux_present = value
            .get("availabilityNux")
            .and_then(|nux| nux.get("message"))
            .and_then(Value::as_str)
            .is_some();
        Ok(Self {
            id: required_string(value, "id", "model.id")?,
            model: required_string(value, "model", "model.model")?,
            hidden: value
                .get("hidden")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            supported_reasoning_efforts,
            availability_nux_present,
        })
    }
}

/// Official `v2/model.rs` `ModelListResponse`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireModelListResponse {
    pub(crate) data: Vec<WireModelEntry>,
    pub(crate) next_cursor: Option<String>,
}

impl WireModelListResponse {
    pub(crate) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let raw_entries = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| WireDecodeError::new("data"))?;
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

/// Shared effective fields of `ThreadStartResponse` and `ThreadResumeResponse`.
#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WireThreadEffectiveResponse {
    pub(crate) thread_id: String,
    pub(crate) model: String,
    pub(crate) model_provider: String,
    pub(crate) reasoning_effort: Option<String>,
}

#[cfg(test)]
impl WireThreadEffectiveResponse {
    pub(crate) fn from_value(value: &Value) -> Result<Self, WireDecodeError> {
        let thread = value
            .get("thread")
            .ok_or_else(|| WireDecodeError::new("thread"))?;
        Ok(Self {
            thread_id: required_string(thread, "id", "thread.id")?,
            model: required_string(value, "model", "model")?,
            model_provider: required_string(value, "modelProvider", "modelProvider")?,
            reasoning_effort: optional_string(value, "reasoningEffort", "reasoningEffort")?,
        })
    }
}

fn required_string(
    value: &Value,
    key: &str,
    field: &'static str,
) -> Result<String, WireDecodeError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| WireDecodeError::new(field))
}

fn optional_string(
    value: &Value,
    key: &str,
    field: &'static str,
) -> Result<Option<String>, WireDecodeError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(WireDecodeError::new(field)),
    }
}

fn is_non_default_chatgpt_base_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    trimmed.strip_suffix('/').unwrap_or(trimmed) != DEFAULT_CHATGPT_BASE_URL
}

fn validate_optional_string(
    value: &Value,
    key: &str,
    field: &'static str,
) -> Result<(), WireDecodeError> {
    match value.get(key) {
        None | Some(Value::Null) | Some(Value::String(_)) => Ok(()),
        Some(_) => Err(WireDecodeError::new(field)),
    }
}
