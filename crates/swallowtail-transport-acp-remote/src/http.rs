use crate::config::{TransportConfig, validate_frame_bound};
use crate::cookies::BoundedCookieStore;
use crate::correlation::CorrelationState;
use crate::error::{
    RemoteAcpError, RemoteAcpErrorKind, capacity_error, protocol_error, transport_error,
};
use crate::wire;
use crate::worker::{
    Backlog, Interrupt, WorkerCommand, WorkerEvent, cancellation_error, drive, race_close,
    race_close_grace, race_deadline, record_close,
};
use futures_channel::{mpsc, oneshot};
use futures_util::SinkExt;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use swallowtail_protocol_acp::Message;
use swallowtail_runtime::{Deadline, TimeService};
use tokio::task::JoinSet;

mod io;
mod request;

use io::{
    bounded_body, bounded_header, message_session, require_http2, response_connection_id,
    validate_initialize_response,
};

const HEADER_CONNECTION_ID: &str = "acp-connection-id";
const HEADER_SESSION_ID: &str = "acp-session-id";

enum StreamItem {
    Message { session: bool, text: String },
    Failed(RemoteAcpError),
}

struct HttpState {
    config: TransportConfig,
    maximum_frame_bytes: usize,
    client: reqwest::Client,
    cookies: BoundedCookieStore,
    connection_id: Option<String>,
    session_id: Option<String>,
    readers: JoinSet<()>,
    stream_tx: tokio::sync::mpsc::Sender<StreamItem>,
    connection_events: u32,
    session_events: u32,
    deadline: Option<Deadline>,
    time: Option<Arc<dyn TimeService>>,
}

pub(crate) async fn run(
    config: TransportConfig,
    mut commands: mpsc::Receiver<WorkerCommand>,
    mut events: mpsc::Sender<WorkerEvent>,
    ready: oneshot::Sender<Result<(), RemoteAcpError>>,
    deadline: Option<Deadline>,
    time: Option<Arc<dyn TimeService>>,
    close_failed: &AtomicBool,
) -> Result<(), RemoteAcpError> {
    let maximum_frame_bytes = validate_frame_bound(config.bounds.maximum_frame_bytes().get())?;
    let stream_capacity = usize::try_from(
        config
            .bounds
            .maximum_connection_stream_events()
            .get()
            .saturating_add(config.bounds.maximum_session_stream_events().get()),
    )
    .map_err(|_| capacity_error())?;
    let (stream_tx, mut stream_rx) = tokio::sync::mpsc::channel(stream_capacity);
    let mut client_builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .http2_adaptive_window(true);
    if config.endpoint.scheme() == "http" {
        client_builder = client_builder.http2_prior_knowledge();
    }
    let client = client_builder.build().map_err(|_| transport_error())?;
    let cookies =
        BoundedCookieStore::new(config.maximum_cookie_count, config.maximum_cookie_bytes)?;
    let maximum_pending_requests = usize::try_from(config.bounds.maximum_pending_requests().get())
        .map_err(|_| capacity_error())?;
    let maximum_pending_callbacks =
        usize::try_from(config.bounds.maximum_pending_callbacks().get())
            .map_err(|_| capacity_error())?;
    let mut state = HttpState {
        config,
        maximum_frame_bytes,
        client,
        cookies,
        connection_id: None,
        session_id: None,
        readers: JoinSet::new(),
        stream_tx,
        connection_events: 0,
        session_events: 0,
        deadline,
        time,
    };
    let mut correlation =
        CorrelationState::new(maximum_pending_requests, maximum_pending_callbacks);
    let _ = ready.send(Ok(()));

    let mut backlog = Backlog::new(maximum_pending_requests);
    // Set when a cancel, close or deadline stops the loop, including one that
    // arrives while a send or delivery is still in flight.
    let mut interrupted = None;
    let mut result = loop {
        tokio::select! {
            command = backlog.next(&mut commands) => {
                let interrupt = match command {
                    Some(WorkerCommand::Send(message)) => {
                        let deadline = state.deadline;
                        let time = state.time.clone();
                        match drive(
                            deadline,
                            time.as_deref(),
                            &mut commands,
                            &mut backlog,
                            state.send(message, &mut correlation, &mut events),
                        ).await
                        {
                            Ok(Ok(())) => continue,
                            // The caller stopped taking events, which only
                            // close does: the handshake is still owed.
                            Ok(Err(_)) if events.is_closed() => Interrupt::Close,
                            Ok(Err(error)) => break Err(error),
                            Err(interrupt) => interrupt,
                        }
                    }
                    Some(WorkerCommand::Cancel) => Interrupt::Cancel,
                    Some(WorkerCommand::Deadline) => Interrupt::Deadline,
                    Some(WorkerCommand::Close) | None => Interrupt::Close,
                };
                interrupted = Some(interrupt);
                break Ok(());
            }
            stream = race_deadline(
                state.deadline,
                state.time.as_deref(),
                stream_rx.recv(),
            ), if state.connection_id.is_some() => {
                match stream {
                    Ok(Some(StreamItem::Message { session, text })) => {
                        let deadline = state.deadline;
                        let time = state.time.clone();
                        match drive(
                            deadline,
                            time.as_deref(),
                            &mut commands,
                            &mut backlog,
                            state.receive_stream(session, text, &mut correlation, &mut events),
                        ).await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(_)) if events.is_closed() => {
                                interrupted = Some(Interrupt::Close);
                                break Ok(());
                            }
                            Ok(Err(error)) => break Err(error),
                            Err(interrupt) => {
                                interrupted = Some(interrupt);
                                break Ok(());
                            }
                        }
                    }
                    Ok(Some(StreamItem::Failed(error))) | Err(error) => break Err(error),
                    Ok(None) => break Err(transport_error()),
                }
            }
        }
    };
    if let Some(interrupt) = interrupted {
        let deadline = state.deadline;
        let time = state.time.clone();
        result = match interrupt {
            Interrupt::Cancel => {
                let closed = race_close(deadline, time.as_deref(), state.close()).await;
                record_close(close_failed, &closed);
                Err(cancellation_error(false))
            }
            Interrupt::Deadline => Err(cancellation_error(true)),
            Interrupt::Close => {
                let closed = race_close(deadline, time.as_deref(), state.close()).await;
                record_close(close_failed, &closed);
                match closed {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(error)) | Err(error) => Err(error),
                }
            }
            Interrupt::Overflow => Err(capacity_error()),
        };
    }
    if matches!(&result, Err(error) if error.kind() == RemoteAcpErrorKind::DeadlineExceeded)
        && state.connection_id.is_some()
    {
        let time = state.time.clone();
        let closed = race_close_grace(time.as_deref(), state.close()).await;
        record_close(close_failed, &closed);
    }
    state.join_readers().await;
    result
}

