use super::interruption::{V2TurnCancellation, V2TurnDetachment};
use super::{V2SessionHandle, cleanup_from_result};
use crate::activity::{ActivityEvent, OpenCodeActivityProjection, ToolStatus};
use crate::failure::failure;
use crate::http_v2::{
    EventSubscription,
    callbacks::V2CallbackHub,
    events::{InterruptReason, V2Event, V2FormRequest, V2PermissionRequest, parse_event},
    subscribe_events,
};
use crate::managed::RetryEvidence;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use swallowtail_core::{SafeDiagnostic, sync::MutexExt as _};
use swallowtail_runtime::{
    ActivityStatus, BoxFuture, CallbackAbandonment, CallbackOperationId, CleanupOutcome,
    ControlPriority, Controlled, Deadline, DeadlineObservation, HostServices, JoinedTask,
    OperationContent, ProviderManagedRecoveryObservation, ProviderObservation, RuntimeEvent,
    RuntimeEventKind, RuntimeEventSender, RuntimeEventStream, RuntimeFailure, RuntimeTurnId,
    ScopeId, TerminalOutcome, TerminalOutcomeSender, TerminalStatus, TokenUsage,
    race_with_controls,
};

impl V2SessionHandle {
    pub(super) async fn open_turn_stream(
        &mut self,
        turn_scope: &ScopeId,
        deadline: Option<Deadline>,
        services: &HostServices,
        stream_cancelled: &Arc<AtomicBool>,
    ) -> Result<EventSubscription, RuntimeFailure> {
        let mut subscription = subscribe_events(
            turn_scope.clone(),
            &self.endpoint,
            services,
            Arc::clone(stream_cancelled),
        )?;
        // Wait for `server.connected` before enqueuing the prompt so the
        // volatile `/api/event` stream is live before execution starts.
        if let Err(error) = wait_for_sse_connected(
            &mut subscription,
            &self.provider_session_id,
            deadline,
            services,
            stream_cancelled,
        )
        .await
        {
            stream_cancelled.store(true, Ordering::SeqCst);
            let _ = subscription.close().await;
            return Err(error);
        }
        Ok(subscription)
    }
}

pub(super) struct ObservedEventStream {
    pub(super) inner: RuntimeEventStream,
    pub(super) dropped: Arc<AtomicBool>,
}

impl futures_core::Stream for ObservedEventStream {
    type Item = Result<RuntimeEvent, RuntimeFailure>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> Poll<Option<Self::Item>> {
        std::pin::Pin::new(&mut self.inner).poll_next(context)
    }
}

