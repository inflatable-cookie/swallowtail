use super::{CommandResult, ResponseDeliveries, SidecarConnection};
use crate::sidecar::failure::{failure, protocol_failure};
use crate::sidecar::wire::{PiSdkSidecarDecoder, PiSdkSidecarEvent, PiSdkSidecarRecord};
use std::sync::Arc;
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{BoxFuture, CleanupOutcome, PumpSink, RuntimeFailure, run_line_pump};

/// Decodes one sidecar's stdout into records and dispatches them.
struct SidecarPumpSink<'a> {
    connection: &'a Arc<SidecarConnection>,
    decoder: PiSdkSidecarDecoder,
}

impl PumpSink for SidecarPumpSink<'_> {
    fn stdout<'a>(&'a mut self, bytes: &'a [u8]) -> BoxFuture<'a, Result<(), RuntimeFailure>> {
        let result = match self.decoder.push(bytes) {
            Ok(records) => self.dispatch_records(records),
            Err(_) => {
                let error = protocol_failure();
                self.connection
                    .emit_protocol_debug(&error, "sdk-sidecar.pump.decode");
                Err(error)
            }
        };
        Box::pin(async move { result })
    }

    // Sidecar stderr carries only bounded host-owned diagnostics; chunks are
    // dropped without inspection.
    fn stderr(&mut self, _: &[u8]) {}

    fn read_failed(&mut self, error: &RuntimeFailure) {
        self.connection
            .emit_protocol_debug(error, "sdk-sidecar.pump.read");
    }

    fn finish(&mut self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let decoder = std::mem::replace(&mut self.decoder, PiSdkSidecarDecoder::new());
        let result = if decoder.finish().is_err() {
            let error = protocol_failure();
            self.connection
                .emit_protocol_debug(&error, "sdk-sidecar.pump.finish");
            Err(error)
        } else {
            Ok(())
        };
        Box::pin(async move { result })
    }
}

impl SidecarPumpSink<'_> {
    fn dispatch_records(&self, records: Vec<PiSdkSidecarRecord>) -> Result<(), RuntimeFailure> {
        // Responses queue on one delivery path and reach their waiters only
        // here, after the whole batch dispatched (see `ResponseDeliveries`
        // for the ordering this preserves). A failed record fails every
        // queued waiter with the batch error.
        let mut deliveries = ResponseDeliveries::new();
        for record in records {
            if let Err(error) = self.connection.dispatch(record, &mut deliveries) {
                self.connection
                    .emit_protocol_debug(&error, "sdk-sidecar.pump.dispatch");
                deliveries.fail_all(&error);
                return Err(error);
            }
        }
        deliveries.flush();
        Ok(())
    }
}