impl HttpState {
    async fn send(
        &mut self,
        message: Message,
        correlation: &mut CorrelationState,
        events: &mut mpsc::Sender<WorkerEvent>,
    ) -> Result<(), RemoteAcpError> {
        let callback_session = match &message {
            Message::Response { id, .. } => correlation.callback_session(id)?.map(str::to_owned),
            _ => None,
        };
        correlation.outbound(&message)?;
        if self.connection_id.is_none() {
            return self.initialize(message, correlation, events).await;
        }
        let session = callback_session.or_else(|| message_session(&message));
        let response = self.post(&message, session.as_deref()).await?;
        if response.status() != reqwest::StatusCode::ACCEPTED {
            return Err(protocol_error());
        }
        self.cookies
            .store_response(response.headers(), &self.config.endpoint)?;
        let _ = bounded_body(response, self.maximum_frame_bytes()).await?;
        Ok(())
    }

    async fn initialize(
        &mut self,
        message: Message,
        correlation: &mut CorrelationState,
        events: &mut mpsc::Sender<WorkerEvent>,
    ) -> Result<(), RemoteAcpError> {
        if !matches!(&message, Message::Request { method, .. } if method == "initialize") {
            return Err(protocol_error());
        }
        let response = self.post_without_connection(&message).await?;
        require_http2(&response)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(protocol_error());
        }
        self.cookies
            .store_response(response.headers(), &self.config.endpoint)?;
        let connection_id = bounded_header(
            response.headers(),
            HEADER_CONNECTION_ID,
            self.maximum_frame_bytes(),
        )?;
        let body = bounded_body(response, self.maximum_frame_bytes()).await?;
        let response_message = wire::decode(
            std::str::from_utf8(&body).map_err(|_| protocol_error())?,
            self.maximum_frame_bytes(),
        )?;
        let body_connection_id = response_connection_id(&response_message)?;
        if body_connection_id != connection_id {
            return Err(protocol_error());
        }
        let metadata = correlation.inbound(&response_message)?;
        validate_initialize_response(&response_message, metadata.completed_method.as_deref())?;
        self.connection_id = Some(connection_id);
        self.open_stream(None).await?;
        events
            .send(WorkerEvent::Message(response_message))
            .await
            .map_err(|_| transport_error())
    }

    async fn receive_stream(
        &mut self,
        session: bool,
        text: String,
        correlation: &mut CorrelationState,
        events: &mut mpsc::Sender<WorkerEvent>,
    ) -> Result<(), RemoteAcpError> {
        let count = if session {
            &mut self.session_events
        } else {
            &mut self.connection_events
        };
        *count = count.checked_add(1).ok_or_else(capacity_error)?;
        let maximum = if session {
            self.config.bounds.maximum_session_stream_events().get()
        } else {
            self.config.bounds.maximum_connection_stream_events().get()
        };
        if *count > maximum {
            return Err(capacity_error());
        }
        let message = wire::decode(&text, self.maximum_frame_bytes())?;
        let metadata = correlation.inbound(&message)?;
        if let Some(session_id) = metadata.opened_session {
            if self.session_id.is_some() || session_id.len() > self.maximum_frame_bytes() {
                return Err(protocol_error());
            }
            self.session_id = Some(session_id.clone());
            self.open_stream(Some(session_id)).await?;
        }
        events
            .send(WorkerEvent::Message(message))
            .await
            .map_err(|_| transport_error())
    }
}
