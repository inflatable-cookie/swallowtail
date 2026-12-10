use super::{test_diagnostics, test_failure, test_resource_lease};
use crate::{
    AcpSessionConfig, AcpSessionHandle, AcpSessionOpenContext, AcpTransport, open_acp_session,
};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use swallowtail_protocol_acp::FramingLimits;
use swallowtail_runtime::{
    BoxFuture, CancellationAcknowledgement, Deadline, HostServices, InteractiveSessionHandle,
    MonotonicInstant, OneShotSignal, OperationContent, ProcessExit, ProcessHandle,
    ProcessInputChunk, ProcessOutputChunk, RequestId, RuntimeFailure, RuntimeTurnId, ScopeId,
    SessionCleanupRequest, TerminalStatus, TurnRequest,
};
use swallowtail_testkit::{FakeHost, ScriptedProcess, poll_fixture_once};

async fn open(process: Arc<dyn ProcessHandle>) -> (AcpSessionHandle, HostServices) {
    let services = FakeHost::new().services();
    let session = open_acp_session(
        AcpTransport::stdio(process, FramingLimits::default()),
        AcpSessionOpenContext {
            scope: ScopeId::new("test:session").expect("scope"),
            request_id: RequestId::new("test-acp-session").expect("request"),
            execution_host_id: services.execution_host_id().clone(),
            resource: test_resource_lease(),
            services: services.clone(),
            config: AcpSessionConfig::new("test-acp", test_diagnostics()),
        },
        |_| async { Ok("sess-1".to_owned()) },
    )
    .await
    .expect("open ACP session");
    (session, services)
}

fn prompt(name: &str) -> TurnRequest {
    TurnRequest::new(
        RuntimeTurnId::new(name).expect("turn id"),
        OperationContent::new(name).expect("content"),
    )
}

fn finish_prompt(process: &ScriptedProcess, id: u64, reason: &str) {
    process.push_stdout(
        format!(
            "{}\n",
            json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": reason}})
        )
        .into_bytes(),
    );
}

async fn close(session: AcpSessionHandle, services: HostServices) {
    let _ = Box::new(session)
        .close(
            SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(10_000))),
            services,
        )
        .await;
}

#[test]
fn completed_turn_handle_cannot_cancel_the_next_turn() {
    block_on(async {
        let process = Arc::new(
            ScriptedProcess::new()
                .with_open_output()
                .with_close_output_on_stop(),
        );
        let (mut session, services) = open(process.clone()).await;
        let mut first = session
            .start_turn(prompt("same-id"), services.clone())
            .await
            .expect("first starts");
        finish_prompt(&process, 1, "end_turn");
        assert_eq!(
            first
                .take_terminal_outcome()
                .expect("first outcome")
                .await
                .status(),
            &TerminalStatus::Completed
        );

        let mut second = session
            .start_turn(prompt("same-id"), services.clone())
            .await
            .expect("second starts");
        let acknowledgement = first
            .cancellation()
            .request()
            .await
            .expect("stale cancellation settles");
        let _ = first.close().await;
        let writes_after_stale_handle = process.written_stdin().len();
        let stops_after_stale_handle = process.force_stop_calls();

        assert_eq!(
            second
                .cancellation()
                .request()
                .await
                .expect("current turn cancels"),
            CancellationAcknowledgement::Requested
        );
        finish_prompt(&process, 2, "cancelled");
        assert_eq!(
            second
                .take_terminal_outcome()
                .expect("second outcome")
                .await
                .status(),
            &TerminalStatus::Cancelled
        );
        let _ = second.close().await;
        close(session, services).await;
        assert_eq!(
            writes_after_stale_handle, 2,
            "only the two prompts were sent"
        );
        assert_eq!(stops_after_stale_handle, 0);
        assert_eq!(
            acknowledgement,
            CancellationAcknowledgement::AlreadyRequested
        );
    });
}

struct PausedWrite {
    process: Arc<ScriptedProcess>,
    method: &'static str,
    resume: Mutex<Option<Arc<OneShotSignal>>>,
}

fn pause_prompt(process: Arc<ScriptedProcess>) -> (Arc<PausedWrite>, Arc<OneShotSignal>) {
    let resume = OneShotSignal::new();
    let transport = Arc::new(PausedWrite {
        process,
        method: "session/prompt",
        resume: Mutex::new(Some(resume.clone())),
    });
    (transport, resume)
}

