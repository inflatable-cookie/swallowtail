use crate::access::{Access, AccessFailure, AccessStop, missing};
use crate::wire::{Decoder, StreamState, Update, stream_failure};
use crate::{EndpointDescriptor, failure};
use std::future::poll_fn;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::task::Poll;
use swallowtail_core::{CancellationScope, ModelId, PreflightPlan};
use swallowtail_protocol_openai_chat::{ProtocolError, SseRecord};
use swallowtail_runtime::{
    BoxEventStream, BoxFuture, CancellationControl, CleanupOutcome, Deadline, HostServices,
    ImmediateCancellation, JoinedTask, OperationContent, ProviderCancellationOutcome,
    ProviderObservation, RequestId, RunHandle, RuntimeEventKind, RuntimeEventSender,
    RuntimeFailure, RuntimeRunId, ScopeId, StructuredRunRequest, TerminalOutcome, TerminalStatus,
    cleanup_result, emit, emit_content, provider_status, runtime_event_channel,
    terminal_outcome_channel,
};
use swallowtail_transport_http::{
    DEFAULT_TRANSFER_TIMEOUT, HttpRequest, HttpTransport, Method, StreamItem, Subscription,
};

const EVENT_CAPACITY: usize = 64;
const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;
type ChatSubscription = Subscription<SseRecord, ProtocolError>;

pub(crate) fn start(
    endpoint: &EndpointDescriptor,
    plan: &PreflightPlan,
    request: &StructuredRunRequest,
    body: Vec<u8>,
    services: HostServices,
) -> Result<Box<dyn RunHandle>, RuntimeFailure> {
    services.require_execution_host(plan.execution_host_id())?;
    let task_service = services.task().ok_or_else(|| missing("task"))?.clone();
    let time = services.time().ok_or_else(|| missing("time"))?;
    if services.blocking_work().is_none() {
        return Err(missing("blocking-work"));
    }
    let deadline = request.deadline();
    if deadline.is_some_and(|deadline| time.now() >= deadline.instant()) {
        return Err(failure(
            "swallowtail.openai_compatible.deadline_elapsed",
            "The Chat Completions deadline elapsed before dispatch",
        ));
    }
    let id = format!("openai-compatible:run:{}", request.request_id().as_str());
    let scope = ScopeId::new(id.clone()).map_err(|_| {
        failure(
            "swallowtail.openai_compatible.scope_invalid",
            "The chat scope was invalid",
        )
    })?;
    let run_id = RuntimeRunId::new(id).map_err(|_| {
        failure(
            "swallowtail.openai_compatible.run_id_invalid",
            "The chat run id was invalid",
        )
    })?;
    let (events, event_stream) = runtime_event_channel(EVENT_CAPACITY)?;
    let (terminal, terminal_future) = terminal_outcome_channel();
    let cancellation = Arc::new(ImmediateCancellation::new(CancellationScope::StructuredRun));
    let cleanup = Arc::new(OnceLock::new());
    let work = Exchange {
        endpoint: endpoint.clone(),
        plan: plan.clone(),
        body,
        deadline,
        scope: scope.clone(),
        services,
    };
    let task = task_service.spawn(
        scope,
        Box::pin({
            let cancellation = Arc::clone(&cancellation);
            let cleanup = Arc::clone(&cleanup);
            async move {
                let outcome = work.run(&events, &cancellation).await;
                let _ = cleanup.set(outcome.cleanup().clone());
                let _ = terminal.complete(outcome);
                events.mark_terminal();
            }
        }),
    )?;
    Ok(Box::new(ChatHandle {
        request_id: request.request_id().clone(),
        run_id,
        events: Some(Box::pin(event_stream)),
        terminal: Some(Box::pin(terminal_future)),
        cancellation,
        cleanup,
        task: Some(task),
    }))
}

struct Exchange {
    endpoint: EndpointDescriptor,
    plan: PreflightPlan,
    body: Vec<u8>,
    deadline: Option<Deadline>,
    scope: ScopeId,
    services: HostServices,
}