impl Drop for ObservedEventStream {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

pub(super) struct V2TurnPump {
    pub(super) turn_id: RuntimeTurnId,
    pub(super) inbox_id: String,
    pub(super) directory: String,
    pub(super) subscription: EventSubscription,
    pub(super) deadline: Option<Deadline>,
    pub(super) services: HostServices,
    pub(super) cancellation: Arc<V2TurnCancellation>,
    pub(super) detachment: Option<Arc<V2TurnDetachment>>,
    pub(super) events: RuntimeEventSender,
    pub(super) events_dropped: Arc<AtomicBool>,
    pub(super) terminal: TerminalOutcomeSender,
    pub(super) terminal_flag: Arc<AtomicBool>,
    pub(super) callback_hub: Option<V2CallbackHub>,
    pub(super) callback_operation: CallbackOperationId,
}

enum TurnSignal {
    Deadline,
    Closed,
    Failure(RuntimeFailure),
    Data(Vec<u8>),
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(super) async fn spawn_turn_pump(
    services: &HostServices,
    turn_scope: &ScopeId,
    pump: V2TurnPump,
    stream_cancelled: &Arc<AtomicBool>,
    callback_hub: Option<&V2CallbackHub>,
) -> Result<Box<dyn JoinedTask>, RuntimeFailure> {
    let task_service = services.task().cloned().expect("validated task service");
    let pump_slot = Arc::new(Mutex::new(Some(pump)));
    let spawned_slot = Arc::clone(&pump_slot);
    match task_service.spawn(
        turn_scope.clone(),
        Box::pin(async move {
            let Some(pump) = spawned_slot.lock_unpoisoned().take() else {
                return;
            };
            TurnPump::new(pump).run().await;
        }),
    ) {
        Ok(task) => Ok(task),
        Err(error) => {
            stream_cancelled.store(true, Ordering::SeqCst);
            let unspawned = pump_slot.lock_unpoisoned().take();
            if let Some(pump) = unspawned {
                let _ = pump.subscription.close().await;
            }
            if let Some(callbacks) = callback_hub {
                callbacks.abandon(CallbackAbandonment::Closed);
            }
            Err(error)
        }
    }
}

async fn wait_for_sse_connected(
    subscription: &mut EventSubscription,
    session_id: &str,
    deadline: Option<Deadline>,
    services: &HostServices,
    stream_cancelled: &Arc<AtomicBool>,
) -> Result<(), RuntimeFailure> {
    let mut deadline_wait =
        deadline.and_then(|deadline| services.time().map(|time| time.wait_until(deadline)));
    loop {
        match next_signal(subscription, &mut deadline_wait).await {
            TurnSignal::Deadline => {
                stream_cancelled.store(true, Ordering::SeqCst);
                return Err(failure(
                    "swallowtail.opencode.v2.sse_connect_timed_out",
                    "OpenCode v2 SSE stream did not connect before deadline",
                ));
            }
            TurnSignal::Closed => {
                return Err(failure(
                    "swallowtail.opencode.v2.sse_disconnected",
                    "OpenCode v2 SSE stream closed before server.connected",
                ));
            }
            TurnSignal::Failure(error) => return Err(error),
            TurnSignal::Data(data) => {
                // Foreign, ignored and unknown events are not the handshake.
                if matches!(parse_event(&data, session_id)?, V2Event::Connected) {
                    return Ok(());
                }
            }
        }
    }
}

async fn next_signal(
    subscription: &mut EventSubscription,
    deadline: &mut Option<BoxFuture<'static, DeadlineObservation>>,
) -> TurnSignal {
    let next = std::future::poll_fn(|context| subscription.poll_next(context));
    match race_with_controls(
        next,
        None,
        deadline.as_mut(),
        ControlPriority::ControlsFirst,
    )
    .await
    {
        Controlled::Deadline | Controlled::Cancelled => TurnSignal::Deadline,
        Controlled::Completed(Some(Ok(data))) => TurnSignal::Data(data),
        Controlled::Completed(Some(Err(error))) => TurnSignal::Failure(error),
        Controlled::Completed(None) => TurnSignal::Closed,
    }
}

enum PumpStep {
    Continue,
    Finish(TerminalStatus),
    Abort(TerminalStatus),
}

struct TurnPump {
    subscription: EventSubscription,
    services: HostServices,
    events_dropped: Arc<AtomicBool>,
    terminal: TerminalOutcomeSender,
    terminal_flag: Arc<AtomicBool>,
    state: TurnPumpState,
}

struct TurnPumpState {
    inbox_id: String,
    directory: String,
    deadline: Option<Deadline>,
    cancellation: Arc<V2TurnCancellation>,
    detachment: Option<Arc<V2TurnDetachment>>,
    events: RuntimeEventSender,
    callback_hub: Option<V2CallbackHub>,
    callback_operation: CallbackOperationId,
    sequence: u64,
    delivered: bool,
    output: Option<OperationContent>,
    usage: Option<TokenUsage>,
    usage_step_ids: BTreeSet<String>,
    tool_names: BTreeMap<String, String>,
    activity: OpenCodeActivityProjection,
    retry_evidence: RetryEvidence,
}

impl TurnPump {
    fn new(pump: V2TurnPump) -> Self {
        Self {
            subscription: pump.subscription,
            services: pump.services,
            events_dropped: pump.events_dropped,
            terminal: pump.terminal,
            terminal_flag: pump.terminal_flag,
            state: TurnPumpState {
                inbox_id: pump.inbox_id,
                directory: pump.directory,
                deadline: pump.deadline,
                cancellation: pump.cancellation,
                detachment: pump.detachment,
                events: pump.events,
                callback_hub: pump.callback_hub,
                callback_operation: pump.callback_operation,
                sequence: 2,
                delivered: false,
                output: None,
                usage: None,
                usage_step_ids: BTreeSet::new(),
                tool_names: BTreeMap::new(),
                activity: OpenCodeActivityProjection::new(pump.turn_id),
                retry_evidence: RetryEvidence::default(),
            },
        }
    }

    async fn run(mut self) {
        let (status, abort_cleanup) = self.drive_events().await;
        self.teardown_and_complete(status, abort_cleanup).await;
    }

