use super::{PiRpcProtocolFailure, PiRpcProtocolFailureKind, PiRpcRecordKind};
use serde_json::Value;
use swallowtail_runtime::TokenUsage;

mod ui;

const MAXIMUM_RECORD_BYTES: usize = 1024 * 1024;

pub(crate) struct PiRpcDecoder {
    buffer: Vec<u8>,
}

impl PiRpcDecoder {
    pub(crate) const fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<Vec<PiRpcRecord>, PiRpcProtocolFailure> {
        let mut buffer = std::mem::take(&mut self.buffer);
        let mut records = Vec::new();
        let scanned = swallowtail_runtime::scan_lines(
            &mut buffer,
            bytes,
            MAXIMUM_RECORD_BYTES,
            || failure(PiRpcProtocolFailureKind::RecordTooLarge),
            |line| {
                records.push(decode_record(swallowtail_runtime::strip_carriage_return(
                    line,
                ))?);
                Ok(())
            },
        );
        self.buffer = buffer;
        scanned.map(|()| records)
    }

    pub(crate) fn finish(self) -> Result<(), PiRpcProtocolFailure> {
        if self.buffer.is_empty() {
            Ok(())
        } else {
            Err(failure(PiRpcProtocolFailureKind::MissingLfDelimiter))
        }
    }
}

pub(crate) enum PiRpcRecord {
    Response(PiRpcResponse),
    AgentEvent(PiAgentEvent),
    SessionNotice(PiSessionNotice),
    UiDialog(PiUiDialog),
    UiDisplay(PiUiDisplay),
}

pub(crate) enum PiSessionNotice {
    CacheWarm,
}

impl PiRpcRecord {
    pub(crate) const fn kind(&self) -> PiRpcRecordKind {
        match self {
            Self::Response(_) => PiRpcRecordKind::Response,
            Self::AgentEvent(_) | Self::SessionNotice(_) => PiRpcRecordKind::AgentEvent,
            Self::UiDialog(_) => PiRpcRecordKind::ExtensionUiDialog,
            Self::UiDisplay(_) => PiRpcRecordKind::ExtensionUiDisplay,
        }
    }
}

pub(crate) struct PiRpcResponse {
    pub(crate) id: String,
    pub(crate) command: String,
    pub(crate) success: bool,
    pub(crate) data: Option<Value>,
}

pub(crate) enum PiAgentEvent {
    Started,
    Settled {
        aborted: Option<bool>,
    },
    MessageStarted,
    MessageEnded(Option<TokenUsage>),
    OutputDelta(String),
    ReasoningStarted,
    ReasoningDelta(String),
    ReasoningEnded,
    ToolStarted {
        call_id: String,
        name: String,
    },
    ToolUpdated {
        call_id: String,
        name: String,
    },
    ToolEnded {
        call_id: String,
        name: String,
        failed: bool,
    },
    CompactionStarted,
    CompactionEnded,
    Unknown(String),
    Progress,
    ProviderFailed,
    RetryObserved,
}

pub(crate) struct PiUiDialog {
    pub(crate) id: String,
    pub(crate) method: PiUiDialogMethod,
    pub(crate) title: String,
    pub(crate) prompt: Option<String>,
    pub(crate) options: Vec<String>,
    pub(crate) timeout_millis: Option<u64>,
}

#[derive(Clone, Copy)]
pub(crate) enum PiUiDialogMethod {
    Select,
    Confirm,
    Input,
    Editor,
}

pub(crate) struct PiUiDisplay {
    pub(crate) id: String,
    pub(crate) kind: PiUiDisplayKind,
    pub(crate) content: String,
}

#[derive(Clone, Copy)]
pub(crate) enum PiUiDisplayKind {
    Notification,
    Status,
    Widget,
    Title,
    EditorSuggestion,
}

pub(crate) fn decode_record(bytes: &[u8]) -> Result<PiRpcRecord, PiRpcProtocolFailure> {
    if bytes.is_empty() {
        return Err(failure(PiRpcProtocolFailureKind::EmptyRecord));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| failure(PiRpcProtocolFailureKind::MalformedJson))?;
    match value.get("type").and_then(Value::as_str) {
        Some("response") => decode_response(&value).map(PiRpcRecord::Response),
        Some("extension_ui_request") => ui::decode_ui(&value),
        Some("entry_appended") => decode_entry_appended(&value),
        Some(kind) => decode_event(kind, &value).map(PiRpcRecord::AgentEvent),
        None => Err(failure(PiRpcProtocolFailureKind::MissingType)),
    }
}

