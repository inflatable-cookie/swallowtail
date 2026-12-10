use crate::exec_events::ExecEventParser;
use crate::exec_handle::ProcessCancellation;
use crate::exec_input::SharedExecMaterializations;
use crate::process_close::force_cleanup;
use std::future::{Future, poll_fn};
use std::sync::Arc;
use std::task::Poll;
use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, DeadlineObservation, DebugObservationKind, HostServices,
    ProcessHandle, ProcessOutputStream, RuntimeEventSender, RuntimeFailure, TerminalOutcome,
    TerminalStatus,
};

const ROUTE: &str = "codex.exec";

pub(crate) async fn pump(
    process: Arc<dyn ProcessHandle>,
    events: RuntimeEventSender,
    cancellation: Arc<ProcessCancellation>,
    mut deadline: Option<BoxFuture<'static, DeadlineObservation>>,
    materializations: SharedExecMaterializations,
    parser: ExecEventParser,
    services: HostServices,
) -> TerminalOutcome {
    let outcome = {
        let mut body = std::pin::pin!(pump_process(
            &process,
            &events,
            &cancellation,
            &mut deadline,
            parser,
            &services,
        ));
        poll_fn(|context| {
            if cancellation.poll_pump_aborted(context).is_ready() {
                return Poll::Ready(TerminalOutcome::new(
                    TerminalStatus::Cancelled,
                    process_cleanup_failed(),
                ));
            }
            body.as_mut().poll(context)
        })
        .await
    };
    with_cleanup(outcome, materializations.release().await)
}

async fn pump_process(
    process: &Arc<dyn ProcessHandle>,
    events: &RuntimeEventSender,
    cancellation: &Arc<ProcessCancellation>,
    deadline: &mut Option<BoxFuture<'static, DeadlineObservation>>,
    mut parser: ExecEventParser,
    services: &HostServices,
) -> TerminalOutcome {
    loop {
        match race_process(process.read_output(), cancellation, deadline).await {
            ProcessStep::Deadline => {
                let cleanup =
                    force_cleanup(process.as_ref(), services, process_cleanup_diagnostic).await;
                return TerminalOutcome::new(TerminalStatus::TimedOut, cleanup);
            }
            ProcessStep::Process(Ok(Some(chunk)))
                if chunk.stream() == ProcessOutputStream::Stdout =>
            {
                match parser.push(chunk.bytes()) {
                    Ok(parsed) => {
                        for event in parsed {
                            if events.send(event).is_err() {
                                let cleanup = force_cleanup(
                                    process.as_ref(),
                                    services,
                                    process_cleanup_diagnostic,
                                )
                                .await;
                                return TerminalOutcome::new(
                                    TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                                        "swallowtail.codex.exec.event_delivery_failed",
                                        "Codex exec event delivery failed",
                                    )),
                                    cleanup,
                                );
                            }
                        }
                    }
                    Err(failure) => {
                        emit_protocol_debug(services, &failure, "exec.pump.decode");
                        let cleanup =
                            force_cleanup(process.as_ref(), services, process_cleanup_diagnostic)
                                .await;
                        return TerminalOutcome::new(
                            TerminalStatus::RuntimeFailed(failure.diagnostic().clone()),
                            cleanup,
                        );
                    }
                }
            }
            ProcessStep::Process(Ok(Some(_))) => {}
            ProcessStep::Process(Ok(None)) => break,
            ProcessStep::Process(Err(failure)) => {
                emit_host_process_debug(services, &failure, "exec.pump.read");
                let cleanup =
                    force_cleanup(process.as_ref(), services, process_cleanup_diagnostic).await;
                return TerminalOutcome::new(
                    TerminalStatus::HostFailed(failure.diagnostic().clone()),
                    cleanup,
                );
            }
        }
    }
    let exit = match race_process(process.wait(), cancellation, deadline).await {
        ProcessStep::Process(exit) => exit,
        ProcessStep::Deadline => {
            let cleanup =
                force_cleanup(process.as_ref(), services, process_cleanup_diagnostic).await;
            return TerminalOutcome::new(TerminalStatus::TimedOut, cleanup);
        }
    };
    if cancellation.is_requested() {
        return TerminalOutcome::new(TerminalStatus::Cancelled, cleanup_from_wait(&exit));
    }
    match (parser.finish(), exit) {
        (Ok((trailing, parsed)), Ok(exit)) => {
            for event in trailing {
                if events.send(event).is_err() {
                    return TerminalOutcome::new(
                        TerminalStatus::RuntimeFailed(SafeDiagnostic::new(
                            "swallowtail.codex.exec.event_delivery_failed",
                            "Codex exec event delivery failed",
                        )),
                        CleanupOutcome::Clean,
                    );
                }
            }
            parsed.outcome(exit.success())
        }
        (Err(failure), exit) => {
            emit_protocol_debug(services, &failure, "exec.pump.finish");
            TerminalOutcome::new(
                TerminalStatus::RuntimeFailed(failure.diagnostic().clone()),
                cleanup_from_wait(&exit),
            )
        }
        (_, Err(_)) => {
            let diagnostic = SafeDiagnostic::new(
                "swallowtail.codex.exec.process_wait_failed",
                "Codex exec process wait failed",
            );
            services.emit_failure_debug(
                DebugObservationKind::HostProcess,
                ROUTE,
                "exec.pump.wait",
                diagnostic.code(),
                diagnostic.message(),
            );
            TerminalOutcome::new(
                TerminalStatus::HostFailed(diagnostic),
                process_cleanup_failed(),
            )
        }
    }
}

