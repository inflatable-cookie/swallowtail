use crate::config::TransportConfig;
use crate::error::{RemoteAcpError, RemoteAcpErrorKind, protocol_error, transport_error};
use crate::{http, websocket};
use futures_channel::mpsc;
use futures_util::StreamExt;
use std::collections::VecDeque;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use swallowtail_core::RemoteAcpTransport;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_protocol_acp::Message;
use swallowtail_runtime::{
    Deadline, DebugObservationKind, HostServices, RuntimeFailure, TimeService,
};

pub(crate) enum WorkerCommand {
    Send(Message),
    Cancel,
    Deadline,
    Close,
}

pub(crate) enum WorkerEvent {
    Message(Message),
}

pub(crate) type ReadySignal =
    Arc<Mutex<Option<futures_channel::oneshot::Sender<Result<(), RemoteAcpError>>>>>;

pub(crate) type TerminalErrorSlot = Arc<Mutex<Option<RemoteAcpError>>>;

/// Set when the last close handshake the worker attempted did not complete.
///
/// This is cleanup evidence, held apart from the terminal error: a consumer may
/// take that error from the event stream, and a cancel or deadline replaces a
/// handshake failure with its own.
pub(crate) type CloseFailure = Arc<AtomicBool>;

/// Records one close handshake attempt. A later attempt supersedes it.
pub(crate) fn record_close<T, E>(
    close_failed: &AtomicBool,
    outcome: &Result<Result<T, E>, RemoteAcpError>,
) {
    close_failed.store(!matches!(outcome, Ok(Ok(_))), Ordering::SeqCst);
}

/// Bounded grace window for sending a close frame or DELETE after the
/// connection deadline has elapsed.
const CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

#[allow(
    clippy::too_many_arguments,
    reason = "worker entry point that receives each channel and service the spawned thread owns; a parameter struct would only rename them"
)]
pub(crate) fn run(
    config: TransportConfig,
    commands: mpsc::Receiver<WorkerCommand>,
    events: mpsc::Sender<WorkerEvent>,
    ready: ReadySignal,
    terminal_error: TerminalErrorSlot,
    close_failed: CloseFailure,
    deadline: Option<Deadline>,
    time: Option<Arc<dyn TimeService>>,
    services: HostServices,
) -> Result<(), RuntimeFailure> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| runtime_failure(transport_error()))?;
    runtime.block_on(async move {
        let ready = take_ready(&ready).ok_or_else(|| runtime_failure(transport_error()))?;
        let result = match config.transport {
            RemoteAcpTransport::StreamableHttpSse => {
                let events = events.clone();
                http::run(
                    config,
                    commands,
                    events,
                    ready,
                    deadline,
                    time,
                    &close_failed,
                )
                .await
            }
            RemoteAcpTransport::WebSocket => {
                let events = events.clone();
                websocket::run(
                    config,
                    commands,
                    events,
                    ready,
                    deadline,
                    time,
                    &close_failed,
                )
                .await
            }
            _ => {
                let error = protocol_error();
                let _ = ready.send(Err(error.clone()));
                Err(error)
            }
        };
        if let Err(error) = &result {
            emit_worker_failure_debug(&services, error);
            *terminal_error.lock_unpoisoned() = Some(error.clone());
        }
        drop(events);
        result.map_err(runtime_failure)
    })
}

fn emit_worker_failure_debug(services: &HostServices, error: &RemoteAcpError) {
    let diagnostic = error.diagnostic();
    let kind = match error.kind() {
        RemoteAcpErrorKind::ProtocolRejected => DebugObservationKind::ProtocolParse,
        RemoteAcpErrorKind::HostServiceMissing => DebugObservationKind::HostProcess,
        _ => DebugObservationKind::WireInbound,
    };
    services.emit_failure_debug(
        kind,
        crate::ROUTE,
        "remote.acp.worker",
        diagnostic.code(),
        diagnostic.message(),
    );
}

/// Races a worker future against the connection deadline.
///
/// The host time service owns the deadline semantics, so this crate never
/// assumes a tick rate. When the deadline elapses first, the future is
/// dropped and a deadline failure is returned; a non-responding peer cannot
/// outlive the connection deadline at any await point.
pub(crate) async fn race_deadline<F, T>(
    deadline: Option<Deadline>,
    time: Option<&dyn TimeService>,
    future: F,
) -> Result<T, RemoteAcpError>
where
    F: Future<Output = T>,
{
    match (deadline, time) {
        (Some(deadline), Some(time)) => {
            let wait = time.wait_until(deadline);
            tokio::select! {
                value = future => Ok(value),
                _ = wait => Err(cancellation_error(true)),
            }
        }
        _ => Ok(future.await),
    }
}

/// Why an in-flight worker operation stopped before it finished.
pub(crate) enum Interrupt {
    /// The caller asked to cancel the connection.
    Cancel,
    /// The connection deadline elapsed.
    Deadline,
    /// The caller closed the connection, or every sender is gone.
    Close,
    /// More sends queued behind the operation than the command bound allows.
    Overflow,
}

/// Commands met while an earlier operation was still in flight.
///
/// A send that hangs must not hide a later cancel or close, so the worker keeps
/// reading commands while it waits. Sends it meets are parked here in order,
/// and a close it meets is remembered; the next command read yields them
/// first, so ordering is the channel's ordering.
pub(crate) struct Backlog {
    sends: VecDeque<Message>,
    close_requested: bool,
    limit: usize,
}

