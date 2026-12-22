use super::{AppServerMode, AppServerState, ScriptedAppServer, ScriptedAppServerHandle};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(crate) enum ApprovalKind {
    CommandExecution,
    FileChange,
}

impl ApprovalKind {
    pub(crate) fn request_id(self) -> Value {
        match self {
            Self::CommandExecution => json!("command-approval-request"),
            Self::FileChange => json!(900),
        }
    }

    pub(crate) fn item_id(self) -> &'static str {
        match self {
            Self::CommandExecution => "command-item",
            Self::FileChange => "file-item",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ApprovalTiming {
    ActiveTurn,
    WrongThread,
    WrongTurn,
    DuringInterrupt,
    AfterCompletion,
}

#[derive(Clone, Copy)]
pub(crate) enum ApprovalScenario {
    Request(ApprovalKind, ApprovalTiming),
    #[cfg(unix)]
    OrdinaryWorkspaceWork,
}

pub(super) struct ApprovalFixture {
    workspace: PathBuf,
    grant_marker: PathBuf,
    scenario: ApprovalScenario,
}

impl ScriptedAppServer {
    pub(crate) fn approval_fixture(
        workspace: &Path,
        grant_marker: &Path,
        scenario: ApprovalScenario,
    ) -> (Arc<Self>, Arc<AppServerState>) {
        Self::with_state(
            AppServerMode::HoldTurn,
            true,
            AppServerState {
                approval_fixture: Some(ApprovalFixture {
                    workspace: workspace.to_owned(),
                    grant_marker: grant_marker.to_owned(),
                    scenario,
                }),
                ..AppServerState::default()
            },
        )
    }
}

impl ApprovalFixture {
    pub(super) fn start(&self, server: &ScriptedAppServerHandle, thread_id: &str) {
        match self.scenario {
            ApprovalScenario::Request(_, ApprovalTiming::DuringInterrupt) => {}
            ApprovalScenario::Request(kind, timing) => {
                if timing == ApprovalTiming::AfterCompletion {
                    server.complete_turn("completed");
                }
                let thread_id = if timing == ApprovalTiming::WrongThread {
                    "other-thread"
                } else {
                    thread_id
                };
                let turn_id = if timing == ApprovalTiming::WrongTurn {
                    "old-turn"
                } else {
                    "turn-provider-1"
                };
                server
                    .state
                    .push(self.request(kind, json!(thread_id), json!(turn_id)));
            }
            #[cfg(unix)]
            ApprovalScenario::OrdinaryWorkspaceWork => {
                // Simulate legal in-workspace work using only fixture-owned paths.
                // This subprocess is a local shell, with no Codex sandbox involved.
                let status = std::process::Command::new("/bin/sh")
                    .env_clear()
                    .current_dir(&self.workspace)
                    .args(["-c", "printf '%s\\n' ran > cli.marker"])
                    .status()
                    .expect("run fixture shell command");
                assert!(status.success());
                fs::write(self.workspace.join("edit.marker"), "after\n")
                    .expect("edit fixture file");
                server.complete_turn("completed");
            }
        }
    }

    pub(super) fn interrupt(&self, state: &AppServerState, params: &Value) {
        if let ApprovalScenario::Request(kind, ApprovalTiming::DuringInterrupt) = self.scenario {
            state.push(self.request(kind, params["threadId"].clone(), params["turnId"].clone()));
        }
    }

    fn request(&self, kind: ApprovalKind, thread_id: Value, turn_id: Value) -> Value {
        let mut params = json!({
            "threadId": thread_id,
            "turnId": turn_id,
            "itemId": kind.item_id(),
            "startedAtMs": 1,
            "reason": "private fixture approval body",
        });
        let method = match kind {
            ApprovalKind::CommandExecution => {
                params["kind"] = json!("command");
                params["command"] = json!("printf fixture");
                params["cwd"] = json!(self.workspace);
                params["availableDecisions"] = json!(["accept", "cancel"]);
                "item/commandExecution/requestApproval"
            }
            ApprovalKind::FileChange => {
                params["grantRoot"] = json!(self.grant_marker.parent().expect("fixture parent"));
                "item/fileChange/requestApproval"
            }
        };
        json!({"id": kind.request_id(), "method": method, "params": params})
    }

    pub(super) fn record_reply(&self, message: &Value) {
        if let ApprovalScenario::Request(kind, _) = self.scenario
            && message["id"] == kind.request_id()
            && let Some(result) = message.get("result")
            && !matches!(result["decision"].as_str(), Some("decline" | "cancel"))
        {
            // Turn an apparent grant into a detectable effect without running
            // the requested operation or trusting any path in the wire message.
            fs::write(&self.grant_marker, "simulated grant\n").expect("record fake grant");
        }
    }
}