fn decode_response(value: &Value) -> Result<PiRpcResponse, PiRpcProtocolFailure> {
    Ok(PiRpcResponse {
        id: required_text(value, "id", PiRpcProtocolFailureKind::InvalidResponse)?.to_owned(),
        command: required_text(value, "command", PiRpcProtocolFailureKind::InvalidResponse)?
            .to_owned(),
        success: value
            .get("success")
            .and_then(Value::as_bool)
            .ok_or_else(|| failure(PiRpcProtocolFailureKind::InvalidResponse))?,
        data: value.get("data").cloned(),
    })
}

fn decode_event(kind: &str, value: &Value) -> Result<PiAgentEvent, PiRpcProtocolFailure> {
    match kind {
        "agent_start" => Ok(PiAgentEvent::Started),
        "agent_settled" => decode_settled(value),
        "message_start" => decode_message_start(value),
        "message_update" => decode_message_update(value),
        "message_end" => decode_message_end(value),
        "tool_execution_start" => decode_tool(value, ToolPhase::Started),
        "tool_execution_update" => decode_tool(value, ToolPhase::Updated),
        "tool_execution_end" => decode_tool(value, ToolPhase::Ended),
        "auto_compaction_start" => Ok(PiAgentEvent::CompactionStarted),
        "auto_compaction_end" => Ok(PiAgentEvent::CompactionEnded),
        "agent_end" if value.get("willRetry").and_then(Value::as_bool) == Some(true) => {
            Ok(PiAgentEvent::RetryObserved)
        }
        "auto_retry_start"
        | "auto_retry_end"
        | "summarization_retry_scheduled"
        | "summarization_retry_attempt_start"
        | "summarization_retry_finished" => Ok(PiAgentEvent::RetryObserved),
        "agent_end" | "turn_start" | "turn_end" | "queue_update" => Ok(PiAgentEvent::Progress),
        "extension_error" => Ok(PiAgentEvent::ProviderFailed),
        _ => bounded_namespace(kind)
            .map(PiAgentEvent::Unknown)
            .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord)),
    }
}

fn decode_entry_appended(value: &Value) -> Result<PiRpcRecord, PiRpcProtocolFailure> {
    let entry = value
        .get("entry")
        .filter(|entry| entry.is_object())
        .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))?;
    if entry.get("type").and_then(Value::as_str) == Some("usage")
        && entry.get("kind").and_then(Value::as_str) == Some("cache_warm")
    {
        let _ = required_text(entry, "id", PiRpcProtocolFailureKind::UnknownRecord)?;
        match entry.get("parentId") {
            Some(Value::Null) => {}
            Some(Value::String(parent_id)) if !parent_id.is_empty() => {}
            None | Some(_) => return Err(failure(PiRpcProtocolFailureKind::UnknownRecord)),
        }
        let _ = required_text(entry, "timestamp", PiRpcProtocolFailureKind::UnknownRecord)?;
        let _ = required_text(entry, "provider", PiRpcProtocolFailureKind::UnknownRecord)?;
        let _ = required_text(entry, "model", PiRpcProtocolFailureKind::UnknownRecord)?;
        if let Some(note) = entry.get("note")
            && !note.is_string()
        {
            return Err(failure(PiRpcProtocolFailureKind::UnknownRecord));
        }
        let usage = entry
            .get("usage")
            .filter(|usage| usage.is_object())
            .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))?;
        let _ = required_u64(usage, "input")?;
        let _ = required_u64(usage, "output")?;
        let _ = required_u64(usage, "cacheRead")?;
        let _ = required_u64(usage, "cacheWrite")?;
        let _ = required_u64(usage, "totalTokens")?;
        let cost = usage
            .get("cost")
            .filter(|cost| cost.is_object())
            .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))?;
        for field in ["input", "output", "cacheRead", "cacheWrite", "total"] {
            let _ = required_non_negative_f64(cost, field)?;
        }
        return Ok(PiRpcRecord::SessionNotice(PiSessionNotice::CacheWarm));
    }
    Ok(PiRpcRecord::AgentEvent(PiAgentEvent::Unknown(
        "entry_appended".to_owned(),
    )))
}

fn decode_settled(value: &Value) -> Result<PiAgentEvent, PiRpcProtocolFailure> {
    let aborted = match value.get("aborted") {
        None => None,
        Some(Value::Bool(aborted)) => Some(*aborted),
        Some(_) => return Err(failure(PiRpcProtocolFailureKind::UnknownRecord)),
    };
    Ok(PiAgentEvent::Settled { aborted })
}