    async fn drive_events(&mut self) -> (TerminalStatus, CleanupOutcome) {
        let mut deadline_wait = self
            .state
            .deadline
            .and_then(|deadline| self.services.time().map(|time| time.wait_until(deadline)));
        loop {
            let signal = next_signal(&mut self.subscription, &mut deadline_wait).await;
            match self.state.step_signal(signal) {
                PumpStep::Continue => {}
                PumpStep::Finish(status) => return (status, CleanupOutcome::Clean),
                PumpStep::Abort(status) => {
                    let abort = self.state.cancellation.request_bounded().await;
                    return (status, cleanup_from_result(abort.map(|_| ())));
                }
            }
        }
    }

    async fn teardown_and_complete(
        mut self,
        status: TerminalStatus,
        abort_cleanup: CleanupOutcome,
    ) {
        if let Some(budget) = &self.state.cancellation.budget {
            budget.close();
            budget.join().await;
        }
        let stream_cleanup = cleanup_from_result(self.subscription.close().await);
        let callback_cleanup = match &self.state.callback_hub {
            Some(callbacks) => {
                let reason = match &status {
                    TerminalStatus::TimedOut => CallbackAbandonment::TimedOut,
                    TerminalStatus::Cancelled => CallbackAbandonment::TurnCancelled,
                    _ => CallbackAbandonment::TurnTerminated,
                };
                callbacks.abandon_and_join(reason, &self.services).await
            }
            None => CleanupOutcome::NotApplicable,
        };
        let cleanup = CleanupOutcome::merge(
            CleanupOutcome::merge(abort_cleanup, stream_cleanup),
            callback_cleanup,
        );
        let final_status = finalize_turn_events(
            &mut self.state.activity,
            &self.state.events,
            &self.events_dropped,
            self.state.sequence,
            status,
            self.state.usage,
        );
        self.state.events.mark_terminal();
        let mut outcome = TerminalOutcome::new(final_status, cleanup);
        if let Some(output) = self.state.output {
            outcome = outcome.with_output(output);
        }
        self.terminal_flag.store(true, Ordering::SeqCst);
        let _ = self.terminal.complete(outcome);
    }
}

impl TurnPumpState {
    fn step_signal(&mut self, signal: TurnSignal) -> PumpStep {
        match signal {
            TurnSignal::Deadline => PumpStep::Abort(TerminalStatus::TimedOut),
            TurnSignal::Closed => self.handle_stream_end(SafeDiagnostic::new(
                "swallowtail.opencode.v2.sse_disconnected",
                "OpenCode v2 SSE stream disconnected before terminal state",
            )),
            TurnSignal::Failure(error) => self.handle_stream_end(error.diagnostic().clone()),
            TurnSignal::Data(data) => match self.handle_data(&data) {
                Ok(step) => step,
                Err(diagnostic) => PumpStep::Abort(TerminalStatus::RuntimeFailed(diagnostic)),
            },
        }
    }

    fn handle_stream_end(&self, fallback: SafeDiagnostic) -> PumpStep {
        if self.cancellation.is_requested() {
            return PumpStep::Finish(TerminalStatus::Cancelled);
        }
        if self
            .detachment
            .as_ref()
            .is_some_and(|detachment| detachment.is_requested())
        {
            return PumpStep::Finish(TerminalStatus::Detached);
        }
        PumpStep::Finish(TerminalStatus::RuntimeFailed(fallback))
    }

    fn handle_data(&mut self, data: &[u8]) -> Result<PumpStep, SafeDiagnostic> {
        if self.observe_retry_evidence(data)? {
            return Ok(PumpStep::Continue);
        }
        let event = parse_event(data, &self.cancellation.session_id)
            .map_err(|error| error.diagnostic().clone())?;
        self.handle_event(event)
    }

    fn observe_retry_evidence(&mut self, data: &[u8]) -> Result<bool, SafeDiagnostic> {
        let Some(budget) = &self.cancellation.budget else {
            return Ok(false);
        };
        let observation = self
            .retry_evidence
            .observe(data, &self.cancellation.session_id, &self.inbox_id, budget)
            .map_err(|error| error.diagnostic().clone())?;
        let Some(observation) = observation else {
            return Ok(false);
        };
        self.send_event(RuntimeEventKind::ProviderObservation(
            ProviderObservation::ManagedRecovery(observation),
        ))?;
        Ok(true)
    }

