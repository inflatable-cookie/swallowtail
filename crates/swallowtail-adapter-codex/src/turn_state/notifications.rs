use super::{
    ActiveTurn, MAX_ADMITTED_CHILD_THREADS, activity_notification, child_lifecycle_after_terminal,
    child_turn_mismatch, malformed_notification, observation, required_text,
};
use crate::limits::MAX_TURN_OUTPUT_BYTES;
use crate::rpc::failure;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{FailureClassification, FailureKind, FailureOrigin, FailureRecovery};
use swallowtail_runtime::{
    ActivityActor, ActivityContentStream, ActivityKind, ActivityLifecyclePhase,
    ActivityObservation, ActivityStatus, CleanupOutcome, OperationContent, RuntimeEventKind,
    RuntimeFailure, SubagentId, TerminalStatus,
};

impl ActiveTurn {
    pub(crate) fn handle_notification(
        &self,
        method: &str,
        params: &Value,
    ) -> Result<(), RuntimeFailure> {
        if matches!(method, "turn/started" | "turn/completed")
            && let Some(child) = self.verify_child_lifecycle_owner(params)?
        {
            return self.handle_child_lifecycle(method, params, child);
        }
        if self.observation.is_strict() && self.is_finished() {
            return if method == "turn/completed" && self.wire_terminal_observed() {
                Err(observation::duplicate_terminal_notification())
            } else {
                Err(observation::post_terminal_notification())
            };
        }
        let mut activity_owner = None;
        let activities = if activity_notification(method) {
            if method == "serverRequest/resolved" {
                let thread_id = required_text(params, "threadId")?;
                if thread_id != self.provider_thread_id {
                    return Err(failure(
                        "swallowtail.codex.app_server.session_id_mismatch",
                        "Codex app-server event belongs to a different provider session",
                    ));
                }
                if let Some(id) = params.get("requestId") {
                    self.callbacks.resolve_native_command(id);
                }
            } else {
                activity_owner = self.verify_activity_owner(params)?;
            }
            let activities = self
                .activity
                .lock_unpoisoned()
                .project_notification(method, params)?;
            let activities = match activity_owner.clone() {
                Some(child) => activities
                    .into_iter()
                    .map(|activity| activity.with_actor(ActivityActor::Subagent(child.clone())))
                    .collect(),
                None => activities,
            };
            self.admit_spawned_children(&activities, params)?;
            activities
        } else {
            Vec::new()
        };
        let suppress_root_assistant_activity = self.observation.is_strict()
            && activity_owner.is_none()
            && self.strict_evidence.lock_unpoisoned().suppresses_output();
        let emitted_activity = !activities.is_empty();
        for observation in activities {
            if suppress_root_assistant_activity && is_assistant_text_activity(&observation) {
                continue;
            }
            self.emit(RuntimeEventKind::Activity(observation), None)?;
        }
        match method {
            "turn/started" => {
                self.verify_turn(params)?;
                self.emit(RuntimeEventKind::Progress, None)
            }
            "item/agentMessage/delta" => {
                if activity_owner.is_some() {
                    return if emitted_activity {
                        Ok(())
                    } else {
                        self.emit(RuntimeEventKind::ProgressSnapshot, None)
                    };
                }
                self.verify_turn(params)?;
                let delta = required_text(params, "delta")?;
                if self.observation.is_strict()
                    && self.strict_evidence.lock_unpoisoned().suppresses_output()
                {
                    return Ok(());
                }
                {
                    let mut buffered = self.delta_output.lock_unpoisoned();
                    if buffered.len().saturating_add(delta.len()) > MAX_TURN_OUTPUT_BYTES {
                        return Err(failure(
                            "swallowtail.codex.app_server.turn_output_too_large",
                            "Codex app-server turn output exceeded its byte bound",
                        ));
                    }
                    buffered.push_str(delta);
                }
                match OperationContent::new(delta) {
                    Ok(content) => self.emit(RuntimeEventKind::OutputDelta, Some(content)),
                    Err(_) if delta.trim().is_empty() => Ok(()),
                    Err(_) => Err(malformed_notification()),
                }
            }
            "item/completed" => {
                if activity_owner.is_some() {
                    return if emitted_activity {
                        Ok(())
                    } else {
                        self.emit(RuntimeEventKind::ProgressSnapshot, None)
                    };
                }
                self.verify_turn(params)?;
                let item = params.get("item").ok_or_else(malformed_notification)?;
                if item.get("type").and_then(Value::as_str) == Some("agentMessage") {
                    let text = required_text(item, "text")?;
                    if self.observation.is_strict()
                        && self.strict_evidence.lock_unpoisoned().suppresses_output()
                    {
                        return if emitted_activity {
                            Ok(())
                        } else {
                            self.emit(RuntimeEventKind::ProgressSnapshot, None)
                        };
                    }
                    match OperationContent::new(text) {
                        Ok(content) => {
                            *self.final_output.lock_unpoisoned() = Some(content.clone());
                            self.emit(RuntimeEventKind::OutputAvailable, Some(content))
                        }
                        Err(_) if text.trim().is_empty() => {
                            self.emit(RuntimeEventKind::Progress, None)
                        }
                        Err(_) => Err(malformed_notification()),
                    }
                } else if emitted_activity {
                    Ok(())
                } else {
                    self.emit(RuntimeEventKind::Progress, None)
                }
            }
            "model/rerouted" if self.observation.is_strict() => {
                self.handle_strict_model_rerouted(params)
            }
            "account/updated" if self.observation.is_strict() => {
                self.handle_strict_account_updated(params)
            }
            "turn/completed" if self.observation.is_strict() => {
                self.handle_strict_turn_completed(params)
            }
            "turn/completed" => {
                self.verify_turn(params)?;
                let turn = params.get("turn").ok_or_else(malformed_notification)?;
                let status = required_text(turn, "status")?;
                let terminal = match status {
                    "completed" => TerminalStatus::Completed,
                    "interrupted" if self.timed_out.load(Ordering::SeqCst) => {
                        TerminalStatus::TimedOut
                    }
                    "interrupted" => TerminalStatus::Cancelled,
                    "failed" => {
                        TerminalStatus::ProviderFailed(swallowtail_core::SafeDiagnostic::new(
                            "swallowtail.codex.app_server.turn_failed",
                            "Codex app-server turn failed",
                        ))
                    }
                    _ => TerminalStatus::RuntimeFailed(swallowtail_core::SafeDiagnostic::new(
                        "swallowtail.codex.app_server.unknown_turn_status",
                        "Codex app-server returned an unknown turn status",
                    )),
                };
                self.finish(terminal, CleanupOutcome::NotApplicable);
                Ok(())
            }
            "error" if self.observation.is_strict() => self.handle_strict_error(params),
            "error" => {
                if let Some(child) = self.verify_child_lifecycle_owner(params)? {
                    self.verify_child_turn(&child, required_text(params, "turnId")?)?;
                    return self.emit(RuntimeEventKind::ProgressSnapshot, None);
                }
                self.verify_turn(params)?;
                self.finish(
                    TerminalStatus::ProviderFailed(swallowtail_core::SafeDiagnostic::new(
                        "swallowtail.codex.app_server.provider_error",
                        "Codex app-server reported a provider error",
                    )),
                    CleanupOutcome::NotApplicable,
                );
                Ok(())
            }
            _ if emitted_activity => Ok(()),
            _ => self.emit(RuntimeEventKind::ProgressSnapshot, None),
        }
    }