impl Exchange {
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    async fn run(
        self,
        events: &RuntimeEventSender,
        cancellation: &ImmediateCancellation,
    ) -> TerminalOutcome {
        let time = self.services.time().expect("time checked before spawn");
        let access = match Access::acquire(
            &self.endpoint,
            &self.plan,
            &self.scope,
            &self.services,
            self.deadline,
            Some(cancellation),
        )
        .await
        {
            Ok(access) => access,
            Err(AccessFailure::Host(error, cleanup)) => {
                return TerminalOutcome::new(
                    TerminalStatus::HostFailed(error.diagnostic().clone()),
                    cleanup,
                );
            }
            Err(AccessFailure::Stopped(stop, cleanup)) => {
                let status = match stop {
                    AccessStop::Cancelled => TerminalStatus::Cancelled,
                    AccessStop::TimedOut => TerminalStatus::TimedOut,
                };
                return TerminalOutcome::new(status, cleanup);
            }
        };
        let stop = pre_dispatch_stop(cancellation.is_requested(), || {
            self.deadline
                .is_some_and(|deadline| time.now() >= deadline.instant())
        });
        if let Some(status) = stop {
            return stopped_before_dispatch(status, access.release().await);
        }
        let (result, stream_cleanup) = {
            let request = HttpRequest::new(Method::Post, "chat/completions")
                .with_header("content-type", "application/json")
                .with_header("accept", "text/event-stream")
                .with_transfer_timeout(DEFAULT_TRANSFER_TIMEOUT)
                .with_body(self.body);
            match access.request(request).and_then(|(base, request)| {
                HttpTransport::new()
                    .subscribe(
                        self.scope,
                        base,
                        request,
                        Decoder::default(),
                        &self.services,
                        Arc::new(AtomicBool::new(false)),
                    )
                    .map_err(|_| {
                        failure(
                            "swallowtail.openai_compatible.transport_rejected",
                            "The chat exchange could not start",
                        )
                    })
            }) {
                Ok(mut subscription) => {
                    let result = pump(
                        &mut subscription,
                        self.plan.model_id().expect("preflight requires a model"),
                        &self.endpoint,
                        events,
                        cancellation,
                        self.deadline.map(|deadline| time.wait_until(deadline)),
                    )
                    .await;
                    let cleanup =
                        cleanup_result(subscription.close().await.map_err(stream_failure));
                    (result, cleanup)
                }
                Err(error) => (
                    RunResult::ProviderFailed(error),
                    CleanupOutcome::NotApplicable,
                ),
            }
        };
        let cleanup = stream_cleanup.merge(access.release().await);
        match result {
            RunResult::Succeeded(output) => {
                TerminalOutcome::new(TerminalStatus::Completed, cleanup).with_output(output)
            }
            RunResult::Cancelled => cancelled(cleanup),
            RunResult::TimedOut => TerminalOutcome::new(TerminalStatus::TimedOut, cleanup)
                .with_provider_cancellation(ProviderCancellationOutcome::Unconfirmed),
            RunResult::ProviderFailed(error) => {
                TerminalOutcome::new(provider_status(error), cleanup)
            }
            RunResult::RuntimeFailed(error) => TerminalOutcome::new(
                TerminalStatus::RuntimeFailed(error.diagnostic().clone()),
                cleanup,
            ),
        }
    }
}

fn pre_dispatch_stop(
    cancelled: bool,
    deadline_elapsed: impl FnOnce() -> bool,
) -> Option<TerminalStatus> {
    if cancelled {
        Some(TerminalStatus::Cancelled)
    } else if deadline_elapsed() {
        Some(TerminalStatus::TimedOut)
    } else {
        None
    }
}

fn stopped_before_dispatch(status: TerminalStatus, cleanup: CleanupOutcome) -> TerminalOutcome {
    TerminalOutcome::new(status, cleanup)
}

enum RunResult {
    Succeeded(OperationContent),
    Cancelled,
    TimedOut,
    ProviderFailed(RuntimeFailure),
    RuntimeFailed(RuntimeFailure),
}

enum Signal {
    Cancelled,
    Deadline,
    Record(
        Option<
            Result<StreamItem<SseRecord>, swallowtail_transport_http::StreamError<ProtocolError>>,
        >,
    ),
}