    fn handle_event(&mut self, event: V2Event) -> Result<PumpStep, SafeDiagnostic> {
        match event {
            V2Event::Connected
            | V2Event::Foreign
            | V2Event::Ignored
            | V2Event::SessionUsageUpdated => {
                // Session-cumulative usage must never be imported into turn usage.
                Ok(PumpStep::Continue)
            }
            V2Event::Unknown(name) => {
                self.project_activity(&ActivityEvent::Unknown(name))?;
                Ok(PumpStep::Continue)
            }
            V2Event::SessionDeleted => Ok(PumpStep::Finish(TerminalStatus::RuntimeFailed(
                SafeDiagnostic::new(
                    "swallowtail.opencode.v2.session_deleted",
                    "OpenCode v2 session was deleted while a turn was active",
                ),
            ))),
            V2Event::SessionMoved {
                directory: observed_dir,
            } => {
                if observed_dir != self.directory {
                    return Err(SafeDiagnostic::new(
                        "swallowtail.opencode.v2.binding_mismatch",
                        "OpenCode v2 session moved outside its bound working resource",
                    ));
                }
                Ok(PumpStep::Continue)
            }
            V2Event::InboxDelivered {
                inbox_id: observed_id,
            } => {
                if observed_id == self.inbox_id {
                    self.delivered = true;
                }
                Ok(PumpStep::Continue)
            }
            V2Event::InboxCancelled {
                inbox_id: observed_id,
            } => Ok(self.handle_inbox_cancelled(&observed_id)),
            // Ignore events belonging to an earlier execution window on the same session.
            _ if !self.delivered => Ok(PumpStep::Continue),
            V2Event::ExecutionStarted => {
                self.send_event(RuntimeEventKind::Progress)?;
                Ok(PumpStep::Continue)
            }
            V2Event::TextDelta {
                assistant_message_id,
                ordinal,
                delta,
            } => self.handle_text_delta(&assistant_message_id, ordinal, delta),
            V2Event::TextEnded {
                assistant_message_id,
                ordinal,
                text,
            } => self.handle_text_ended(&assistant_message_id, ordinal, text),
            V2Event::ReasoningDelta {
                assistant_message_id,
                ordinal,
                delta,
            }
            | V2Event::ReasoningEnded {
                assistant_message_id,
                ordinal,
                text: delta,
            } => self.handle_reasoning(&assistant_message_id, ordinal, delta),
            V2Event::ToolStarted {
                assistant_message_id,
                id,
                name,
            } => {
                self.tool_names.insert(id.clone(), name.clone());
                self.project_tool_state(&assistant_message_id, id, name, ToolStatus::Pending)
            }
            V2Event::ToolCalled {
                assistant_message_id,
                id,
            } => self.project_known_tool_state(&assistant_message_id, id, ToolStatus::Running),
            V2Event::ToolCompleted {
                assistant_message_id,
                id,
            } => self.project_known_tool_state(&assistant_message_id, id, ToolStatus::Completed),
            V2Event::ToolFailed {
                assistant_message_id,
                id,
            } => self.project_known_tool_state(&assistant_message_id, id, ToolStatus::Failed),
            V2Event::StepEnded {
                assistant_message_id,
                usage,
            } => {
                accumulate_usage(
                    &mut self.usage,
                    &mut self.usage_step_ids,
                    assistant_message_id.clone(),
                    usage,
                )?;
                self.project_activity(&ActivityEvent::StepFinished(assistant_message_id))?;
                Ok(PumpStep::Continue)
            }
            V2Event::StepFailed {
                assistant_message_id,
                usage: Some(observed),
            } => {
                accumulate_usage(
                    &mut self.usage,
                    &mut self.usage_step_ids,
                    assistant_message_id,
                    observed,
                )?;
                Ok(PumpStep::Continue)
            }
            V2Event::StepFailed { usage: None, .. } => Ok(PumpStep::Continue),
            V2Event::PermissionAsked(permission) => self.handle_permission_asked(permission),
            V2Event::FormCreated(form) => self.handle_form_created(form),
            V2Event::PermissionReplied { request_id } => {
                if let Some(callbacks) = &self.callback_hub {
                    callbacks.expire_provider_request(&request_id);
                }
                Ok(PumpStep::Continue)
            }
            V2Event::FormReplied { form_id } | V2Event::FormCancelled { form_id } => {
                if let Some(callbacks) = &self.callback_hub {
                    callbacks.expire_provider_request(&form_id);
                }
                Ok(PumpStep::Continue)
            }
            V2Event::ExecutionSucceeded => Ok(self.handle_execution_succeeded()),
            V2Event::ExecutionFailed => Ok(self.handle_execution_failed()),
            V2Event::ExecutionInterrupted { reason } => {
                Ok(self.handle_execution_interrupted(reason))
            }
        }
    }

