use super::{CodexTurnHandle, TurnCancellation};
use crate::rpc::RpcConnection;
use crate::turn_state::ActiveTurn;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use swallowtail_core::{ExecutionHostId, ProviderRequestPolicy, SafeDiagnostic, TurnRef};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, HostServices, JoinedTask, ProcessHandle, RuntimeFailure,
    RuntimeTurnId, TurnHandle,
};
use swallowtail_testkit::ScriptedProcess;

/// Stands in for the turn deadline watcher: it finishes only when the turn
/// finishes, like the production `select(wait, finished)` task. It gives up
/// after a bounded number of polls so a regression fails instead of hanging.
struct WatchTurnFinish {
    turn: Arc<ActiveTurn>,
}

impl JoinedTask for WatchTurnFinish {
    fn join(self: Box<Self>) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        Box::pin(async move {
            let mut finished = Box::pin(self.turn.finished_future());
            let mut polls = 0usize;
            std::future::poll_fn(move |context| {
                if Future::poll(finished.as_mut(), context).is_ready() {
                    return std::task::Poll::Ready(Ok(()));
                }
                polls += 1;
                if polls > 16 {
                    return std::task::Poll::Ready(Err(RuntimeFailure::new(SafeDiagnostic::new(
                        "test.deadline_watch_hung",
                        "deadline watcher waited past the interrupt failure",
                    ))));
                }
                context.waker().wake_by_ref();
                std::task::Poll::Pending
            })
            .await
        })
    }
}

#[test]
fn a_refused_interrupt_releases_the_deadline_watcher_and_reports_cleanup_failure() {
    let services =
        HostServices::new(ExecutionHostId::new("fixture.host.local").expect("host id is valid"));
    let process = ScriptedProcess::new().with_write_stdin_error(RuntimeFailure::new(
        SafeDiagnostic::new("test.stdin_refused", "stdin refused"),
    ));
    let connection = RpcConnection::new(Arc::new(process), services);
    let (turn, events, _callbacks, _terminal) = ActiveTurn::new(
        RuntimeTurnId::new("turn-close").expect("turn id is valid"),
        None,
        BTreeSet::new(),
        None,
        ProviderRequestPolicy::reject_all(),
        "thread-close".to_owned(),
        Arc::downgrade(&connection),
        crate::turn_state::TurnObservationMode::Standard,
        None,
    )
    .expect("turn state is valid");
    let handle = CodexTurnHandle {
        runtime_id: RuntimeTurnId::new("turn-close").expect("turn id is valid"),
        provider_ref: TurnRef::new("turn-close-provider").expect("provider turn ref is valid"),
        events: Some(events),
        callbacks: None,
        terminal: None,
        cancellation: TurnCancellation {
            connection: Arc::clone(&connection),
            thread_id: "thread-close".to_owned(),
            turn_id: "turn-close-provider".to_owned(),
            turn: Arc::clone(&turn),
            requested: AtomicBool::new(false),
        },
        deadline_task: Some(Box::new(WatchTurnFinish {
            turn: Arc::clone(&turn),
        })),
        registered: None,
    };

    let handle: Box<dyn TurnHandle> = Box::new(handle);
    let cleanup = futures_executor::block_on(handle.close());

    assert!(
        matches!(cleanup, CleanupOutcome::Failed(ref diagnostic) if diagnostic.code() == "test.stdin_refused"),
        "a refused interrupt is reported as cleanup failure, got {cleanup:?}"
    );
    assert!(
        turn.is_finished(),
        "the turn is finished so the watcher exits"
    );
}

#[test]
fn an_acknowledged_interrupt_without_turn_completed_releases_the_deadline_watcher() {
    let services =
        HostServices::new(ExecutionHostId::new("fixture.host.local").expect("host id is valid"));
    let process = Arc::new(
        ScriptedProcess::new()
            .with_open_output()
            .with_on_write_stdin(|bytes, handle| {
                let message: serde_json::Value =
                    serde_json::from_slice(bytes).expect("outbound RPC is valid JSON");
                if message.get("method").and_then(serde_json::Value::as_str)
                    == Some("turn/interrupt")
                {
                    let id = message
                        .get("id")
                        .and_then(serde_json::Value::as_u64)
                        .expect("interrupt carries numeric id");
                    handle.push_stdout(format!("{{\"id\":{id},\"result\":{{}}}}\n").into_bytes());
                }
                Ok(())
            }),
    );
    let connection = RpcConnection::new(Arc::clone(&process) as Arc<dyn ProcessHandle>, services);
    let pump_connection = Arc::clone(&connection);
    let pump_thread = std::thread::spawn(move || {
        futures_executor::block_on(pump_connection.pump());
    });
    let (turn, events, _callbacks, _terminal) = ActiveTurn::new(
        RuntimeTurnId::new("turn-close-ok").expect("turn id is valid"),
        None,
        BTreeSet::new(),
        None,
        ProviderRequestPolicy::reject_all(),
        "thread-close-ok".to_owned(),
        Arc::downgrade(&connection),
        crate::turn_state::TurnObservationMode::Standard,
        None,
    )
    .expect("turn state is valid");
    let handle = CodexTurnHandle {
        runtime_id: RuntimeTurnId::new("turn-close-ok").expect("turn id is valid"),
        provider_ref: TurnRef::new("turn-close-ok-provider").expect("provider turn ref is valid"),
        events: Some(events),
        callbacks: None,
        terminal: None,
        cancellation: TurnCancellation {
            connection: Arc::clone(&connection),
            thread_id: "thread-close-ok".to_owned(),
            turn_id: "turn-close-ok-provider".to_owned(),
            turn: Arc::clone(&turn),
            requested: AtomicBool::new(false),
        },
        deadline_task: Some(Box::new(WatchTurnFinish {
            turn: Arc::clone(&turn),
        })),
        registered: None,
    };

    let handle: Box<dyn TurnHandle> = Box::new(handle);
    let cleanup = futures_executor::block_on(handle.close());
    process.close_output();
    pump_thread.join().expect("pump exits cleanly on EOF");

    assert_eq!(cleanup, CleanupOutcome::NotApplicable);
    assert!(
        turn.is_finished(),
        "close must finish the turn so the deadline watcher does not hang"
    );
}
