use super::sessions::{SessionOutcome, session_path};
use super::{
    Attachment, CURSOR_LIMIT, Location, Page, Read, ReadControl, binding_mismatch, get, malformed,
    validate_cursor,
};
use crate::driver::{
    CONTINUITY_MAXIMUM_BYTES, CONTINUITY_MAXIMUM_ITEMS, CONTINUITY_MAXIMUM_PAGES,
    CONTINUITY_PAGE_LIMIT,
};
use crate::failure::failure;
use serde::Deserialize;
use std::collections::BTreeSet;
use swallowtail_core::{PreflightPlan, SessionRef};
use swallowtail_runtime::{
    CleanupOutcome, HostServices, OperationContent, ProviderSessionHistoryPage,
    ProviderSessionHistoryPlan, ProviderSessionHistoryRequest, ProviderSessionHistoryTotal,
    RuntimeFailure, ScopeId, SessionReplayItem, SessionReplayKind, SessionResumeBinding,
    WorkingResourceRef, page_provider_session_history_window,
    validate_provider_session_history_execution,
};

pub(crate) struct ReplayRequest<'a> {
    pub(crate) plan: &'a PreflightPlan,
    pub(crate) binding: &'a SessionResumeBinding,
    pub(crate) resource: &'a WorkingResourceRef,
    pub(crate) scope: ScopeId,
    pub(crate) control: ReadControl<'a>,
}

impl Attachment {
    #[cfg(test)]
    pub(crate) async fn resume(
        &self,
        request: ReplayRequest<'_>,
        services: &HostServices,
    ) -> Result<(), RuntimeFailure> {
        self.check_resume_binding(&request)?;
        self.read_session(request, services, async |_, _| Ok(()))
            .await?;
        Ok(())
    }

    pub(crate) async fn load(
        &self,
        request: ReplayRequest<'_>,
        services: &HostServices,
    ) -> Result<Vec<SessionReplayItem>, RuntimeFailure> {
        self.check_resume_binding(&request)?;
        self.load_bound(request, services)
            .await
            .map(|(items, _)| items)
    }

    pub(crate) async fn page_history(
        &self,
        plan: &ProviderSessionHistoryPlan,
        request: &ProviderSessionHistoryRequest,
        services: &HostServices,
    ) -> Result<ProviderSessionHistoryPage, RuntimeFailure> {
        validate_provider_session_history_execution(plan, request, services)?;
        let agreement = plan.agreement();
        let binding = agreement.binding();
        let resource = binding.working_resource().ok_or_else(binding_mismatch)?;
        let scope = ScopeId::new(format!(
            "opencode-v2.history.{}",
            request.request_id().as_str()
        ))
        .map_err(|_| binding_mismatch())?;
        let (items, cleanup) = self
            .load_bound(
                ReplayRequest {
                    plan: plan.preflight(),
                    binding,
                    resource,
                    scope,
                    control: ReadControl {
                        cancellation: Some(request.cancellation()),
                        deadline: agreement.deadline(),
                    },
                },
                services,
            )
            .await?;
        let total = ProviderSessionHistoryTotal::Exact(
            u32::try_from(items.len()).map_err(|_| replay_limit())?,
        );
        let window = page_provider_session_history_window(plan, request, items, total)?;
        ProviderSessionHistoryPage::new(plan, request, window, cleanup)
    }

    async fn load_bound(
        &self,
        request: ReplayRequest<'_>,
        services: &HostServices,
    ) -> Result<(Vec<SessionReplayItem>, CleanupOutcome), RuntimeFailure> {
        self.read_session(request, services, async |read, session| {
            let replay = read.replay(session).await?;
            // Message records omit session and directory. Recheck the lookup
            // after traversal in case the session moved or disappeared.
            read.session(session).await?;
            Ok(replay)
        })
        .await
    }

    fn check_resume_binding(&self, request: &ReplayRequest<'_>) -> Result<(), RuntimeFailure> {
        let policy = request
            .plan
            .requirements()
            .session_access_policy()
            .ok_or_else(binding_mismatch)?;
        if !request
            .binding
            .matches_attachment(request.plan, request.resource, policy)
        {
            return Err(binding_mismatch());
        }
        Ok(())
    }