    fn handle_inbox_cancelled(&self, observed_id: &str) -> PumpStep {
        if observed_id != self.inbox_id {
            return PumpStep::Continue;
        }
        if self.cancellation.is_requested() {
            return PumpStep::Finish(TerminalStatus::Cancelled);
        }
        PumpStep::Finish(TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
            "swallowtail.opencode.v2.inbox_cancelled",
            "OpenCode v2 cancelled the queued turn before execution",
        )))
    }

    fn handle_text_delta(
        &mut self,
        assistant_message_id: &str,
        ordinal: u64,
        delta: String,
    ) -> Result<PumpStep, SafeDiagnostic> {
        let part_id = format!("{assistant_message_id}:text:{ordinal}");
        self.project_activity(&ActivityEvent::Output { part_id })?;
        if let Ok(content) = OperationContent::new(delta) {
            self.send_content_event(RuntimeEventKind::OutputDelta, content)?;
        }
        Ok(PumpStep::Continue)
    }

    fn handle_text_ended(
        &mut self,
        assistant_message_id: &str,
        ordinal: u64,
        text: String,
    ) -> Result<PumpStep, SafeDiagnostic> {
        let part_id = format!("{assistant_message_id}:text:{ordinal}");
        self.project_activity(&ActivityEvent::Output { part_id })?;
        if let Ok(content) = OperationContent::new(text) {
            self.output = Some(content.clone());
            self.send_content_event(RuntimeEventKind::OutputAvailable, content)?;
        }
        Ok(PumpStep::Continue)
    }

    fn handle_reasoning(
        &mut self,
        assistant_message_id: &str,
        ordinal: u64,
        text: String,
    ) -> Result<PumpStep, SafeDiagnostic> {
        let part_id = format!("{assistant_message_id}:reasoning:{ordinal}");
        self.project_activity(&ActivityEvent::ReasoningSnapshot {
            part_id,
            text: text.clone(),
        })?;
        if let Ok(content) = OperationContent::new(text) {
            self.send_content_event(RuntimeEventKind::ReasoningProgress, content)?;
        }
        Ok(PumpStep::Continue)
    }