impl ProcessHandle for PausedWrite {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let message: Value = serde_json::from_slice(chunk.bytes()).expect("valid wire frame");
        let resume = (message["method"] == self.method)
            .then(|| self.resume.lock().expect("resume lock").take())
            .flatten();
        let write = self.process.write_stdin(chunk);
        Box::pin(async move {
            write.await?;
            if let Some(resume) = resume {
                resume.future().await;
            }
            Ok(())
        })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.process.close_stdin()
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        self.process.read_output()
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.process.request_stop()
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.process.force_stop()
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        self.process.wait()
    }
}

#[test]
fn dropped_start_cancels_and_drains_its_prompt_before_reuse() {
    block_on(async {
        let cancel_seen = OneShotSignal::new();
        let seen = cancel_seen.clone();
        let process = Arc::new(
            ScriptedProcess::new()
                .with_open_output()
                .with_close_output_on_stop()
                .with_on_write_stdin(move |bytes, _| {
                    let message: Value = serde_json::from_slice(bytes).expect("valid wire frame");
                    if message["method"] == "session/cancel" {
                        seen.trigger();
                    }
                    Ok(())
                }),
        );
        let (transport, resume) = pause_prompt(process.clone());
        let (mut session, services) = open(transport).await;

        let mut starting = session.start_turn(prompt("abandoned"), services.clone());
        assert!(poll_fixture_once(&mut starting).is_pending());
        process.write_stdin_signal().future().await;
        drop(starting);
        resume.trigger();

        let mut next = session.start_turn(prompt("next"), services.clone());
        assert!(poll_fixture_once(&mut next).is_pending());
        cancel_seen.future().await;
        assert!(poll_fixture_once(&mut next).is_pending());
        assert_eq!(process.written_stdin().len(), 2);

        finish_prompt(&process, 1, "cancelled");
        let mut second = next
            .await
            .expect("next starts after the abandoned prompt settles");
        finish_prompt(&process, 2, "end_turn");
        assert_eq!(
            second
                .take_terminal_outcome()
                .expect("outcome")
                .await
                .status(),
            &TerminalStatus::Completed
        );
        let _ = second.close().await;
        close(session, services).await;
        let methods: Vec<_> = process
            .written_stdin()
            .iter()
            .map(|bytes| {
                let frame: Value = serde_json::from_slice(bytes).expect("valid wire frame");
                frame["method"].as_str().expect("method").to_owned()
            })
            .collect();
        assert_eq!(
            methods,
            ["session/prompt", "session/cancel", "session/prompt"]
        );
    });
}

#[test]
fn closing_a_session_interrupts_an_abandoned_prompt_write() {
    block_on(async {
        let process = Arc::new(
            ScriptedProcess::new()
                .with_open_output()
                .with_close_output_on_stop(),
        );
        let (transport, _resume) = pause_prompt(process.clone());
        let (mut session, services) = open(transport).await;

        let mut starting = session.start_turn(prompt("abandoned"), services.clone());
        assert!(poll_fixture_once(&mut starting).is_pending());
        process.write_stdin_signal().future().await;
        drop(starting);

        close(session, services).await;
        assert_eq!(process.written_stdin().len(), 1);
        assert_eq!(process.force_stop_calls(), 1);
        assert_eq!(process.wait_calls(), 1);
    });
}

#[test]
fn unpolled_session_cancellation_does_not_claim_the_request() {
    block_on(async {
        let process = Arc::new(
            ScriptedProcess::new()
                .with_open_output()
                .with_close_output_on_stop(),
        );
        let (session, services) = open(process.clone()).await;
        drop(session.cancellation().request());
        assert_eq!(process.force_stop_calls(), 0);
        let acknowledgement = session
            .cancellation()
            .request()
            .await
            .expect("force-stop succeeds");
        let calls = process.force_stop_calls();
        close(session, services).await;
        assert_eq!(acknowledgement, CancellationAcknowledgement::Requested);
        assert_eq!(calls, 1);
    });
}

#[test]
fn failed_session_cancellation_can_be_retried() {
    block_on(async {
        let process = Arc::new(
            ScriptedProcess::new()
                .with_open_output()
                .with_close_output_on_stop()
                .with_force_stop_error(test_failure("test.acp.force_stop", "force-stop refused")),
        );
        let (session, services) = open(process.clone()).await;
        let first = session.cancellation().request().await;
        let second = session.cancellation().request().await;
        close(session, services).await;
        assert!(first.is_err());
        assert!(
            second.is_err(),
            "a failed force-stop must be attempted again"
        );
        assert_eq!(process.force_stop_calls(), 2);
    });
}