    async fn read_session<T>(
        &self,
        request: ReplayRequest<'_>,
        services: &HostServices,
        operation: impl AsyncFnOnce(&Read<'_>, &SessionRef) -> Result<T, RuntimeFailure>,
    ) -> Result<(T, CleanupOutcome), RuntimeFailure> {
        let ReplayRequest {
            plan,
            binding,
            resource,
            scope,
            control,
        } = request;
        let session = binding.provider_session_ref();
        self.read(plan, resource, scope, services, control, async |read| {
            read.session(session).await?;
            operation(read, session).await
        })
        .await
    }
}

#[derive(Default)]
pub(super) struct ReplaySummary {
    pub(super) latest_user_message_id: Option<String>,
    pub(super) ends_with_idle: bool,
    pub(super) trailing_idle_outcome: Option<SessionOutcome>,
}

impl Read<'_> {
    pub(super) async fn replay(
        &self,
        session: &SessionRef,
    ) -> Result<Vec<SessionReplayItem>, RuntimeFailure> {
        self.replay_with_summary(session)
            .await
            .map(|(items, _)| items)
    }

    pub(super) async fn replay_with_summary(
        &self,
        session: &SessionRef,
    ) -> Result<(Vec<SessionReplayItem>, ReplaySummary), RuntimeFailure> {
        let directory = self.directory()?;
        let path = format!("{}/message", session_path(session)?);
        let mut next = None;
        let mut cursors = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut messages = Vec::new();
        let mut bytes = 0;
        let mut items = 0;
        let mut summary = ReplaySummary::default();
        let mut saw_any_message = false;
        for _ in 0..CONTINUITY_MAXIMUM_PAGES {
            let request = get(path.as_str()).with_query("limit", CONTINUITY_PAGE_LIMIT.to_string());
            // With no type filter all message variants participate on every page.
            // The cursor carries ordering and may not be combined with order.
            let request = match next.take() {
                Some(cursor) => request.with_query("cursor", cursor),
                None => request.with_query("order", "desc"),
            };
            let (page, size) = self.get::<Page<Message>>(request).await?;
            bytes += size;
            if bytes > CONTINUITY_MAXIMUM_BYTES || page.data.len() > CONTINUITY_PAGE_LIMIT {
                return Err(replay_limit());
            }
            if page.data.is_empty() && page.cursor.next.is_some() {
                return Err(malformed());
            }
            for message in page.data {
                if !message.id.starts_with("msg_") || !ids.insert(message.id.clone()) {
                    return Err(malformed());
                }
                if !saw_any_message {
                    saw_any_message = true;
                    if let MessageKind::Idle { outcome } = &message.kind {
                        summary.ends_with_idle = true;
                        summary.trailing_idle_outcome = *outcome;
                    }
                }
                if summary.latest_user_message_id.is_none()
                    && matches!(message.kind, MessageKind::User { .. })
                {
                    summary.latest_user_message_id = Some(message.id);
                }
                let parts = message.kind.parts(directory)?;
                items += parts.len();
                if items > CONTINUITY_MAXIMUM_ITEMS {
                    return Err(replay_limit());
                }
                messages.push(parts);
            }
            match page.cursor.next {
                Some(cursor) => {
                    validate_cursor(&cursor, CURSOR_LIMIT)?;
                    if !cursors.insert(cursor.clone()) {
                        return Err(failure(
                            "swallowtail.opencode.v2.cursor_repeated",
                            "OpenCode repeated a message pagination cursor",
                        ));
                    }
                    next = Some(cursor);
                }
                None => {
                    let replay = messages
                        .into_iter()
                        .rev()
                        .flatten()
                        .enumerate()
                        .map(|(sequence, part)| part.project(session, sequence as u64))
                        .collect::<Result<Vec<_>, _>>()?;
                    return Ok((replay, summary));
                }
            }
        }
        Err(replay_limit())
    }
}