    fn project_known_tool_state(
        &mut self,
        assistant_message_id: &str,
        id: String,
        status: ToolStatus,
    ) -> Result<PumpStep, SafeDiagnostic> {
        let name = self
            .tool_names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "tool".to_owned());
        self.project_tool_state(assistant_message_id, id, name, status)
    }

    fn project_tool_state(
        &mut self,
        assistant_message_id: &str,
        call_id: String,
        name: String,
        status: ToolStatus,
    ) -> Result<PumpStep, SafeDiagnostic> {
        let part_id = format!("{assistant_message_id}:tool:{call_id}");
        self.project_activity(&ActivityEvent::ToolState {
            part_id,
            call_id,
            name,
            status,
        })?;
        Ok(PumpStep::Continue)
    }

    fn handle_permission_asked(
        &mut self,
        permission: V2PermissionRequest,
    ) -> Result<PumpStep, SafeDiagnostic> {
        let callbacks = self.callback_hub.as_ref().ok_or_else(|| {
            SafeDiagnostic::new(
                "swallowtail.opencode.v2.provider_request_rejected",
                "OpenCode v2 requested unsupported permission interaction",
            )
        })?;
        let callback_id = callbacks
            .enqueue_permission(
                self.callback_operation.clone(),
                self.sequence,
                self.deadline,
                permission,
            )
            .map_err(|error| error.diagnostic().clone())?;
        self.send_event(RuntimeEventKind::CallbackRequested(callback_id))?;
        Ok(PumpStep::Continue)
    }

    fn handle_form_created(&mut self, form: V2FormRequest) -> Result<PumpStep, SafeDiagnostic> {
        let callbacks = self.callback_hub.as_ref().ok_or_else(|| {
            SafeDiagnostic::new(
                "swallowtail.opencode.v2.provider_request_rejected",
                "OpenCode v2 requested unsupported form interaction",
            )
        })?;
        let callback_id = callbacks
            .enqueue_form(
                self.callback_operation.clone(),
                self.sequence,
                self.deadline,
                form,
            )
            .map_err(|error| error.diagnostic().clone())?;
        self.send_event(RuntimeEventKind::CallbackRequested(callback_id))?;
        Ok(PumpStep::Continue)
    }

    fn handle_execution_succeeded(&self) -> PumpStep {
        if self
            .cancellation
            .budget
            .as_ref()
            .is_some_and(|budget| budget.exhausted())
        {
            return PumpStep::Finish(TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                "swallowtail.opencode.managed.settlement_invalid",
                "OpenCode reported success after the gateway rejected a provider request",
            )));
        }
        if self.usage.is_some() {
            return PumpStep::Finish(TerminalStatus::Completed);
        }
        PumpStep::Finish(TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
            "swallowtail.opencode.v2.usage_missing",
            "OpenCode v2 completed without per-step token usage",
        )))
    }

    fn handle_execution_failed(&mut self) -> PumpStep {
        if let Some(budget) = &self.cancellation.budget
            && budget.exhausted()
        {
            let event =
                RuntimeEventKind::ProviderObservation(ProviderObservation::ManagedRecovery(
                    ProviderManagedRecoveryObservation::BudgetExhausted {
                        maximum_requests: budget.maximum(),
                    },
                ));
            if let Err(diagnostic) = self.send_event(event) {
                return PumpStep::Finish(TerminalStatus::RuntimeFailed(diagnostic));
            }
            return PumpStep::Finish(TerminalStatus::ProviderFailed(SafeDiagnostic::new(
                "swallowtail.opencode.managed.budget_exhausted",
                "OpenCode model gateway refused a request beyond the prompt budget",
            )));
        }
        PumpStep::Finish(TerminalStatus::ProviderFailed(SafeDiagnostic::new(
            "swallowtail.opencode.v2.provider_failed",
            "OpenCode v2 reported a provider failure",
        )))
    }

    fn handle_execution_interrupted(&self, reason: InterruptReason) -> PumpStep {
        if reason == InterruptReason::User || self.cancellation.is_requested() {
            return PumpStep::Finish(TerminalStatus::Cancelled);
        }
        PumpStep::Finish(TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
            "swallowtail.opencode.v2.execution_interrupted",
            "OpenCode v2 execution was interrupted before settlement",
        )))
    }

    fn send_event(&mut self, kind: RuntimeEventKind) -> Result<(), SafeDiagnostic> {
        self.events
            .send(RuntimeEvent::new(self.sequence, kind))
            .map_err(|error| error.diagnostic().clone())?;
        self.sequence += 1;
        Ok(())
    }

    fn send_content_event(
        &mut self,
        kind: RuntimeEventKind,
        content: OperationContent,
    ) -> Result<(), SafeDiagnostic> {
        self.events
            .send(RuntimeEvent::with_content(self.sequence, kind, content))
            .map_err(|error| error.diagnostic().clone())?;
        self.sequence += 1;
        Ok(())
    }

    fn project_activity(&mut self, event: &ActivityEvent) -> Result<(), SafeDiagnostic> {
        let observations = self
            .activity
            .project(event)
            .map_err(|error| error.diagnostic().clone())?;
        for observation in observations {
            self.send_event(RuntimeEventKind::Activity(observation))?;
        }
        Ok(())
    }
}

fn accumulate_usage(
    usage: &mut Option<TokenUsage>,
    seen_steps: &mut BTreeSet<String>,
    step_id: String,
    observed: TokenUsage,
) -> Result<(), SafeDiagnostic> {
    if !seen_steps.insert(step_id) {
        return Err(SafeDiagnostic::new(
            "swallowtail.opencode.v2.usage_duplicate",
            "OpenCode v2 repeated one step token-usage record",
        ));
    }
    *usage = match *usage {
        Some(current) => Some(current.checked_add_disjoint(observed).ok_or_else(|| {
            SafeDiagnostic::new(
                "swallowtail.opencode.v2.usage_overflow",
                "OpenCode v2 token usage exceeded the supported range",
            )
        })?),
        None => Some(observed),
    };
    Ok(())
}