async fn pump(
    subscription: &mut ChatSubscription,
    model: &ModelId,
    endpoint: &EndpointDescriptor,
    events: &RuntimeEventSender,
    cancellation: &ImmediateCancellation,
    mut deadline: Option<BoxFuture<'static, swallowtail_runtime::DeadlineObservation>>,
) -> RunResult {
    let mut sequence = 0;
    if let Err(error) = emit(events, &mut sequence, RuntimeEventKind::Started) {
        return RunResult::RuntimeFailed(error);
    }
    let mut output = String::new();
    let mut emitted = 0;
    let mut state = StreamState::default();
    let mut wait_cancelled = cancellation.wait_requested();
    loop {
        let signal = poll_fn(|context| {
            if wait_cancelled.as_mut().poll(context).is_ready() {
                return Poll::Ready(Signal::Cancelled);
            }
            if deadline
                .as_mut()
                .is_some_and(|wait| wait.as_mut().poll(context).is_ready())
            {
                return Poll::Ready(Signal::Deadline);
            }
            subscription.poll_next(context).map(Signal::Record)
        })
        .await;
        let record = match signal {
            Signal::Cancelled => return RunResult::Cancelled,
            Signal::Deadline => return RunResult::TimedOut,
            Signal::Record(Some(Ok(StreamItem::Body(record)))) => record,
            Signal::Record(Some(Ok(StreamItem::Headers(_)))) => continue,
            Signal::Record(Some(Err(error))) => {
                return RunResult::ProviderFailed(stream_failure(error));
            }
            Signal::Record(None) => {
                return RunResult::ProviderFailed(failure(
                    "swallowtail.openai_compatible.stream_disconnected",
                    "The chat stream ended before its completion marker",
                ));
            }
        };
        match state.apply(record, model, endpoint) {
            Ok(Update::Chunk { text, usage }) => {
                if let Err(result) =
                    append_text(&mut output, &mut emitted, text, events, &mut sequence)
                {
                    return result;
                }
                if let Some(usage) = usage
                    && let Err(error) = emit(
                        events,
                        &mut sequence,
                        RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(usage)),
                    )
                {
                    return RunResult::RuntimeFailed(error);
                }
            }
            Ok(Update::Complete) => return complete(output, events, &mut sequence),
            Err(error) => return RunResult::ProviderFailed(error),
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
fn append_text(
    output: &mut String,
    emitted: &mut usize,
    text: Option<String>,
    events: &RuntimeEventSender,
    sequence: &mut u64,
) -> Result<(), RunResult> {
    if let Some(text) = text {
        if output.len().saturating_add(text.len()) > OUTPUT_LIMIT {
            return Err(RunResult::ProviderFailed(failure(
                "swallowtail.openai_compatible.output_limit",
                "Chat output exceeded the adapter byte limit",
            )));
        }
        output.push_str(&text);
        // The runtime content type rejects blank deltas. Carry whitespace into
        // the next text event and retain trailing whitespace in the final output.
        if !text.trim().is_empty() {
            let content = OperationContent::new(&output[*emitted..])
                .expect("text was checked before reporting");
            emit_content(events, sequence, RuntimeEventKind::OutputDelta, content)
                .map_err(RunResult::RuntimeFailed)?;
            *emitted = output.len();
        }
    }
    Ok(())
}

fn complete(output: String, events: &RuntimeEventSender, sequence: &mut u64) -> RunResult {
    let Ok(output) = OperationContent::new(output) else {
        return RunResult::ProviderFailed(failure(
            "swallowtail.openai_compatible.output_missing",
            "The chat stream completed without text output",
        ));
    };
    match emit_content(
        events,
        sequence,
        RuntimeEventKind::OutputAvailable,
        output.clone(),
    ) {
        Ok(()) => RunResult::Succeeded(output),
        Err(error) => RunResult::RuntimeFailed(error),
    }
}

fn cancelled(cleanup: CleanupOutcome) -> TerminalOutcome {
    TerminalOutcome::new(TerminalStatus::Cancelled, cleanup)
        .with_provider_cancellation(ProviderCancellationOutcome::Unconfirmed)
}

struct ChatHandle {
    request_id: RequestId,
    run_id: RuntimeRunId,
    events: Option<BoxEventStream>,
    terminal: Option<BoxFuture<'static, TerminalOutcome>>,
    cancellation: Arc<ImmediateCancellation>,
    cleanup: Arc<OnceLock<CleanupOutcome>>,
    task: Option<Box<dyn JoinedTask>>,
}

impl RunHandle for ChatHandle {
    fn request_id(&self) -> &RequestId {
        &self.request_id
    }
    fn run_id(&self) -> &RuntimeRunId {
        &self.run_id
    }
    fn take_events(&mut self) -> Option<BoxEventStream> {
        self.events.take()
    }
    fn cancellation(&self) -> &dyn CancellationControl {
        self.cancellation.as_ref()
    }
    fn take_terminal_outcome(&mut self) -> Option<BoxFuture<'static, TerminalOutcome>> {
        self.terminal.take()
    }
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    fn close(mut self: Box<Self>) -> BoxFuture<'static, CleanupOutcome> {
        Box::pin(async move {
            let _ = self.cancellation.request().await;
            let joined = cleanup_result(self.task.take().expect("handle owns task").join().await);
            joined.merge(
                self.cleanup
                    .get()
                    .cloned()
                    .unwrap_or(CleanupOutcome::NotApplicable),
            )
        })
    }
}

impl Drop for ChatHandle {
    fn drop(&mut self) {
        drop(self.cancellation.request());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_dispatch_stops_have_no_provider_cancellation_evidence() {
        for (cancelled, elapsed, expected) in [
            (true, false, TerminalStatus::Cancelled),
            (false, true, TerminalStatus::TimedOut),
        ] {
            let status = pre_dispatch_stop(cancelled, || elapsed).expect("run stops");
            let outcome = stopped_before_dispatch(status, CleanupOutcome::NotApplicable);
            assert_eq!(outcome.status(), &expected);
            assert_eq!(outcome.cleanup(), &CleanupOutcome::NotApplicable);
            assert_eq!(outcome.provider_cancellation(), None);
        }
        assert!(pre_dispatch_stop(false, || false).is_none());
    }
}