    fn handle_strict_model_rerouted(&self, params: &Value) -> Result<(), RuntimeFailure> {
        let reroute = observation::WireModelRerouted::parse(params)?;
        if reroute.thread_id != self.provider_thread_id {
            if self
                .admitted_child_threads
                .lock_unpoisoned()
                .contains(reroute.thread_id)
            {
                let child =
                    SubagentId::new(reroute.thread_id).map_err(|_| malformed_notification())?;
                self.verify_child_turn(&child, reroute.turn_id)?;
                return self.emit(RuntimeEventKind::ProgressSnapshot, None);
            }
            return Err(failure(
                "swallowtail.codex.app_server.session_id_mismatch",
                "Codex app-server event belongs to a different provider session",
            ));
        }
        self.set_provider_id(reroute.turn_id)?;
        if let Some(expected_model) = self.observation.expected_model()
            && reroute.indicates_substitution(expected_model)
        {
            self.strict_evidence
                .lock_unpoisoned()
                .record_reroute(observation::model_rerouted_diagnostic());
            self.clear_buffered_output();
        }
        self.emit(RuntimeEventKind::ProgressSnapshot, None)
    }

    fn handle_strict_account_updated(&self, params: &Value) -> Result<(), RuntimeFailure> {
        match observation::classify_active_account_update(params) {
            Ok(observation::ActiveAccountUpdate::ReverifyBeforeNextTurn)
                if self.native_approval_root.is_none() =>
            {
                self.emit(RuntimeEventKind::ProgressSnapshot, None)
            }
            Ok(observation::ActiveAccountUpdate::ReverifyBeforeNextTurn) => {
                self.strict_evidence
                    .lock_unpoisoned()
                    .record_account_invalidation(swallowtail_core::SafeDiagnostic::new(
                        "swallowtail.codex.app_server.trusted_project_account_unverified",
                        "Codex native account changed during the trusted project turn",
                    ));
                self.clear_buffered_output();
                self.emit(RuntimeEventKind::ProgressSnapshot, None)
            }
            Ok(observation::ActiveAccountUpdate::Invalidated(diagnostic)) => {
                self.strict_evidence
                    .lock_unpoisoned()
                    .record_account_invalidation(diagnostic);
                self.clear_buffered_output();
                self.emit(RuntimeEventKind::ProgressSnapshot, None)
            }
            Err(decode_error) => {
                self.clear_buffered_output();
                Err(decode_error)
            }
        }
    }