fn emit_protocol_debug(services: &HostServices, error: &RuntimeFailure, stage: &'static str) {
    let diagnostic = error.diagnostic();
    services.emit_failure_debug(
        DebugObservationKind::ProtocolParse,
        ROUTE,
        stage,
        diagnostic.code(),
        diagnostic.message(),
    );
}

fn emit_host_process_debug(services: &HostServices, error: &RuntimeFailure, stage: &'static str) {
    let diagnostic = error.diagnostic();
    services.emit_failure_debug(
        DebugObservationKind::HostProcess,
        ROUTE,
        stage,
        diagnostic.code(),
        diagnostic.message(),
    );
}

enum ProcessStep<T> {
    Process(T),
    Deadline,
}

async fn race_process<T>(
    work: BoxFuture<'_, T>,
    cancellation: &ProcessCancellation,
    deadline: &mut Option<BoxFuture<'static, DeadlineObservation>>,
) -> ProcessStep<T> {
    let mut work = work;
    poll_fn(|context| {
        if !cancellation.is_requested()
            && let Some(wait) = deadline.as_mut()
            && wait.as_mut().poll(context).is_ready()
        {
            return Poll::Ready(ProcessStep::Deadline);
        }
        work.as_mut().poll(context).map(ProcessStep::Process)
    })
    .await
}

fn cleanup_from_wait(
    exit: &Result<swallowtail_runtime::ProcessExit, RuntimeFailure>,
) -> CleanupOutcome {
    if exit.is_ok() {
        CleanupOutcome::Clean
    } else {
        process_cleanup_failed()
    }
}

fn process_cleanup_failed() -> CleanupOutcome {
    CleanupOutcome::Failed(process_cleanup_diagnostic())
}

pub(crate) fn process_cleanup_diagnostic() -> SafeDiagnostic {
    SafeDiagnostic::new(
        "swallowtail.codex.exec.process_cleanup_failed",
        "Codex exec process cleanup failed",
    )
}

fn with_cleanup(outcome: TerminalOutcome, materialization: CleanupOutcome) -> TerminalOutcome {
    let cleanup = CleanupOutcome::merge(outcome.cleanup().clone(), materialization);
    let mut combined = TerminalOutcome::new(outcome.status().clone(), cleanup);
    if let Some(output) = outcome.output() {
        combined = combined.with_output(output.clone());
    }
    combined
}

#[cfg(test)]
mod tests {
    use super::with_cleanup;
    use swallowtail_core::SafeDiagnostic;
    use swallowtail_runtime::{CleanupOutcome, TerminalOutcome, TerminalStatus};

    fn diagnostic(code: &'static str) -> SafeDiagnostic {
        SafeDiagnostic::new(code, "message")
    }

