use crate::failure::failure;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use swallowtail_runtime::{RuntimeFailure, TokenUsage};

const MAXIMUM_TEXT_BYTES: usize = 4096;
const MAXIMUM_LIST_ITEMS: usize = 32;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum V2Event {
    Connected,
    Foreign,
    Ignored,
    Unknown(String),
    InboxDelivered {
        inbox_id: String,
    },
    InboxCancelled {
        inbox_id: String,
    },
    ExecutionStarted,
    ExecutionSucceeded,
    ExecutionFailed,
    ExecutionInterrupted {
        reason: InterruptReason,
    },
    StepEnded {
        assistant_message_id: String,
        usage: TokenUsage,
    },
    StepFailed {
        assistant_message_id: String,
        usage: Option<TokenUsage>,
    },
    TextDelta {
        assistant_message_id: String,
        ordinal: u64,
        delta: String,
    },
    TextEnded {
        assistant_message_id: String,
        ordinal: u64,
        text: String,
    },
    ReasoningDelta {
        assistant_message_id: String,
        ordinal: u64,
        delta: String,
    },
    ReasoningEnded {
        assistant_message_id: String,
        ordinal: u64,
        text: String,
    },
    ToolStarted {
        assistant_message_id: String,
        id: String,
        name: String,
    },
    ToolCalled {
        assistant_message_id: String,
        id: String,
    },
    ToolCompleted {
        assistant_message_id: String,
        id: String,
    },
    ToolFailed {
        assistant_message_id: String,
        id: String,
    },
    SessionUsageUpdated,
    SessionDeleted,
    SessionMoved {
        directory: String,
    },
    PermissionAsked(V2PermissionRequest),
    PermissionReplied {
        request_id: String,
    },
    FormCreated(V2FormRequest),
    FormReplied {
        form_id: String,
    },
    FormCancelled {
        form_id: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InterruptReason {
    User,
    Shutdown,
    Superseded,
    Inactivity,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct V2PermissionRequest {
    pub(super) id: String,
    pub(super) action: String,
    pub(super) resources: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct V2FormRequest {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) fields: Vec<V2FormField>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct V2FormField {
    pub(super) key: String,
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) kind: V2FormFieldKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum V2FormFieldKind {
    StringText,
    StringChoice {
        options: Vec<V2FormOption>,
        allow_other: bool,
    },
    Multiselect {
        options: Vec<V2FormOption>,
        allow_other: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct V2FormOption {
    pub(super) value: String,
    pub(super) label: String,
    pub(super) description: Option<String>,
}

pub(super) fn parse_event(data: &[u8], session_id: &str) -> Result<V2Event, RuntimeFailure> {
    let envelope: Value = serde_json::from_slice(data).map_err(|_| event_invalid())?;
    let kind = envelope
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(event_invalid)?;
    let raw_data = envelope.get("data").ok_or_else(event_invalid)?;
    if kind == "server.connected" {
        let _ = raw_data.as_object().ok_or_else(event_invalid)?;
        return Ok(V2Event::Connected);
    }
    if is_server_wide_event(kind) {
        if raw_data.is_null() {
            return Err(event_invalid());
        }
        return Ok(V2Event::Foreign);
    }
    let payload = raw_data.as_object().ok_or_else(event_invalid)?;

    let observed_session = if kind == "form.created" {
        payload
            .get("form")
            .and_then(Value::as_object)
            .and_then(|form| form.get("sessionID"))
            .and_then(Value::as_str)
    } else {
        payload.get("sessionID").and_then(Value::as_str)
    };

    if let Some(observed) = observed_session {
        if observed != session_id {
            return Ok(V2Event::Foreign);
        }
    } else {
        return Err(failure(
            "swallowtail.opencode.v2.event_unknown",
            "OpenCode v2 emitted an uncorrelated event type",
        ));
    }

    match kind {
        "session.inbox.delivered" => Ok(V2Event::InboxDelivered {
            inbox_id: message_id(payload, "inboxID")?,
        }),
        "session.inbox.cancelled" => Ok(V2Event::InboxCancelled {
            inbox_id: message_id(payload, "inboxID")?,
        }),
        "session.execution.started" => Ok(V2Event::ExecutionStarted),
        "session.execution.succeeded" => Ok(V2Event::ExecutionSucceeded),
        "session.execution.failed" => {
            let error = payload
                .get("error")
                .and_then(Value::as_object)
                .ok_or_else(event_invalid)?;
            if error.get("type").and_then(Value::as_str).is_none()
                || error.get("message").and_then(Value::as_str).is_none()
            {
                return Err(event_invalid());
            }
            Ok(V2Event::ExecutionFailed)
        }
        "session.execution.interrupted" => {
            let reason = match payload.get("reason").and_then(Value::as_str) {
                Some("user") => InterruptReason::User,
                Some("shutdown") => InterruptReason::Shutdown,
                Some("superseded") => InterruptReason::Superseded,
                Some("inactivity") => InterruptReason::Inactivity,
                _ => return Err(event_invalid()),
            };
            Ok(V2Event::ExecutionInterrupted { reason })
        }
        "session.step.ended" => Ok(V2Event::StepEnded {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            usage: parse_tokens(payload.get("tokens"))?,
        }),
        "session.step.failed" => Ok(V2Event::StepFailed {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            usage: payload
                .get("tokens")
                .map(|value| parse_tokens(Some(value)))
                .transpose()?,
        }),
        "session.text.delta" => Ok(V2Event::TextDelta {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            ordinal: required_u64(payload, "ordinal")?,
            delta: required_str(payload, "delta")?.to_owned(),
        }),
        "session.text.ended" => Ok(V2Event::TextEnded {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            ordinal: required_u64(payload, "ordinal")?,
            text: required_str(payload, "text")?.to_owned(),
        }),
        "session.reasoning.delta" => Ok(V2Event::ReasoningDelta {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            ordinal: required_u64(payload, "ordinal")?,
            delta: required_str(payload, "delta")?.to_owned(),
        }),
        "session.reasoning.ended" => Ok(V2Event::ReasoningEnded {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            ordinal: required_u64(payload, "ordinal")?,
            text: required_str(payload, "text")?.to_owned(),
        }),
        "session.tool.input.started" => Ok(V2Event::ToolStarted {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            id: safe_id(payload, "id")?,
            name: bounded_non_empty(payload.get("name"))?.to_owned(),
        }),
        "session.tool.called" => Ok(V2Event::ToolCalled {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            id: safe_id(payload, "id")?,
        }),
        "session.tool.success" => Ok(V2Event::ToolCompleted {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            id: safe_id(payload, "id")?,
        }),
        "session.tool.failed" => Ok(V2Event::ToolFailed {
            assistant_message_id: message_id(payload, "assistantMessageID")?,
            id: safe_id(payload, "id")?,
        }),
        "session.usage.updated" => {
            let _ = parse_tokens(payload.get("tokens"))?;
            Ok(V2Event::SessionUsageUpdated)
        }
        "session.deleted" => Ok(V2Event::SessionDeleted),
        "session.moved" => {
            let directory = payload
                .get("location")
                .and_then(Value::as_object)
                .and_then(|location| location.get("directory"))
                .and_then(Value::as_str)
                .filter(|dir| dir.starts_with('/'))
                .ok_or_else(event_invalid)?;
            Ok(V2Event::SessionMoved {
                directory: directory.to_owned(),
            })
        }
        "permission.asked" => parse_permission(payload),
        "permission.replied" => Ok(V2Event::PermissionReplied {
            request_id: prefixed_safe_id(payload, "requestID", "per")?,
        }),
        "form.created" => parse_form(payload),
        "form.replied" => Ok(V2Event::FormReplied {
            form_id: prefixed_safe_id(payload, "id", "frm_")?,
        }),
        "form.cancelled" => Ok(V2Event::FormCancelled {
            form_id: prefixed_safe_id(payload, "id", "frm_")?,
        }),
        "session.inbox.enqueued"
        | "session.instructions.updated"
        | "session.step.started"
        | "session.step.first-token"
        | "session.step.streamed"
        | "session.text.started"
        | "session.reasoning.started"
        | "session.tool.input.ended"
        | "session.renamed" => Ok(V2Event::Ignored),
        _ if kind.starts_with("session.")
            && kind.len() <= 80
            && kind.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-'
            }) =>
        {
            Ok(V2Event::Unknown(kind.to_owned()))
        }
        _ => Ok(V2Event::Ignored),
    }
}

fn parse_permission(payload: &Map<String, Value>) -> Result<V2Event, RuntimeFailure> {
    let id = prefixed_safe_id(payload, "id", "per").map_err(|_| provider_request_invalid())?;
    let action = bounded_non_empty(payload.get("action"))
        .map_err(|_| provider_request_invalid())?
        .to_owned();
    let resources = payload
        .get("resources")
        .and_then(Value::as_array)
        .filter(|items| items.len() <= MAXIMUM_LIST_ITEMS)
        .ok_or_else(provider_request_invalid)?
        .iter()
        .map(|item| {
            bounded_non_empty(Some(item))
                .map(str::to_owned)
                .map_err(|_| provider_request_invalid())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(V2Event::PermissionAsked(V2PermissionRequest {
        id,
        action,
        resources,
    }))
}

fn parse_form(payload: &Map<String, Value>) -> Result<V2Event, RuntimeFailure> {
    let form = payload
        .get("form")
        .and_then(Value::as_object)
        .ok_or_else(provider_request_invalid)?;
    let id = prefixed_safe_id(form, "id", "frm_").map_err(|_| provider_request_invalid())?;
    let title = bounded_non_empty(form.get("title"))
        .map_err(|_| provider_request_invalid())?
        .to_owned();
    let raw_fields = form
        .get("fields")
        .and_then(Value::as_array)
        .filter(|fields| !fields.is_empty() && fields.len() <= MAXIMUM_LIST_ITEMS)
        .ok_or_else(provider_request_invalid)?;
    let mut keys = BTreeSet::new();
    let mut fields = Vec::with_capacity(raw_fields.len());
    for raw in raw_fields {
        let field = raw.as_object().ok_or_else(provider_request_invalid)?;
        if field.get("hidden").and_then(Value::as_bool) == Some(true) {
            return Err(provider_request_invalid());
        }
        if field
            .get("when")
            .and_then(Value::as_array)
            .is_some_and(|when| !when.is_empty())
        {
            return Err(provider_request_invalid());
        }
        let key = bounded_non_empty(field.get("key"))
            .map_err(|_| provider_request_invalid())?
            .to_owned();
        if !keys.insert(key.clone()) {
            return Err(provider_request_invalid());
        }
        let field_title = optional_bounded(field.get("title"))?;
        let description = optional_bounded(field.get("description"))?;
        let allow_other = field
            .get("custom")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let kind = match field.get("type").and_then(Value::as_str) {
            Some("string") => match field.get("options") {
                Some(options) => V2FormFieldKind::StringChoice {
                    options: parse_form_options(options)?,
                    allow_other,
                },
                None => V2FormFieldKind::StringText,
            },
            Some("multiselect") => V2FormFieldKind::Multiselect {
                options: parse_form_options(
                    field.get("options").ok_or_else(provider_request_invalid)?,
                )?,
                allow_other,
            },
            _ => return Err(provider_request_invalid()),
        };
        fields.push(V2FormField {
            key,
            title: field_title,
            description,
            kind,
        });
    }
    Ok(V2Event::FormCreated(V2FormRequest { id, title, fields }))
}

fn parse_form_options(value: &Value) -> Result<Vec<V2FormOption>, RuntimeFailure> {
    let items = value
        .as_array()
        .filter(|items| !items.is_empty() && items.len() <= MAXIMUM_LIST_ITEMS)
        .ok_or_else(provider_request_invalid)?;
    let mut values = BTreeSet::new();
    items
        .iter()
        .map(|item| {
            let object = item.as_object().ok_or_else(provider_request_invalid)?;
            let value = bounded_non_empty(object.get("value"))
                .map_err(|_| provider_request_invalid())?
                .to_owned();
            if !values.insert(value.clone()) {
                return Err(provider_request_invalid());
            }
            let label = bounded_non_empty(object.get("label"))
                .map_err(|_| provider_request_invalid())?
                .to_owned();
            let description = optional_bounded(object.get("description"))?;
            Ok(V2FormOption {
                value,
                label,
                description,
            })
        })
        .collect()
}

pub(super) fn parse_tokens(value: Option<&Value>) -> Result<TokenUsage, RuntimeFailure> {
    let tokens = value.and_then(Value::as_object).ok_or_else(event_invalid)?;
    let cache = tokens
        .get("cache")
        .and_then(Value::as_object)
        .ok_or_else(event_invalid)?;
    Ok(TokenUsage::new(
        Some(required_u64(tokens, "input")?),
        Some(required_u64(tokens, "output")?),
    )
    .with_reasoning_tokens(Some(required_u64(tokens, "reasoning")?))
    .with_cache_tokens(
        Some(required_u64(cache, "read")?),
        Some(required_u64(cache, "write")?),
    ))
}

fn is_server_wide_event(kind: &str) -> bool {
    matches!(
        kind,
        "location.shutdown"
            | "models-dev.refreshed"
            | "credential.updated"
            | "credential.switched"
            | "integration.updated"
            | "provider.updated"
            | "model.updated"
            | "agent.updated"
            | "filesystem.changed"
            | "reference.updated"
            | "plugin.updated"
            | "project.updated"
            | "worktree.updated"
            | "worktree.resolved"
            | "command.updated"
            | "config.updated"
            | "skill.updated"
            | "websearch.updated"
            | "artifact.updated"
            | "installation.updated"
            | "installation.update-available"
            | "vcs.branch.updated"
            | "mcp.status.changed"
            | "mcp.resources.changed"
    ) || kind.starts_with("pty.")
        || kind.starts_with("persistent-pty.")
        || kind.starts_with("shell.")
        || kind.starts_with("tui.")
        || kind.starts_with("experimental.")
        || kind.starts_with("rpc.")
}

fn message_id(object: &Map<String, Value>, field: &str) -> Result<String, RuntimeFailure> {
    prefixed_safe_id(object, field, "msg_")
}

fn prefixed_safe_id(
    object: &Map<String, Value>,
    field: &str,
    prefix: &str,
) -> Result<String, RuntimeFailure> {
    let id = safe_id(object, field)?;
    if !id.starts_with(prefix) {
        return Err(event_invalid());
    }
    Ok(id)
}

fn safe_id(object: &Map<String, Value>, field: &str) -> Result<String, RuntimeFailure> {
    object
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 1024
                && *value != "."
                && *value != ".."
                && value.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'~')
                })
        })
        .map(str::to_owned)
        .ok_or_else(event_invalid)
}

fn required_str<'a>(
    object: &'a Map<String, Value>,
    field: &str,
) -> Result<&'a str, RuntimeFailure> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(event_invalid)
}

fn required_u64(object: &Map<String, Value>, field: &str) -> Result<u64, RuntimeFailure> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .ok_or_else(event_invalid)
}

fn bounded_non_empty(value: Option<&Value>) -> Result<&str, RuntimeFailure> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && text.len() <= MAXIMUM_TEXT_BYTES)
        .ok_or_else(event_invalid)
}

fn optional_bounded(value: Option<&Value>) -> Result<Option<String>, RuntimeFailure> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => bounded_non_empty(Some(value))
            .map(|text| Some(text.to_owned()))
            .map_err(|_| provider_request_invalid()),
    }
}

fn event_invalid() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.v2.event_invalid",
        "OpenCode v2 event payload was malformed",
    )
}

fn provider_request_invalid() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.v2.provider_request_invalid",
        "OpenCode v2 provider request was malformed",
    )
}