    fn handle_strict_error(&self, params: &Value) -> Result<(), RuntimeFailure> {
        if let Some(child) = self.verify_child_lifecycle_owner(params)? {
            self.verify_child_turn(&child, required_text(params, "turnId")?)?;
            return self.emit(RuntimeEventKind::ProgressSnapshot, None);
        }
        let thread_id = required_text(params, "threadId")?;
        if thread_id != self.provider_thread_id {
            return Err(failure(
                "swallowtail.codex.app_server.session_id_mismatch",
                "Codex app-server event belongs to a different provider session",
            ));
        }
        let turn_id = required_text(params, "turnId")?;
        self.set_provider_id(turn_id)?;
        let will_retry = params
            .get("willRetry")
            .and_then(Value::as_bool)
            .ok_or_else(malformed_notification)?;
        let error_payload = params.get("error").ok_or_else(malformed_notification)?;
        let parsed = observation::parse_and_classify_turn_error(
            error_payload,
            "swallowtail.codex.app_server.provider_error",
            "Codex app-server reported a provider error",
        )?;
        if will_retry {
            return self.emit(RuntimeEventKind::Progress, None);
        }
        self.strict_evidence
            .lock_unpoisoned()
            .record_terminal_error(parsed.diagnostic, parsed.typed);
        self.clear_buffered_output();
        self.emit(RuntimeEventKind::ProgressSnapshot, None)
    }