impl SidecarConnection {
    pub(crate) async fn pump(self: Arc<Self>) {
        let mut sink = SidecarPumpSink {
            connection: &self,
            decoder: PiSdkSidecarDecoder::new(),
        };
        let end = run_line_pump(self.process.as_ref(), &mut sink, |observed| {
            let error = observed.cloned().unwrap_or_else(|| {
                failure(
                    "swallowtail.pi.sdk-sidecar.connection_ended",
                    "Pi SDK sidecar connection ended",
                )
            });
            // No response can arrive after this pump has ended. Close command
            // admission and resolve existing waiters before force-stop or
            // process wait can suspend, so a later command cannot register
            // against a dead reader and hang the load.
            self.fail_connection(&error);
        })
        .await;
        let cleanup = match end.exit {
            Ok(exit) if exit.success() => CleanupOutcome::Clean,
            Ok(_) | Err(_) => CleanupOutcome::Failed(SafeDiagnostic::new(
                "swallowtail.pi.sdk-sidecar.process_cleanup_failed",
                "Pi SDK sidecar process cleanup failed",
            )),
        };
        *self.cleanup.lock_unpoisoned() = Some(cleanup);
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(super) fn dispatch(
        self: &Arc<Self>,
        record: PiSdkSidecarRecord,
        deliveries: &mut ResponseDeliveries,
    ) -> Result<(), RuntimeFailure> {
        match record {
            PiSdkSidecarRecord::Response(response) => {
                let mut pending_commands = self.pending.lock_unpoisoned();
                if !pending_commands.contains_key(&response.id) {
                    drop(pending_commands);
                    if response.command == "close" {
                        let mut abandoned = self.abandoned_close.lock_unpoisoned();
                        if abandoned.as_ref() == Some(&response.id) {
                            abandoned.take();
                            return Ok(());
                        }
                    }
                    if response.command == "abort"
                        && self
                            .superseded_aborts
                            .lock_unpoisoned()
                            .remove(&response.id)
                    {
                        return Ok(());
                    }
                    return Err(failure(
                        "swallowtail.pi.sdk-sidecar.response_unknown",
                        "Pi SDK sidecar returned an unknown command response",
                    ));
                }
                let pending = pending_commands
                    .get(&response.id)
                    .expect("checked sidecar pending command exists");
                if pending.command.as_str() != response.command {
                    return Err(failure(
                        "swallowtail.pi.sdk-sidecar.response_command_mismatch",
                        "Pi SDK sidecar response command did not match its request",
                    ));
                }
                let pending = pending_commands
                    .remove(&response.id)
                    .expect("validated sidecar pending command exists");
                drop(pending_commands);
                // Reconcile before queueing any delivery for this response:
                // sibling abort waiters queue next, the primary waiter last,
                // and none of them can wake before the turn has settled.
                // A reconciliation failure queues this waiter with that
                // error and fails the batch, which re-fails every queued
                // waiter with the same diagnostic.
                if let Some(turn) = pending.abort_turn {
                    if let Err(error) = turn.reconcile_abort_response(response.success) {
                        deliveries.queue(
                            pending.sender,
                            Err(RuntimeFailure::new(error.diagnostic().clone())),
                        );
                        return Err(error);
                    }
                    self.drain_sibling_aborts(&turn, response.success, deliveries);
                }
                deliveries.queue(
                    pending.sender,
                    Ok(CommandResult {
                        success: response.success,
                        data: response.data,
                    }),
                );
                Ok(())
            }
            PiSdkSidecarRecord::Event(PiSdkSidecarEvent::ReplayItem { sequence, item }) => {
                // Replay items belong to an armed load replay phase; anywhere
                // else they fail the transport closed.
                let mut replay = self.replay.lock_unpoisoned();
                match replay.as_mut() {
                    Some(collector) => collector.push(sequence, item),
                    None => Err(failure(
                        "swallowtail.pi.sdk-sidecar.replay_unexpected",
                        "Pi SDK sidecar emitted replay evidence outside a load replay phase",
                    )),
                }
            }
            PiSdkSidecarRecord::Event(event) => {
                let turn = self.active_turn.lock_unpoisoned().clone().ok_or_else(|| {
                    failure(
                        "swallowtail.pi.sdk-sidecar.event_without_turn",
                        "Pi SDK sidecar emitted an event without an active turn",
                    )
                })?;
                turn.handle_event(event)
            }
            PiSdkSidecarRecord::Terminal(_) => Err(failure(
                "swallowtail.pi.sdk-sidecar.terminal_record",
                "Pi SDK sidecar reported an unrecoverable terminal failure",
            )),
            // Diagnostics are safe redacted observations; they never change
            // driver state.
            PiSdkSidecarRecord::Diagnostic(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PendingCommand, ResponseFuture, response_channel};
    use super::*;
    use crate::sidecar::turn::SidecarActiveTurn;
    use crate::sidecar::wire::{PiSdkSidecarCommand, PiSdkSidecarResponse};
    use std::sync::atomic::AtomicU32;
    use swallowtail_core::{ExecutionHostId, SafeDiagnostic};
    use swallowtail_runtime::{HostServices, ProcessHandle, RuntimeTurnId};
    use swallowtail_testkit::ScriptedProcess;

    fn test_connection() -> Arc<SidecarConnection> {
        let host = ExecutionHostId::new("pi.sdk-sidecar.pump-test").expect("fixture host id");
        SidecarConnection::new(
            Arc::new(ScriptedProcess::new().with_open_output()) as Arc<dyn ProcessHandle>,
            HostServices::new(host),
        )
    }

    fn register_pending(
        connection: &SidecarConnection,
        id: &str,
        command: PiSdkSidecarCommand,
        abort_turn: Option<Arc<SidecarActiveTurn>>,
    ) -> ResponseFuture {
        let (sender, future) = response_channel();
        connection.pending.lock_unpoisoned().insert(
            id.to_owned(),
            PendingCommand {
                command,
                sender,
                abort_turn,
            },
        );
        future
    }

    fn response_record(
        id: &str,
        command: &str,
        success: bool,
        data: Option<serde_json::Value>,
    ) -> PiSdkSidecarRecord {
        PiSdkSidecarRecord::Response(PiSdkSidecarResponse {
            id: id.to_owned(),
            command: command.to_owned(),
            success,
            data,
            failure: None,
        })
    }

    fn delivered(future: &ResponseFuture) -> bool {
        future.0.lock_unpoisoned().result.is_some()
    }

    #[test]
    fn normal_completion_delivers_after_the_batch_in_record_order() {
        let connection = test_connection();
        let first = register_pending(&connection, "state:w-1", PiSdkSidecarCommand::State, None);
        let second = register_pending(&connection, "state:w-2", PiSdkSidecarCommand::State, None);
        let mut deliveries = ResponseDeliveries::new();
        connection
            .dispatch(
                response_record(
                    "state:w-1",
                    "state",
                    true,
                    Some(serde_json::json!({"n": 1})),
                ),
                &mut deliveries,
            )
            .expect("first response dispatches");
        assert!(
            !delivered(&first),
            "no waiter wakes before the batch flushes"
        );
        connection
            .dispatch(
                response_record(
                    "state:w-2",
                    "state",
                    true,
                    Some(serde_json::json!({"n": 2})),
                ),
                &mut deliveries,
            )
            .expect("second response dispatches");
        assert!(!delivered(&first) && !delivered(&second));
        deliveries.flush();

        let first = futures_executor::block_on(first).expect("first response is delivered");
        assert!(first.success);
        assert_eq!(first.data, Some(serde_json::json!({"n": 1})));
        let second = futures_executor::block_on(second).expect("second response is delivered");
        assert!(second.success);
        assert_eq!(second.data, Some(serde_json::json!({"n": 2})));
    }

    #[test]
    fn batch_failure_fails_every_queued_response_with_the_batch_error() {
        let connection = test_connection();
        let valid = register_pending(&connection, "state:w-1", PiSdkSidecarCommand::State, None);
        let sink = SidecarPumpSink {
            connection: &connection,
            decoder: PiSdkSidecarDecoder::new(),
        };
        let error = sink
            .dispatch_records(vec![
                response_record("state:w-1", "state", true, None),
                response_record("state:unknown", "state", true, None),
            ])
            .expect_err("an unknown response fails the batch");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.pi.sdk-sidecar.response_unknown"
        );
        let queued = futures_executor::block_on(valid)
            .err()
            .expect("a queued Ok becomes the batch error, never an acted-on Ok");
        assert_eq!(
            queued.diagnostic().code(),
            "swallowtail.pi.sdk-sidecar.response_unknown"
        );
    }

    #[test]
    fn abort_mid_batch_reconciles_before_delivery_and_queues_siblings() {
        let connection = test_connection();
        let (turn, _events, _terminal) = SidecarActiveTurn::new(
            RuntimeTurnId::new("sidecar-abort-batch").expect("turn id is valid"),
            Arc::new(AtomicU32::new(0)),
        )
        .expect("sidecar turn constructs");
        turn.mark_abort_in_flight();
        turn.handle_event(PiSdkSidecarEvent::Settled)
            .expect("settled parks behind the in-flight abort");
        assert!(!turn.is_finished(), "settlement waits for reconciliation");

        let primary = register_pending(
            &connection,
            "abort:w-1",
            PiSdkSidecarCommand::Abort,
            Some(Arc::clone(&turn)),
        );
        let sibling = register_pending(
            &connection,
            "abort:w-2",
            PiSdkSidecarCommand::Abort,
            Some(Arc::clone(&turn)),
        );
        let state = register_pending(&connection, "state:w-3", PiSdkSidecarCommand::State, None);

        let mut deliveries = ResponseDeliveries::new();
        connection
            .dispatch(
                response_record("abort:w-1", "abort", true, None),
                &mut deliveries,
            )
            .expect("abort response dispatches");
        assert!(
            turn.is_finished(),
            "reconciliation settles the turn before any delivery"
        );
        assert!(
            !delivered(&primary) && !delivered(&sibling),
            "no abort waiter wakes before the batch flushes"
        );

        connection
            .dispatch(
                response_record("state:w-3", "state", true, None),
                &mut deliveries,
            )
            .expect("trailing response dispatches");
        deliveries.flush();

        for (name, future) in [("primary", primary), ("sibling", sibling)] {
            let result = futures_executor::block_on(future)
                .unwrap_or_else(|_| panic!("{name} abort waiter must be delivered Ok"));
            assert!(result.success, "{name} abort carries the primary outcome");
            assert_eq!(result.data, None);
        }
        assert!(
            futures_executor::block_on(state)
                .expect("state delivered")
                .success
        );

        // The sibling's own late response is superseded, not an error.
        let mut late = ResponseDeliveries::new();
        connection
            .dispatch(response_record("abort:w-2", "abort", true, None), &mut late)
            .expect("superseded sibling response is ignored");
        late.flush();
    }

    #[test]
    fn reconciliation_failure_in_batch_fails_abort_waiter_and_leaves_rest_pending() {
        use crate::sidecar::wire::PiSdkSidecarEvent;

        let connection = test_connection();
        let (turn, _events, _terminal) = SidecarActiveTurn::new(
            RuntimeTurnId::new("sidecar-reconcile-batch").expect("turn id is valid"),
            Arc::new(AtomicU32::new(0)),
        )
        .expect("sidecar turn constructs");
        // Fill the event buffer so settled-state completion overflows
        // during abort reconciliation, mirroring the driver-level overflow
        // fixture.
        turn.handle_event(PiSdkSidecarEvent::ToolStarted {
            call_id: "call-1".to_owned(),
            name: "read".to_owned(),
        })
        .expect("tool start emits activity");
        for _ in 0..254 {
            turn.handle_event(PiSdkSidecarEvent::Progress)
                .expect("progress fills event buffer");
        }
        turn.mark_abort_in_flight();
        turn.handle_event(PiSdkSidecarEvent::Settled)
            .expect("settled parks behind the in-flight abort");

        let primary = register_pending(
            &connection,
            "abort:w-1",
            PiSdkSidecarCommand::Abort,
            Some(Arc::clone(&turn)),
        );
        let trailing = register_pending(&connection, "state:w-2", PiSdkSidecarCommand::State, None);

        let sink = SidecarPumpSink {
            connection: &connection,
            decoder: PiSdkSidecarDecoder::new(),
        };
        let error = sink
            .dispatch_records(vec![
                response_record("abort:w-1", "abort", true, None),
                response_record("state:w-2", "state", true, None),
            ])
            .expect_err("reconciliation overflow fails the batch");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.event_buffer_rejected"
        );
        assert!(
            turn.is_finished(),
            "reconciliation failure terminates the turn"
        );

        let waiter = futures_executor::block_on(primary)
            .err()
            .expect("abort waiter is failed by the batch failure");
        assert_eq!(
            waiter.diagnostic().code(),
            "swallowtail.event_buffer_rejected"
        );
        assert!(
            !delivered(&trailing),
            "the batch short-circuits before the trailing record"
        );

        // Teardown drains the still-pending waiter through the same path.
        connection.fail_connection(&RuntimeFailure::new(SafeDiagnostic::new(
            "test.teardown",
            "connection teardown",
        )));
        let drained = futures_executor::block_on(trailing)
            .err()
            .expect("teardown drain fails the pending waiter");
        assert_eq!(drained.diagnostic().code(), "test.teardown");
    }
}
