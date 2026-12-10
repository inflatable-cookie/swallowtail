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
use async_tungstenite::tungstenite::Message as WebSocketMessage;
use async_tungstenite::tungstenite::protocol::WebSocketConfig;
use futures_channel::{mpsc, oneshot};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
#[cfg(test)]
use swallowtail_core::sync::MutexExt as _;
use swallowtail_protocol_acp::Message;
use swallowtail_runtime::{Deadline, TimeService};

#[cfg(test)]
pub(crate) static BLOCKED_EVENT_SEND_HOOK: std::sync::Mutex<Option<Arc<tokio::sync::Notify>>> =
    std::sync::Mutex::new(None);

async fn send_worker_event(
    events: &mut mpsc::Sender<WorkerEvent>,
    event: WorkerEvent,
) -> Result<(), mpsc::SendError> {
    #[cfg(not(test))]
    {
        events.send(event).await
    }
    #[cfg(test)]
    {
        let mut send = std::pin::pin!(events.send(event));
        let mut notified = false;
        std::future::poll_fn(|context| {
            let poll = Future::poll(send.as_mut(), context);
            if poll.is_pending() && !notified {
                notified = true;
                if let Some(hook) = BLOCKED_EVENT_SEND_HOOK.lock_unpoisoned().as_ref() {
                    hook.notify_one();
                }
            }
            poll
        })
        .await
    }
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
    let mut correlation = CorrelationState::new(
        usize::try_from(config.bounds.maximum_pending_requests().get())
            .map_err(|_| capacity_error())?,
        usize::try_from(config.bounds.maximum_pending_callbacks().get())
            .map_err(|_| capacity_error())?,
    );
    let mut cookies =
        BoundedCookieStore::new(config.maximum_cookie_count, config.maximum_cookie_bytes)?;
    let cookie_endpoint = cookie_endpoint(&config.endpoint)?;
    let ws_config = WebSocketConfig::default()
        .max_message_size(Some(maximum_frame_bytes))
        .max_frame_size(Some(maximum_frame_bytes));
    // The initial connect is raced against the deadline so a hanging
    // handshake is interruptible.
    let connection = match race_deadline(
        deadline,
        time.as_deref(),
        async_tungstenite::tokio::connect_async_with_config(
            config.endpoint.as_str(),
            Some(ws_config),
        ),
    )
    .await
    {
        Ok(Ok(connection)) => Ok(connection),
        Ok(Err(_)) => Err(transport_error()),
        Err(error) => Err(error),
    };
    let (mut socket, response) = match connection {
        Ok(connection) => connection,
        Err(error) => {
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    if let Err(error) = validate_connection_id(response.headers(), maximum_frame_bytes)
        .and_then(|()| cookies.store_response(response.headers(), &cookie_endpoint))
    {
        let _ = ready.send(Err(error.clone()));
        return Err(error);
    }
    let _ = ready.send(Ok(()));
    let mut initialized = false;
    let mut backlog = Backlog::new(
        usize::try_from(config.bounds.maximum_pending_requests().get())
            .map_err(|_| capacity_error())?,
    );
    // Set when a cancel, close or deadline stops the loop, including one that
    // arrives while a send or delivery is still in flight.
    let mut interrupted = None;

    let mut result = loop {
        tokio::select! {
            command = backlog.next(&mut commands) => {
                match command {
                    Some(WorkerCommand::Send(message)) => {
                        if !initialized
                            && !matches!(
                                &message,
                                Message::Request { method, .. } if method == "initialize"
                            )
                        {
                            break Err(protocol_error());
                        }
                        if let Err(error) = correlation.outbound(&message) {
                            break Err(error);
                        }
                        let encoded = match wire::encode(&message, maximum_frame_bytes) {
                            Ok(encoded) => encoded,
                            Err(error) => break Err(error),
                        };
                        match drive(
                            deadline,
                            time.as_deref(),
                            &mut commands,
                            &mut backlog,
                            socket.send(WebSocketMessage::Text(encoded.into())),
                        )
                        .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(_)) => break Err(transport_error()),
                            Err(interrupt) => {
                                interrupted = Some(interrupt);
                                break Ok(());
                            }
                        }
                    }
                    Some(WorkerCommand::Cancel) => {
                        interrupted = Some(Interrupt::Cancel);
                        break Ok(());
                    }
                    Some(WorkerCommand::Deadline) => {
                        interrupted = Some(Interrupt::Deadline);
                        break Ok(());
                    }
                    Some(WorkerCommand::Close) | None => {
                        interrupted = Some(Interrupt::Close);
                        break Ok(());
                    }
                }
            }
            incoming = race_deadline(deadline, time.as_deref(), socket.next()) => {
                let incoming = match incoming {
                    Ok(incoming) => incoming,
                    Err(error) => break Err(error),
                };
                match incoming {
                    Some(Ok(WebSocketMessage::Text(text))) => {
                        let message = match wire::decode(text.as_str(), maximum_frame_bytes) {
                            Ok(message) => message,
                            Err(error) => break Err(error),
                        };
                        let metadata = match correlation.inbound(&message) {
                            Ok(metadata) => metadata,
                            Err(error) => break Err(error),
                        };
                        if metadata.completed_method.as_deref() == Some("initialize") {
                            if let Err(error) = wire::validate_initialize_response(&message) {
                                break Err(error);
                            }
                            initialized = true;
                        }
                        match drive(
                            deadline,
                            time.as_deref(),
                            &mut commands,
                            &mut backlog,
                            send_worker_event(&mut events, WorkerEvent::Message(message)),
                        )
                        .await
                        {
                            Ok(Ok(())) => {}
                            // Delivery fails only once the caller stopped
                            // taking events, which only close does: the
                            // handshake is still owed.
                            Ok(Err(_)) => {
                                interrupted = Some(Interrupt::Close);
                                break Ok(());
                            }
                            Err(interrupt) => {
                                interrupted = Some(interrupt);
                                break Ok(());
                            }
                        }
                    }
                    Some(Ok(WebSocketMessage::Ping(payload))) => {
                        match drive(
                            deadline,
                            time.as_deref(),
                            &mut commands,
                            &mut backlog,
                            socket.send(WebSocketMessage::Pong(payload)),
                        )
                        .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(_)) => break Err(transport_error()),
                            Err(interrupt) => {
                                interrupted = Some(interrupt);
                                break Ok(());
                            }
                        }
                    }
                    Some(Ok(WebSocketMessage::Pong(_))) => {}
                    Some(Ok(WebSocketMessage::Close(_))) | Some(Err(_)) | None => {
                        break Err(transport_error());
                    }
                    Some(Ok(WebSocketMessage::Binary(_) | WebSocketMessage::Frame(_))) => {
                        break Err(protocol_error());
                    }
                }
            }
        }
    };
    if let Some(interrupt) = interrupted {
        result = match interrupt {
            Interrupt::Cancel => {
                let closed = race_close(deadline, time.as_deref(), socket.close(None)).await;
                record_close(close_failed, &closed);
                Err(cancellation_error(false))
            }
            Interrupt::Deadline => Err(cancellation_error(true)),
            Interrupt::Close => {
                let closed = race_close(deadline, time.as_deref(), socket.close(None)).await;
                record_close(close_failed, &closed);
                match closed {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(_)) => Err(transport_error()),
                    Err(error) => Err(error),
                }
            }
            Interrupt::Overflow => Err(capacity_error()),
        };
    }
    if matches!(&result, Err(error) if error.kind() == RemoteAcpErrorKind::DeadlineExceeded) {
        let closed = race_close_grace(time.as_deref(), socket.close(None)).await;
        record_close(close_failed, &closed);
    }
    result
}

fn validate_connection_id(
    headers: &reqwest::header::HeaderMap,
    maximum_bytes: usize,
) -> Result<(), RemoteAcpError> {
    let id = headers
        .get("acp-connection-id")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= maximum_bytes)
        .ok_or_else(protocol_error)?;
    let _ = id;
    Ok(())
}

fn cookie_endpoint(endpoint: &url::Url) -> Result<url::Url, RemoteAcpError> {
    let mut endpoint = endpoint.clone();
    let scheme = match endpoint.scheme() {
        "ws" => "http",
        "wss" => "https",
        _ => return Err(protocol_error()),
    };
    endpoint.set_scheme(scheme).map_err(|_| protocol_error())?;
    Ok(endpoint)
}