    fn handle_strict_turn_completed(&self, params: &Value) -> Result<(), RuntimeFailure> {
        let thread_id = required_text(params, "threadId")?;
        if thread_id != self.provider_thread_id {
            return Err(failure(
                "swallowtail.codex.app_server.session_id_mismatch",
                "Codex app-server event belongs to a different provider session",
            ));
        }
        let turn = params.get("turn").ok_or_else(malformed_notification)?;
        let (turn_id, status) = observation::validate_strict_turn_completed_fields(turn)?;
        self.set_provider_id(turn_id)?;
        if let Some(error_payload) = turn.get("error").filter(|value| !value.is_null()) {
            let parsed = observation::parse_and_classify_turn_error(
                error_payload,
                "swallowtail.codex.app_server.turn_failed",
                "Codex app-server turn failed",
            )?;
            self.strict_evidence
                .lock_unpoisoned()
                .record_terminal_error(parsed.diagnostic, parsed.typed);
            self.clear_buffered_output();
        }
        let latched = self
            .strict_evidence
            .lock_unpoisoned()
            .highest_priority_failure();
        let terminal = if status == "interrupted" && self.timed_out.load(Ordering::SeqCst) {
            TerminalStatus::TimedOut
        } else if status == "interrupted" && self.cancelled.load(Ordering::SeqCst) {
            TerminalStatus::Cancelled
        } else if let Some(diagnostic) = latched {
            TerminalStatus::ProviderFailed(diagnostic)
        } else {
            match status {
                "completed" => TerminalStatus::Completed,
                "interrupted" => {
                    TerminalStatus::ProviderFailed(observation::turn_interrupted_diagnostic())
                }
                "failed" => TerminalStatus::ProviderFailed(
                    swallowtail_core::SafeDiagnostic::new(
                        "swallowtail.codex.app_server.turn_failed",
                        "Codex app-server turn failed",
                    )
                    .with_failure_classification(FailureClassification::new(
                        FailureOrigin::Provider,
                        FailureKind::Unknown,
                        FailureRecovery::Unknown,
                    )),
                ),
                _ => TerminalStatus::RuntimeFailed(swallowtail_core::SafeDiagnostic::new(
                    "swallowtail.codex.app_server.unknown_turn_status",
                    "Codex app-server returned an unknown turn status",
                )),
            }
        };
        self.wire_terminal_observed.store(true, Ordering::SeqCst);
        self.finish(terminal, CleanupOutcome::NotApplicable);
        Ok(())
    }

    fn verify_activity_owner(&self, params: &Value) -> Result<Option<SubagentId>, RuntimeFailure> {
        let thread_id = required_text(params, "threadId")?;
        let turn_id = required_text(params, "turnId")?;
        if thread_id == self.provider_thread_id {
            self.set_provider_id(turn_id)?;
            Ok(None)
        } else if self
            .admitted_child_threads
            .lock_unpoisoned()
            .contains(thread_id)
        {
            let child = SubagentId::new(thread_id).map_err(|_| malformed_notification())?;
            self.verify_child_turn(&child, turn_id)?;
            Ok(Some(child))
        } else {
            Err(failure(
                "swallowtail.codex.app_server.session_id_mismatch",
                "Codex app-server event belongs to a different provider session",
            ))
        }
    }

    fn verify_child_lifecycle_owner(
        &self,
        params: &Value,
    ) -> Result<Option<SubagentId>, RuntimeFailure> {
        let thread_id = required_text(params, "threadId")?;
        if thread_id == self.provider_thread_id {
            return Ok(None);
        }
        if self.is_finished() {
            return Err(child_lifecycle_after_terminal());
        }
        if self
            .admitted_child_threads
            .lock_unpoisoned()
            .contains(thread_id)
        {
            return SubagentId::new(thread_id)
                .map(Some)
                .map_err(|_| malformed_notification());
        }
        Err(failure(
            "swallowtail.codex.app_server.lifecycle_owner_mismatch",
            "Codex app-server lifecycle belongs to an unknown operation thread",
        ))
    }

    fn handle_child_lifecycle(
        &self,
        method: &str,
        params: &Value,
        child: SubagentId,
    ) -> Result<(), RuntimeFailure> {
        let turn = params.get("turn").ok_or_else(malformed_notification)?;
        let provider_turn_id = required_text(turn, "id")?;
        let provider_status = required_text(turn, "status")?;
        let (phase, status, child_status) = match (method, provider_status) {
            ("turn/started", "inProgress") => (
                ActivityLifecyclePhase::Started,
                ActivityStatus::InProgress,
                swallowtail_runtime::SubagentStatus::Running,
            ),
            ("turn/completed", "completed") => (
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Completed,
                swallowtail_runtime::SubagentStatus::Completed,
            ),
            ("turn/completed", "failed") => (
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Failed,
                swallowtail_runtime::SubagentStatus::Failed,
            ),
            ("turn/completed", "interrupted") => (
                ActivityLifecyclePhase::Completed,
                ActivityStatus::Cancelled,
                swallowtail_runtime::SubagentStatus::Interrupted,
            ),
            _ => return Err(malformed_notification()),
        };

        match phase {
            ActivityLifecyclePhase::Started => {
                let mut turns = self.active_child_turns.lock_unpoisoned();
                if self.is_finished() {
                    return Err(child_lifecycle_after_terminal());
                }
                if turns.contains_key(child.as_str()) {
                    return Err(child_turn_mismatch());
                }
                turns.insert(child.as_str().to_owned(), provider_turn_id.to_owned());
            }
            ActivityLifecyclePhase::Completed => {
                self.verify_child_turn(&child, provider_turn_id)?;
            }
            ActivityLifecyclePhase::Updated => unreachable!("child lifecycle has no update phase"),
        }

        let observation = self
            .activity
            .lock_unpoisoned()
            .project_child_turn_lifecycle(
                child.clone(),
                provider_turn_id,
                phase,
                status,
                child_status,
            )?;
        self.emit(RuntimeEventKind::Activity(observation), None)?;

        if phase == ActivityLifecyclePhase::Completed {
            self.active_child_turns
                .lock_unpoisoned()
                .remove(child.as_str());
        }
        Ok(())
    }