#[derive(Deserialize)]
struct Message {
    id: String,
    #[serde(flatten)]
    kind: MessageKind,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum MessageKind {
    User {
        text: String,
        #[serde(default)]
        files: Vec<AttachmentFile>,
    },
    Assistant {
        content: Vec<AssistantPart>,
    },
    Shell {
        status: ShellStatus,
    },
    LocationSwitched {
        location: Location,
        previous: Option<PreviousLocation>,
    },
    AgentSwitched,
    ModelSwitched,
    Synthetic,
    System,
    Skill,
    Compaction,
    Idle {
        #[serde(default)]
        outcome: Option<SessionOutcome>,
    },
}

#[derive(Deserialize)]
struct PreviousLocation {
    location: Location,
}

#[derive(Deserialize)]
struct AttachmentFile {
    #[serde(rename = "data")]
    _data: String,
    #[serde(rename = "mime")]
    _mime: String,
    #[serde(rename = "source")]
    _source: FileSource,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum FileSource {
    Inline,
    Uri {
        #[serde(rename = "uri")]
        _uri: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ShellStatus {
    Running,
    Exited,
    Timeout,
    Killed,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum AssistantPart {
    Text { text: String },
    Reasoning { text: String },
    Tool { state: ToolState },
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum ToolState {
    Streaming,
    Running,
    Completed {
        content: Vec<ToolContent>,
    },
    Error {
        #[serde(default)]
        content: Vec<ToolContent>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ToolContent {
    Text {
        #[serde(rename = "text")]
        _text: String,
    },
    File {
        #[serde(rename = "uri")]
        _uri: String,
        #[serde(rename = "mime")]
        _mime: String,
    },
}

struct Part(SessionReplayKind, Option<String>);

impl MessageKind {
    fn parts(self, directory: &str) -> Result<Vec<Part>, RuntimeFailure> {
        use SessionReplayKind as Kind;
        let configuration = || Part(Kind::Configuration, None);
        let parts = match self {
            Self::User { text, files } => {
                let mut parts = vec![Part(Kind::UserMessage, Some(text))];
                parts.extend(files.into_iter().map(|_| configuration()));
                parts
            }
            Self::Assistant { content } if !content.is_empty() => {
                let mut parts = Vec::new();
                for part in content {
                    match part {
                        AssistantPart::Text { text } => {
                            parts.push(Part(Kind::AgentMessage, Some(text)))
                        }
                        AssistantPart::Reasoning { text } => {
                            parts.push(Part(Kind::AgentReasoning, Some(text)))
                        }
                        AssistantPart::Tool {
                            state: ToolState::Streaming | ToolState::Running,
                        } => parts.push(Part(Kind::ToolCall, None)),
                        AssistantPart::Tool {
                            state: ToolState::Completed { content } | ToolState::Error { content },
                        } => {
                            parts.push(Part(Kind::ToolCallUpdate, None));
                            parts.extend(
                                content
                                    .into_iter()
                                    .filter(|entry| matches!(entry, ToolContent::File { .. }))
                                    .map(|_| configuration()),
                            );
                        }
                    }
                }
                parts
            }
            Self::Shell {
                status: ShellStatus::Running,
            } => vec![Part(Kind::ToolCall, None)],
            Self::Shell { .. } => vec![Part(Kind::ToolCallUpdate, None)],
            Self::LocationSwitched { location, previous } => {
                location.check(directory)?;
                if let Some(previous) = previous {
                    previous.location.check(directory)?;
                }
                vec![configuration()]
            }
            Self::Assistant { .. }
            | Self::AgentSwitched
            | Self::ModelSwitched
            | Self::Synthetic
            | Self::System
            | Self::Skill
            | Self::Compaction
            | Self::Idle { .. } => vec![configuration()],
        };
        Ok(parts)
    }
}

impl Part {
    fn project(
        self,
        session: &SessionRef,
        sequence: u64,
    ) -> Result<SessionReplayItem, RuntimeFailure> {
        let Part(kind, text) = self;
        match text {
            Some(text) if !text.is_empty() => Ok(SessionReplayItem::with_content(
                session.clone(),
                sequence,
                kind,
                OperationContent::new(text).map_err(|_| malformed())?,
            )),
            _ => Ok(SessionReplayItem::new(session.clone(), sequence, kind)),
        }
    }
}

fn replay_limit() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.v2.replay_limit_exceeded",
        "OpenCode v2 message history exceeded the bounded replay window",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse_message(value: serde_json::Value) -> Message {
        serde_json::from_value(value).expect("valid test message")
    }

    #[test]
    fn projects_user_assistant_shell_and_metadata_messages() {
        let user = parse_message(json!({
            "id": "msg_1",
            "type": "user",
            "text": "hello",
            "files": [{ "data": "abc", "mime": "image/png", "source": { "type": "inline" } }]
        }));
        let parts = user.kind.parts("/work").unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0, SessionReplayKind::UserMessage);
        assert_eq!(parts[0].1.as_deref(), Some("hello"));
        assert_eq!(parts[1].0, SessionReplayKind::Configuration);

        let assistant = parse_message(json!({
            "id": "msg_2",
            "type": "assistant",
            "content": [
                { "type": "reasoning", "text": "thinking" },
                { "type": "tool", "state": { "status": "running" } },
                {
                    "type": "tool",
                    "state": {
                        "status": "completed",
                        "content": [
                            { "type": "text", "text": "ok" },
                            { "type": "file", "uri": "file:///a", "mime": "text/plain" }
                        ]
                    }
                },
                { "type": "text", "text": "done" }
            ]
        }));
        let parts = assistant.kind.parts("/work").unwrap();
        let kinds: Vec<_> = parts.iter().map(|part| part.0).collect();
        assert_eq!(
            kinds,
            vec![
                SessionReplayKind::AgentReasoning,
                SessionReplayKind::ToolCall,
                SessionReplayKind::ToolCallUpdate,
                SessionReplayKind::Configuration,
                SessionReplayKind::AgentMessage,
            ]
        );

        let empty_assistant = parse_message(json!({
            "id": "msg_3",
            "type": "assistant",
            "content": []
        }));
        let parts = empty_assistant.kind.parts("/work").unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].0, SessionReplayKind::Configuration);

        let running_shell = parse_message(json!({
            "id": "msg_4",
            "type": "shell",
            "status": "running"
        }));
        assert_eq!(
            running_shell.kind.parts("/work").unwrap()[0].0,
            SessionReplayKind::ToolCall
        );

        let exited_shell = parse_message(json!({
            "id": "msg_5",
            "type": "shell",
            "status": "exited"
        }));
        assert_eq!(
            exited_shell.kind.parts("/work").unwrap()[0].0,
            SessionReplayKind::ToolCallUpdate
        );

        for kind in [
            "agent-switched",
            "model-switched",
            "synthetic",
            "system",
            "skill",
            "compaction",
            "idle",
        ] {
            let msg = parse_message(json!({ "id": "msg_meta", "type": kind }));
            let parts = msg.kind.parts("/work").unwrap();
            assert_eq!(parts.len(), 1, "metadata kind {kind}");
            assert_eq!(parts[0].0, SessionReplayKind::Configuration);
        }
    }

    #[test]
    fn location_switched_checks_current_and_previous_directory() {
        let matching = parse_message(json!({
            "id": "msg_loc_ok",
            "type": "location-switched",
            "location": { "directory": "/work" },
            "previous": { "location": { "directory": "/work" } }
        }));
        assert_eq!(
            matching.kind.parts("/work").unwrap()[0].0,
            SessionReplayKind::Configuration
        );

        let bad_current = parse_message(json!({
            "id": "msg_loc_bad",
            "type": "location-switched",
            "location": { "directory": "/other" }
        }));
        assert_eq!(
            bad_current
                .kind
                .parts("/work")
                .err()
                .expect("mismatched current directory")
                .diagnostic()
                .code(),
            "swallowtail.opencode.v2.binding_mismatch"
        );

        let bad_previous = parse_message(json!({
            "id": "msg_loc_prev_bad",
            "type": "location-switched",
            "location": { "directory": "/work" },
            "previous": { "location": { "directory": "/other" } }
        }));
        assert_eq!(
            bad_previous
                .kind
                .parts("/work")
                .err()
                .expect("mismatched previous directory")
                .diagnostic()
                .code(),
            "swallowtail.opencode.v2.binding_mismatch"
        );
    }

    #[test]
    fn part_projection_omits_empty_text_and_preserves_non_empty_text() {
        let session = SessionRef::new("ses_1").unwrap();
        let with_text = Part(SessionReplayKind::UserMessage, Some("hello".to_owned()))
            .project(&session, 0)
            .unwrap();
        assert_eq!(with_text.sequence(), 0);
        assert_eq!(
            with_text.content().map(OperationContent::as_str),
            Some("hello")
        );

        let empty_text = Part(SessionReplayKind::UserMessage, Some(String::new()))
            .project(&session, 1)
            .unwrap();
        assert_eq!(empty_text.sequence(), 1);
        assert!(empty_text.content().is_none());

        let no_text = Part(SessionReplayKind::Configuration, None)
            .project(&session, 2)
            .unwrap();
        assert!(no_text.content().is_none());
    }
}