fn finalize_turn_events(
    activity: &mut OpenCodeActivityProjection,
    events: &RuntimeEventSender,
    events_dropped: &AtomicBool,
    mut sequence: u64,
    mut status: TerminalStatus,
    usage: Option<TokenUsage>,
) -> TerminalStatus {
    let activity_status = match &status {
        TerminalStatus::Detached => None,
        TerminalStatus::Completed => Some(ActivityStatus::Completed),
        TerminalStatus::Cancelled | TerminalStatus::TimedOut => Some(ActivityStatus::Cancelled),
        TerminalStatus::ProviderRequestObserved(_)
        | TerminalStatus::ProviderFailed(_)
        | TerminalStatus::HostFailed(_)
        | TerminalStatus::RuntimeFailed(_) => Some(ActivityStatus::Failed),
    };
    if let Some(activity_status) = activity_status {
        match activity.complete(activity_status) {
            Ok(observations) => {
                for observation in observations {
                    if let Err(error) = events.send(RuntimeEvent::new(
                        sequence,
                        RuntimeEventKind::Activity(observation),
                    )) {
                        if !events_dropped.load(Ordering::SeqCst) {
                            status = TerminalStatus::RuntimeFailed(error.diagnostic().clone());
                        }
                        break;
                    }
                    sequence += 1;
                }
            }
            Err(error) => {
                if matches!(status, TerminalStatus::Completed) {
                    status = TerminalStatus::RuntimeFailed(error.diagnostic().clone());
                }
            }
        }
    }
    if let Some(usage) = usage
        && let Err(error) = events.send(RuntimeEvent::new(
            sequence,
            RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(usage)),
        ))
        && !events_dropped.load(Ordering::SeqCst)
    {
        status = TerminalStatus::RuntimeFailed(error.diagnostic().clone());
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managed::ControlEndpoint;
    use serde_json::{Value, json};
    use swallowtail_runtime::runtime_event_channel;

    fn test_pump_state() -> (TurnPumpState, RuntimeEventStream) {
        let (events, stream) = runtime_event_channel(64).unwrap();
        events
            .send(RuntimeEvent::new(1, RuntimeEventKind::Started))
            .unwrap();
        let turn_id = RuntimeTurnId::new("turn-1").unwrap();
        let cancellation = Arc::new(V2TurnCancellation {
            scope: ScopeId::new("opencode-v2.turn.turn-1").unwrap(),
            session_id: "ses_1".to_owned(),
            endpoint: ControlEndpoint {
                url: "http://127.0.0.1:1".to_owned(),
                auth: None,
            },
            services: HostServices::new(swallowtail_core::ExecutionHostId::new("host-1").unwrap()),
            stream_cancelled: Arc::new(AtomicBool::new(false)),
            requested: AtomicBool::new(false),
            callbacks: None,
            budget: None,
            claim: Mutex::default(),
        });
        let state = TurnPumpState {
            inbox_id: "msg_turn-1".to_owned(),
            directory: "/work".to_owned(),
            deadline: None,
            cancellation,
            detachment: None,
            events,
            callback_hub: None,
            callback_operation: CallbackOperationId::Turn(turn_id.clone()),
            sequence: 2,
            delivered: false,
            output: None,
            usage: None,
            usage_step_ids: BTreeSet::new(),
            tool_names: BTreeMap::new(),
            activity: OpenCodeActivityProjection::new(turn_id),
            retry_evidence: RetryEvidence::default(),
        };
        (state, stream)
    }

    fn feed(state: &mut TurnPumpState, event: Value) -> PumpStep {
        let bytes = serde_json::to_vec(&event).unwrap();
        state.step_signal(TurnSignal::Data(bytes))
    }

    #[test]
    fn ignores_out_of_order_events_before_matching_inbox_delivery() {
        let (mut state, _stream) = test_pump_state();

        // Premature execution/text/usage/completion events before InboxDelivered are ignored
        assert!(matches!(
            feed(
                &mut state,
                json!({
                    "type": "session.text.ended",
                    "data": { "sessionID": "ses_1", "assistantMessageID": "msg_old", "ordinal": 0, "text": "stale" }
                })
            ),
            PumpStep::Continue
        ));
        assert!(matches!(
            feed(
                &mut state,
                json!({
                    "type": "session.execution.succeeded",
                    "data": { "sessionID": "ses_1" }
                })
            ),
            PumpStep::Continue
        ));
        assert!(state.output.is_none());
        assert!(!state.delivered);

        // Foreign inbox delivery does not unlock this turn
        assert!(matches!(
            feed(
                &mut state,
                json!({
                    "type": "session.inbox.delivered",
                    "data": { "sessionID": "ses_1", "inboxID": "msg_other" }
                })
            ),
            PumpStep::Continue
        ));
        assert!(!state.delivered);

        // Matching inbox delivery unlocks event processing
        assert!(matches!(
            feed(
                &mut state,
                json!({
                    "type": "session.inbox.delivered",
                    "data": { "sessionID": "ses_1", "inboxID": "msg_turn-1" }
                })
            ),
            PumpStep::Continue
        ));
        assert!(state.delivered);
    }

    #[test]
    fn handles_out_of_order_tool_events_and_rejects_missing_or_duplicate_usage() {
        let (mut state, _stream) = test_pump_state();
        state.delivered = true;

        // ToolCalled arriving before ToolStarted is rejected as activity drift
        let PumpStep::Abort(TerminalStatus::RuntimeFailed(diag)) = feed(
            &mut state,
            json!({
                "type": "session.tool.called",
                "data": { "sessionID": "ses_1", "assistantMessageID": "msg_a1", "id": "call_1" }
            }),
        ) else {
            panic!("expected Abort(RuntimeFailed) for out-of-order tool call");
        };
        assert_eq!(diag.code(), "swallowtail.opencode.activity_invalid");

        // SessionUsageUpdated must not satisfy per-step turn usage
        assert!(matches!(
            feed(
                &mut state,
                json!({
                    "type": "session.usage.updated",
                    "data": {
                        "sessionID": "ses_1",
                        "tokens": { "input": 10, "output": 5, "reasoning": 0, "cache": { "read": 0, "write": 0 } }
                    }
                })
            ),
            PumpStep::Continue
        ));
        let PumpStep::Finish(TerminalStatus::RuntimeFailed(diag)) = feed(
            &mut state,
            json!({
                "type": "session.execution.succeeded",
                "data": { "sessionID": "ses_1" }
            }),
        ) else {
            panic!("expected Finish(RuntimeFailed) for missing step usage");
        };
        assert_eq!(diag.code(), "swallowtail.opencode.v2.usage_missing");

        // Duplicate StepEnded for the same assistantMessageID triggers Abort(usage_duplicate)
        let step_event = json!({
            "type": "session.step.ended",
            "data": {
                "sessionID": "ses_1",
                "assistantMessageID": "msg_a1",
                "tokens": { "input": 10, "output": 5, "reasoning": 0, "cache": { "read": 0, "write": 0 } }
            }
        });
        assert!(matches!(
            feed(&mut state, step_event.clone()),
            PumpStep::Continue
        ));
        let PumpStep::Abort(TerminalStatus::RuntimeFailed(diag)) = feed(&mut state, step_event)
        else {
            panic!("expected Abort(RuntimeFailed) for duplicate step usage");
        };
        assert_eq!(diag.code(), "swallowtail.opencode.v2.usage_duplicate");
    }

    #[test]
    fn aborts_on_session_move_mismatch_and_unsupported_callbacks() {
        let (mut state, _stream) = test_pump_state();
        state.delivered = true;

        // Matching directory move continues
        assert!(matches!(
            feed(
                &mut state,
                json!({
                    "type": "session.moved",
                    "data": { "sessionID": "ses_1", "location": { "directory": "/work" } }
                })
            ),
            PumpStep::Continue
        ));

        // Different directory move aborts with binding_mismatch
        let PumpStep::Abort(TerminalStatus::RuntimeFailed(diag)) = feed(
            &mut state,
            json!({
                "type": "session.moved",
                "data": { "sessionID": "ses_1", "location": { "directory": "/elsewhere" } }
            }),
        ) else {
            panic!("expected Abort on session move mismatch");
        };
        assert_eq!(diag.code(), "swallowtail.opencode.v2.binding_mismatch");

        // PermissionAsked without callback hub aborts
        let PumpStep::Abort(TerminalStatus::RuntimeFailed(diag)) = feed(
            &mut state,
            json!({
                "type": "permission.asked",
                "data": { "sessionID": "ses_1", "id": "per_1", "action": "write", "resources": ["a"] }
            }),
        ) else {
            panic!("expected Abort on unsupported permission request");
        };
        assert_eq!(
            diag.code(),
            "swallowtail.opencode.v2.provider_request_rejected"
        );
    }

    #[test]
    fn accumulate_usage_detects_overflow() {
        let mut usage = None;
        let mut seen = BTreeSet::new();
        accumulate_usage(
            &mut usage,
            &mut seen,
            "msg_1".to_owned(),
            TokenUsage::new(Some(u64::MAX), Some(1)),
        )
        .unwrap();
        let err = accumulate_usage(
            &mut usage,
            &mut seen,
            "msg_2".to_owned(),
            TokenUsage::new(Some(1), Some(0)),
        )
        .unwrap_err();
        assert_eq!(err.code(), "swallowtail.opencode.v2.usage_overflow");
    }
}