    fn verify_child_turn(
        &self,
        child: &SubagentId,
        provider_turn_id: &str,
    ) -> Result<(), RuntimeFailure> {
        if self.is_finished() {
            return Err(child_lifecycle_after_terminal());
        }
        if self
            .active_child_turns
            .lock_unpoisoned()
            .get(child.as_str())
            .is_some_and(|active| active == provider_turn_id)
        {
            Ok(())
        } else {
            Err(child_turn_mismatch())
        }
    }

    fn admit_spawned_children(
        &self,
        activities: &[ActivityObservation],
        params: &Value,
    ) -> Result<(), RuntimeFailure> {
        let mut candidates = activities
            .iter()
            .filter(|activity| {
                activity.subagent_control()
                    == Some(swallowtail_core::SubagentControlActionKind::Spawn)
                    && activity.phase() == ActivityLifecyclePhase::Completed
                    && activity.status() == ActivityStatus::Completed
            })
            .flat_map(ActivityObservation::subagents)
            .map(|child| child.id().as_str().to_owned())
            .collect::<BTreeSet<_>>();
        if let Some(child) = self.spawn_confirmation_thread(params)? {
            candidates.insert(child);
        }
        if candidates.is_empty() {
            return Ok(());
        }
        let mut admitted = self.admitted_child_threads.lock_unpoisoned();
        let additional = candidates
            .iter()
            .filter(|child| !admitted.contains(*child))
            .count();
        if admitted.len().saturating_add(additional) > MAX_ADMITTED_CHILD_THREADS {
            return Err(failure(
                "swallowtail.codex.app_server.child_thread_limit_exceeded",
                "Codex app-server exceeded the operation child-thread ownership bound",
            ));
        }
        admitted.extend(candidates);
        Ok(())
    }

    /// The provider's spawn-confirmation observation (contract 045, card 199):
    /// the parent-envelope `subAgentActivity` (`kind=started`) carrying the
    /// exact `agentThreadId`. The item was already validated by the activity
    /// projection; this reads the same wire data to qualify it as admission
    /// evidence. Only the root envelope admits; a child-envelope item stays
    /// observation-only, and `interacted`/`interrupted` never admit.
    fn spawn_confirmation_thread(&self, params: &Value) -> Result<Option<String>, RuntimeFailure> {
        let Some(item) = params.get("item") else {
            return Ok(None);
        };
        if item.get("type").and_then(Value::as_str) != Some("subAgentActivity") {
            return Ok(None);
        }
        if item.get("kind").and_then(Value::as_str) != Some("started") {
            return Ok(None);
        }
        if required_text(params, "threadId")? != self.provider_thread_id {
            return Ok(None);
        }
        let child = required_text(item, "agentThreadId")?;
        SubagentId::new(child)
            .map(|id| Some(id.as_str().to_owned()))
            .map_err(|_| malformed_notification())
    }
}

fn is_assistant_text_activity(observation: &ActivityObservation) -> bool {
    observation.kind() == &ActivityKind::AssistantMessage
        || observation.content().is_some_and(|content| {
            matches!(
                content.stream(),
                ActivityContentStream::FinalAnswerText
                    | ActivityContentStream::IntermediateAssistantText
            )
        })
}
