use crate::rpc::failure;
use serde::Deserialize;
use serde_json::{Value, json};
use swallowtail_core::ExtensionNamespace;
use swallowtail_runtime::{CallbackResult, RuntimeFailure};

/// Decision value approving one initial local native command callback.
///
/// Covers initial local command decisions only, not general per-command
/// prompting or privilege escalation.
pub const CODEX_NATIVE_COMMAND_DECISION_ACCEPT: &str = "accept";

/// Decision value declining one initial local native command callback.
///
/// Covers initial local command decisions only, not general per-command
/// prompting or privilege escalation.
pub const CODEX_NATIVE_COMMAND_DECISION_DECLINE: &str = "decline";

/// Decision value cancelling one initial local native command callback.
///
/// Covers initial local command decisions only, not general per-command
/// prompting or privilege escalation.
pub const CODEX_NATIVE_COMMAND_DECISION_CANCEL: &str = "cancel";

#[expect(clippy::expect_used, reason = "static extension namespace")]
pub(crate) fn namespace() -> ExtensionNamespace {
    ExtensionNamespace::new("codex.app-server/provider-request/native-command-approval-v1")
        .expect("valid static namespace")
}

pub(crate) const METHOD: &str = "item/commandExecution/requestApproval";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandRequest<'a> {
    thread_id: &'a str,
    turn_id: &'a str,
    item_id: &'a str,
    started_at_ms: i64,
    kind: &'a str,
    command: &'a str,
    cwd: &'a str,
    environment_id: &'a str,
    approval_id: Option<&'a str>,
    additional_permissions: Option<Value>,
    network_approval_context: Option<Value>,
    proposed_execpolicy_amendment: Option<Value>,
    proposed_network_policy_amendments: Option<Value>,
    available_decisions: Option<Value>,
    #[serde(rename = "reason")]
    _reason: Option<Value>,
    #[serde(rename = "commandActions")]
    _command_actions: Option<Value>,
}

#[derive(Clone, Copy)]
pub(crate) struct Decisions {
    accept: bool,
    decline: bool,
    cancel: bool,
}

impl Decisions {
    fn allows(self, decision: &str) -> bool {
        match decision {
            CODEX_NATIVE_COMMAND_DECISION_ACCEPT => self.accept,
            CODEX_NATIVE_COMMAND_DECISION_DECLINE => self.decline,
            CODEX_NATIVE_COMMAND_DECISION_CANCEL => self.cancel,
            _ => false,
        }
    }
}

pub(crate) fn project<'a>(
    params: &'a Value,
    root: &str,
) -> Result<(&'a str, Value, Decisions), RuntimeFailure> {
    let request = CommandRequest::deserialize(params).map_err(|_| unsupported())?;
    // Under the exact granular thread policy, ordinary initial command review
    // can be offered with current native permissions. Retry and bridge callbacks
    // carry a distinct approvalId, so this path never answers those attempts.
    if request.kind != "command"
        || request.environment_id != "local"
        || request.cwd != root
        || request.thread_id.is_empty()
        || request.turn_id.is_empty()
        || request.item_id.is_empty()
        || request.started_at_ms < 0
        || request.approval_id.is_some()
        || request.additional_permissions.is_some()
        || request.network_approval_context.is_some()
        || request.proposed_execpolicy_amendment.is_some()
        || request.proposed_network_policy_amendments.is_some()
        || request.command.trim().is_empty()
        || request.command.len() > 4096
        || request.command.chars().any(char::is_control)
    {
        return Err(unsupported());
    }
    let choices = request
        .available_decisions
        .as_ref()
        .and_then(Value::as_array)
        .ok_or_else(unsupported)?;
    let offered = |decision: &str| choices.iter().any(|choice| choice == decision);
    let decisions = Decisions {
        accept: offered(CODEX_NATIVE_COMMAND_DECISION_ACCEPT),
        decline: offered(CODEX_NATIVE_COMMAND_DECISION_DECLINE),
        cancel: offered(CODEX_NATIVE_COMMAND_DECISION_CANCEL),
    };
    let allowed = [
        CODEX_NATIVE_COMMAND_DECISION_ACCEPT,
        CODEX_NATIVE_COMMAND_DECISION_DECLINE,
        CODEX_NATIVE_COMMAND_DECISION_CANCEL,
    ]
    .into_iter()
    .filter(|value| decisions.allows(value))
    .collect::<Vec<_>>();
    if allowed.is_empty() {
        return Err(unsupported());
    }
    Ok((
        request.item_id,
        json!({
            "scope": "initialLocalCommand",
            "command": request.command,
            "decisions": allowed
        }),
        decisions,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision<'a> {
    decision: &'a str,
}

pub(crate) fn response(
    decisions: Decisions,
    result: &CallbackResult,
) -> Result<Value, RuntimeFailure> {
    let CallbackResult::Success(payload) = result else {
        return Err(unsupported());
    };
    let response: Decision<'_> =
        serde_json::from_slice(payload.as_bytes()).map_err(|_| unsupported())?;
    if !decisions.allows(response.decision) {
        return Err(unsupported());
    }
    Ok(json!({"decision": response.decision}))
}

fn unsupported() -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.native_command_approval_unsupported",
        "Codex native command request or decision exceeded the admitted initial local scope",
    )
}