impl Backlog {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            sends: VecDeque::new(),
            close_requested: false,
            limit,
        }
    }

    /// Returns the next command: parked sends, then a parked close, then the
    /// channel.
    pub(crate) async fn next(
        &mut self,
        commands: &mut mpsc::Receiver<WorkerCommand>,
    ) -> Option<WorkerCommand> {
        if let Some(message) = self.sends.pop_front() {
            return Some(WorkerCommand::Send(message));
        }
        if std::mem::take(&mut self.close_requested) {
            return Some(WorkerCommand::Close);
        }
        commands.next().await
    }
}

/// Races one operation against the connection deadline and the command
/// channel, so neither a hung peer nor a missing deadline can make a cancel or
/// close wait behind it.
///
/// A cancel or deadline stops the operation at once. A close lets it finish
/// first, as it always has, but only within the close grace window: a peer that
/// never answers cannot hold the close open.
pub(crate) async fn drive<F>(
    deadline: Option<Deadline>,
    time: Option<&dyn TimeService>,
    commands: &mut mpsc::Receiver<WorkerCommand>,
    backlog: &mut Backlog,
    future: F,
) -> Result<F::Output, Interrupt>
where
    F: Future,
{
    let interruptible = async {
        tokio::pin!(future);
        loop {
            tokio::select! {
                output = &mut future => return Ok(output),
                command = commands.next() => match command {
                    Some(WorkerCommand::Send(message)) => {
                        if backlog.sends.len() >= backlog.limit {
                            return Err(Interrupt::Overflow);
                        }
                        backlog.sends.push_back(message);
                    }
                    Some(WorkerCommand::Cancel) => return Err(Interrupt::Cancel),
                    Some(WorkerCommand::Deadline) => return Err(Interrupt::Deadline),
                    Some(WorkerCommand::Close) | None => {
                        backlog.close_requested = true;
                        return finish_within_grace(deadline, time, commands, future).await;
                    }
                },
            }
        }
    };
    match race_deadline(deadline, time, interruptible).await {
        Ok(outcome) => outcome,
        Err(_) => Err(Interrupt::Deadline),
    }
}

/// Lets an in-flight operation finish after a close request, for the close
/// grace window at most. A cancel or deadline during the window still stops
/// it at once.
async fn finish_within_grace<F>(
    deadline: Option<Deadline>,
    time: Option<&dyn TimeService>,
    commands: &mut mpsc::Receiver<WorkerCommand>,
    future: std::pin::Pin<&mut F>,
) -> Result<F::Output, Interrupt>
where
    F: Future,
{
    // With a deadline, the deadline is the bound, as it was before; without
    // one, the grace window is.
    let expired = if deadline.is_some() {
        Interrupt::Deadline
    } else {
        Interrupt::Close
    };
    let grace = race_close(deadline, time, future);
    tokio::pin!(grace);
    let mut commands_open = true;
    loop {
        tokio::select! {
            outcome = &mut grace => return outcome.map_err(|_| expired),
            command = commands.next(), if commands_open => match command {
                Some(WorkerCommand::Cancel) => return Err(Interrupt::Cancel),
                Some(WorkerCommand::Deadline) => return Err(Interrupt::Deadline),
                Some(_) => {}
                None => commands_open = false,
            },
        }
    }
}

/// Races a close handshake against the connection deadline, or against the
/// close grace window when the connection has no deadline, so a peer that
/// never answers cannot hold the close open.
///
/// Without a deadline there is no host-time contract to honour, so the grace
/// window is plain wall-clock time.
pub(crate) async fn race_close<F, T>(
    deadline: Option<Deadline>,
    time: Option<&dyn TimeService>,
    future: F,
) -> Result<T, RemoteAcpError>
where
    F: Future<Output = T>,
{
    match deadline {
        Some(_) => race_deadline(deadline, time, future).await,
        None => tokio::time::timeout(CLOSE_GRACE, future)
            .await
            .map_err(|_| cancellation_error(true)),
    }
}

/// Races a post-deadline close handshake against a bounded grace period rather
/// than the already-elapsed connection deadline.
pub(crate) async fn race_close_grace<F, T>(
    time: Option<&dyn TimeService>,
    future: F,
) -> Result<T, RemoteAcpError>
where
    F: Future<Output = T>,
{
    match time {
        Some(time) => {
            let grace_deadline = Deadline::at(time.now().saturating_add_duration(CLOSE_GRACE));
            race_deadline(Some(grace_deadline), Some(time), future).await
        }
        None => tokio::time::timeout(CLOSE_GRACE, future)
            .await
            .map_err(|_| cancellation_error(true)),
    }
}

pub(crate) fn take_ready(
    ready: &ReadySignal,
) -> Option<futures_channel::oneshot::Sender<Result<(), RemoteAcpError>>> {
    ready.lock_unpoisoned().take()
}

fn runtime_failure(error: RemoteAcpError) -> RuntimeFailure {
    RuntimeFailure::new(error.diagnostic().clone())
}

pub(crate) fn cancellation_error(deadline: bool) -> RemoteAcpError {
    if deadline {
        RemoteAcpError::new(
            RemoteAcpErrorKind::DeadlineExceeded,
            "swallowtail.remote_acp.deadline_exceeded",
            "Remote ACP connection deadline elapsed",
        )
    } else {
        RemoteAcpError::new(
            RemoteAcpErrorKind::Cancelled,
            "swallowtail.remote_acp.cancelled",
            "Remote ACP connection was cancelled",
        )
    }
}