    #[test]
    fn failed_materialization_cleanup_beats_degraded_process_cleanup() {
        let outcome = TerminalOutcome::new(
            TerminalStatus::Cancelled,
            CleanupOutcome::Degraded(diagnostic("process.degraded")),
        );
        let combined = with_cleanup(
            outcome,
            CleanupOutcome::Failed(diagnostic("materialization.failed")),
        );
        assert!(matches!(
            combined.cleanup(),
            CleanupOutcome::Failed(found) if found.code() == "materialization.failed"
        ));
    }

    #[test]
    fn degraded_materialization_cleanup_survives_clean_process_cleanup() {
        let outcome = TerminalOutcome::new(TerminalStatus::Cancelled, CleanupOutcome::Clean);
        let combined = with_cleanup(
            outcome,
            CleanupOutcome::Degraded(diagnostic("materialization.degraded")),
        );
        assert!(matches!(
            combined.cleanup(),
            CleanupOutcome::Degraded(found) if found.code() == "materialization.degraded"
        ));
    }

    #[test]
    fn force_cleanup_bounds_refused_force_stop_with_teardown_budget() {
        use super::{force_cleanup, process_cleanup_diagnostic};
        use std::sync::Arc;
        use swallowtail_core::ExecutionHostId;
        use swallowtail_runtime::{HostServices, RuntimeFailure};
        use swallowtail_testkit::{FakeClock, ScriptedProcess};

        let refusing_hung_wait = ScriptedProcess::new()
            .with_open_output()
            .with_force_stop_error(RuntimeFailure::new(SafeDiagnostic::new(
                "test.force_stop_refused",
                "force stop refused",
            )))
            .with_wait_pending();

        let services_with_time = HostServices::new(
            ExecutionHostId::new("codex.exec.cleanup-budget-test").expect("host id"),
        )
        .with_time(Arc::new(FakeClock::immediate_at(0)));
        let outcome = futures_executor::block_on(force_cleanup(
            &refusing_hung_wait,
            &services_with_time,
            process_cleanup_diagnostic,
        ));
        assert!(matches!(
            outcome,
            CleanupOutcome::Failed(ref diag) if diag.code() == "swallowtail.codex.exec.process_cleanup_failed"
        ));

        let services_without_time = HostServices::new(
            ExecutionHostId::new("codex.exec.cleanup-notime-test").expect("host id"),
        );
        let outcome_without_time = futures_executor::block_on(force_cleanup(
            &refusing_hung_wait,
            &services_without_time,
            process_cleanup_diagnostic,
        ));
        assert!(matches!(
            outcome_without_time,
            CleanupOutcome::Failed(ref diag) if diag.code() == "swallowtail.codex.exec.process_cleanup_failed"
        ));

        let pending_stop = ScriptedProcess::new()
            .with_open_output()
            .with_force_stop_pending()
            .with_wait_pending();
        let accepted_stop_hung_wait_process = ScriptedProcess::new()
            .with_open_output()
            .with_wait_pending();

        let pending_stop_outcome = futures_executor::block_on(force_cleanup(
            &pending_stop,
            &services_with_time,
            process_cleanup_diagnostic,
        ));
        assert!(matches!(
            pending_stop_outcome,
            CleanupOutcome::Failed(ref diag) if diag.code() == "swallowtail.codex.exec.process_cleanup_failed"
        ));

        let accepted_stop_hung_wait = futures_executor::block_on(force_cleanup(
            &accepted_stop_hung_wait_process,
            &services_with_time,
            process_cleanup_diagnostic,
        ));
        assert!(matches!(
            accepted_stop_hung_wait,
            CleanupOutcome::Failed(ref diag) if diag.code() == "swallowtail.codex.exec.process_cleanup_failed"
        ));

        let pending_stop_without_time = futures_executor::block_on(force_cleanup(
            &pending_stop,
            &services_without_time,
            process_cleanup_diagnostic,
        ));
        assert!(matches!(
            pending_stop_without_time,
            CleanupOutcome::Failed(ref diag) if diag.code() == "swallowtail.codex.exec.process_cleanup_failed"
        ));

        let accepted_stop_hung_wait_without_time = futures_executor::block_on(force_cleanup(
            &accepted_stop_hung_wait_process,
            &services_without_time,
            process_cleanup_diagnostic,
        ));
        assert!(matches!(
            accepted_stop_hung_wait_without_time,
            CleanupOutcome::Failed(ref diag) if diag.code() == "swallowtail.codex.exec.process_cleanup_failed"
        ));
    }
}