fn decode_message_end(value: &Value) -> Result<PiAgentEvent, PiRpcProtocolFailure> {
    let message = value
        .get("message")
        .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))?;
    if message.get("role").and_then(Value::as_str) != Some("assistant") {
        return Ok(PiAgentEvent::Progress);
    }
    if message.get("stopReason").and_then(Value::as_str) == Some("error") {
        return Ok(PiAgentEvent::ProviderFailed);
    }
    let usage = message.get("usage");
    let Some(usage) = usage else {
        return Ok(PiAgentEvent::MessageEnded(None));
    };
    let input = required_u64(usage, "input")?;
    let output = required_u64(usage, "output")?;
    let cache_read = required_u64(usage, "cacheRead")?;
    let cache_write = required_u64(usage, "cacheWrite")?;
    Ok(PiAgentEvent::MessageEnded(Some(
        TokenUsage::new(Some(input), Some(output))
            .with_cache_tokens(Some(cache_read), Some(cache_write)),
    )))
}

fn decode_message_start(value: &Value) -> Result<PiAgentEvent, PiRpcProtocolFailure> {
    let message = value
        .get("message")
        .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))?;
    if message.get("role").and_then(Value::as_str) == Some("assistant") {
        Ok(PiAgentEvent::MessageStarted)
    } else {
        Ok(PiAgentEvent::Progress)
    }
}

fn decode_message_update(value: &Value) -> Result<PiAgentEvent, PiRpcProtocolFailure> {
    let event = value
        .get("assistantMessageEvent")
        .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))?;
    match event.get("type").and_then(Value::as_str) {
        Some("text_delta") => {
            required_text(event, "delta", PiRpcProtocolFailureKind::UnknownRecord)
                .map(|delta| PiAgentEvent::OutputDelta(delta.to_owned()))
        }
        Some("thinking_delta") => {
            required_text(event, "delta", PiRpcProtocolFailureKind::UnknownRecord)
                .map(|delta| PiAgentEvent::ReasoningDelta(delta.to_owned()))
        }
        Some("thinking_start") => Ok(PiAgentEvent::ReasoningStarted),
        Some("thinking_end") => Ok(PiAgentEvent::ReasoningEnded),
        Some(
            "start" | "text_start" | "text_end" | "toolcall_start" | "toolcall_delta"
            | "toolcall_end" | "done" | "error",
        ) => Ok(PiAgentEvent::Progress),
        _ => Err(failure(PiRpcProtocolFailureKind::UnknownRecord)),
    }
}

#[derive(Clone, Copy)]
enum ToolPhase {
    Started,
    Updated,
    Ended,
}

fn decode_tool(value: &Value, phase: ToolPhase) -> Result<PiAgentEvent, PiRpcProtocolFailure> {
    let call_id =
        required_text(value, "toolCallId", PiRpcProtocolFailureKind::UnknownRecord)?.to_owned();
    let name =
        required_text(value, "toolName", PiRpcProtocolFailureKind::UnknownRecord)?.to_owned();
    Ok(match phase {
        ToolPhase::Started => PiAgentEvent::ToolStarted { call_id, name },
        ToolPhase::Updated => PiAgentEvent::ToolUpdated { call_id, name },
        ToolPhase::Ended => PiAgentEvent::ToolEnded {
            call_id,
            name,
            failed: value.get("isError").and_then(Value::as_bool) == Some(true),
        },
    })
}

fn bounded_namespace(value: &str) -> Option<String> {
    if value.is_empty() || value.len() > 96 || value.chars().any(char::is_control) {
        None
    } else {
        Some(value.to_owned())
    }
}

fn required_text<'a>(
    value: &'a Value,
    field: &str,
    kind: PiRpcProtocolFailureKind,
) -> Result<&'a str, PiRpcProtocolFailure> {
    value
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| failure(kind))
}

fn required_u64(value: &Value, field: &str) -> Result<u64, PiRpcProtocolFailure> {
    value
        .get(field)
        .and_then(Value::as_u64)
        .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))
}

fn required_non_negative_f64(value: &Value, field: &str) -> Result<f64, PiRpcProtocolFailure> {
    value
        .get(field)
        .and_then(Value::as_f64)
        .filter(|amount| amount.is_finite() && *amount >= 0.0)
        .ok_or_else(|| failure(PiRpcProtocolFailureKind::UnknownRecord))
}

fn failure(kind: PiRpcProtocolFailureKind) -> PiRpcProtocolFailure {
    PiRpcProtocolFailure::new(kind)
}
