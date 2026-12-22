use super::{
    HTTP_CORPUS, HTTP_DISCONNECT_CORPUS, NO_CLOSE_EVIDENCE, assert_initialize, channels, config,
    corpus_messages, initialize, message, send,
};
use crate::RemoteAcpErrorKind;
use crate::worker::WorkerCommand;
use bytes::{Bytes, BytesMut};
use futures_util::SinkExt;
use h2::server::SendResponse;
use http::{Request, Response, StatusCode};
use std::sync::{Arc, Mutex};
use swallowtail_core::RemoteAcpTransport;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_protocol_acp::Message;
use swallowtail_runtime::CleanupOutcome;
use swallowtail_testkit::{assert_sse_prefix_across_chunks, remote_acp_requirements};
use tokio::net::TcpListener;
use url::Url;

mod server;

#[test]
fn refused_http2_stream_is_not_retried() {
    super::run_scenario(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint =
            Url::parse(&format!("http://{}/acp", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut connection = h2::server::handshake(socket).await.unwrap();
            let mut attempts = 0;
            while let Some(request) = connection.accept().await {
                let (_, mut response) = request.unwrap();
                attempts += 1;
                response.send_reset(h2::Reason::REFUSED_STREAM);
            }
            attempts
        });
        let mut connection =
            super::close::connect(RemoteAcpTransport::StreamableHttpSse, &endpoint).await;
        connection
            .send(initialize())
            .await
            .expect("queue accepts initialize");
        let error =
            tokio::time::timeout(std::time::Duration::from_secs(10), connection.next_event())
                .await
                .unwrap()
                .unwrap()
                .unwrap_err();
        assert_eq!(error.kind(), RemoteAcpErrorKind::TransportFailed);
        assert_eq!(connection.close().await, CleanupOutcome::Clean);
        assert_eq!(server.await.unwrap(), 1);
    });
}

#[test]
fn expired_cookies_count_toward_retention_bound() {
    super::run_scenario(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint =
            Url::parse(&format!("http://{}/acp", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut connection = h2::server::handshake(socket).await.unwrap();
            let (_, mut respond) = connection.accept().await.unwrap().unwrap();
            let mut response = Response::builder().status(StatusCode::OK);
            for index in 0..17 {
                response = response.header("set-cookie", format!("cookie{index}=value; Path=/"));
                response =
                    response.header("set-cookie", format!("cookie{index}=; Max-Age=0; Path=/"));
            }
            respond
                .send_response(response.body(()).unwrap(), true)
                .unwrap();
            while connection.accept().await.is_some() {}
        });
        let mut connection =
            super::close::connect(RemoteAcpTransport::StreamableHttpSse, &endpoint).await;
        connection.send(initialize()).await.unwrap();
        let error =
            tokio::time::timeout(std::time::Duration::from_secs(10), connection.next_event())
                .await
                .unwrap()
                .unwrap()
                .unwrap_err();
        assert_eq!(error.kind(), RemoteAcpErrorKind::CapacityExceeded);
        assert_eq!(connection.close().await, CleanupOutcome::Clean);
        server.await.unwrap();
    });
}

#[derive(Default)]
pub(super) struct ServerEvidence {
    pub(super) cookie_seen: bool,
    pub(super) callback_session_seen: bool,
    pub(super) cancel_seen: bool,
    pub(super) delete_seen: bool,
    pub(super) reject_delete: bool,
}

pub(super) async fn http2_sse_runs_raw_corpus_affinity_callback_cancel_and_close() {
    let (endpoint, server, evidence) = portability_server().await;
    let (mut commands, command_rx, event_tx, mut events, ready_tx, ready_rx) = channels().await;
    let worker = tokio::spawn(crate::http::run(
        config(endpoint, RemoteAcpTransport::StreamableHttpSse),
        command_rx,
        event_tx,
        ready_tx,
        None,
        None,
        &NO_CLOSE_EVIDENCE,
    ));
    ready_rx.await.unwrap().unwrap();

    let client = corpus_messages(HTTP_CORPUS, "client_request");
    send(&mut commands, initialize()).await;
    assert_initialize(&message(&mut events, "HTTP initialize response arrives").await);
    send(&mut commands, client[1].clone()).await;
    let _session = message(&mut events, "HTTP session response arrives").await;
    send(&mut commands, client[2].clone()).await;
    let _update = message(&mut events, "HTTP update arrives").await;
    let callback = message(&mut events, "HTTP callback arrives").await;
    assert!(matches!(callback, Message::Request { .. }));
    send(&mut commands, client[3].clone()).await;
    let _prompt_response = message(&mut events, "HTTP prompt response arrives").await;
    send(&mut commands, client[4].clone()).await;
    commands.send(WorkerCommand::Close).await.unwrap();

    let joined = tokio::time::timeout(std::time::Duration::from_secs(10), worker).await;
    if joined.is_err() {
        panic!(
            "HTTP transport worker joins after DELETE observed={}",
            evidence.lock_unpoisoned().delete_seen
        );
    }
    joined.unwrap().unwrap().unwrap();
    server.abort();
    let _ = server.await;
    let evidence = evidence.lock_unpoisoned();
    assert!(evidence.cookie_seen);
    assert!(evidence.callback_session_seen);
    assert!(evidence.cancel_seen);
    assert!(evidence.delete_seen);
}

pub(super) async fn portability_server()
-> (Url, tokio::task::JoinHandle<()>, Arc<Mutex<ServerEvidence>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let evidence = Arc::new(Mutex::new(ServerEvidence::default()));
    let server = server::spawn(listener, Arc::clone(&evidence));
    let endpoint = Url::parse(&format!("http://{address}/acp")).unwrap();
    (endpoint, server, evidence)
}

pub(super) async fn http2_incomplete_sse_disconnect_invalidates_without_recovery() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = terminal_sse_server(
        listener,
        vec![HTTP_DISCONNECT_CORPUS.into()],
        None,
        None,
        None,
    );

    let endpoint = Url::parse(&format!("http://{address}/acp")).unwrap();
    let (mut commands, command_rx, event_tx, mut events, ready_tx, ready_rx) = channels().await;
    let worker = tokio::spawn(crate::http::run(
        config(endpoint, RemoteAcpTransport::StreamableHttpSse),
        command_rx,
        event_tx,
        ready_tx,
        None,
        None,
        &NO_CLOSE_EVIDENCE,
    ));
    ready_rx.await.unwrap().unwrap();
    send(&mut commands, initialize()).await;
    assert_initialize(&message(&mut events, "HTTP disconnect initialize arrives").await);
    let error = worker
        .await
        .unwrap()
        .expect_err("incomplete SSE fails transport");
    assert_eq!(error.kind(), RemoteAcpErrorKind::TransportFailed);
    server.await.unwrap();
}

#[test]
fn http2_delivers_sse_prefix_before_classified_reader_failure() {
    const PREFIX: &str = concat!(
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"fixture/first\"}\n\n",
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"fixture/second\"}\n\n",
    );
    let transport = RemoteAcpTransport::StreamableHttpSse;
    let maximum = remote_acp_requirements(transport)
        .bounds()
        .maximum_frame_bytes();
    let data = vec![b'x'; usize::try_from(maximum.get()).unwrap()];
    // The decoder counts one joining newline, so this data line exceeds the bound by one.
    let oversized = [b"data: ", data.as_slice(), b"\n\n"].concat();
    for (malformed, kind) in [
        (
            b"data: \xff\n\n".as_slice(),
            RemoteAcpErrorKind::ProtocolRejected,
        ),
        (oversized.as_slice(), RemoteAcpErrorKind::CapacityExceeded),
    ] {
        let wire = [PREFIX.as_bytes(), malformed].concat();
        assert_sse_prefix_across_chunks(
            &wire,
            [
                b"data".len(),
                PREFIX.len() - 1,
                PREFIX.len(),
                PREFIX.len() + b"data: ".len(),
            ],
            &[
                Ok("fixture/first".to_owned()),
                Ok("fixture/second".to_owned()),
                Err(kind),
            ],
            |chunks| super::run_scenario(observe_sse_notifications(chunks)),
        );
    }
}

async fn observe_sse_notifications(chunks: &[&[u8]]) -> Vec<Result<String, RemoteAcpErrorKind>> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = Url::parse(&format!("http://{}/acp", listener.local_addr().unwrap())).unwrap();
    let chunks = chunks
        .iter()
        .map(|chunk| Bytes::copy_from_slice(chunk))
        .collect();
    let (observed_tx, observed_rx) = tokio::sync::oneshot::channel();
    let server = terminal_sse_server(listener, chunks, None, Some(observed_rx), None);
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let mut connection =
            super::close::connect(RemoteAcpTransport::StreamableHttpSse, &endpoint).await;
        connection.send(initialize()).await.unwrap();
        assert_initialize(&connection.next_event().await.unwrap().unwrap());
        let mut items = Vec::new();
        while let Some(event) = connection.next_event().await {
            items.push(
                event
                    .map(|message| match message {
                        Message::Notification { method, .. } => method,
                        other => panic!("expected notification, got {other:?}"),
                    })
                    .map_err(|error| error.kind()),
            );
        }
        observed_tx
            .send(())
            .expect("fixture waits for terminal event");
        assert_eq!(connection.close().await, CleanupOutcome::Clean);
        server.await.unwrap();
        items
    })
    .await
    .expect("SSE failure and cleanup settle")
}

fn terminal_sse_server(
    listener: TcpListener,
    chunks: Vec<Bytes>,
    mut headers_received: Option<tokio::sync::oneshot::Sender<()>>,
    mut terminal_observed: Option<tokio::sync::oneshot::Receiver<()>>,
    connection_ended: Option<tokio::sync::oneshot::Sender<()>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut connection = h2::server::handshake(stream).await.unwrap();
        let init = corpus_messages(HTTP_CORPUS, "server_response")
            .into_iter()
            .next()
            .unwrap();
        let mut posts = tokio::task::JoinSet::new();
        let mut chunks = Some(chunks);
        let wait_for_observation = terminal_observed.is_some();
        loop {
            let request = tokio::select! {
                request = connection.accept() => match request {
                    Some(request) => request,
                    None => break,
                },
                _ = async { terminal_observed.as_mut().unwrap().await }, if terminal_observed.is_some() && chunks.is_none() => {
                    terminal_observed = None;
                    connection.graceful_shutdown();
                    continue;
                }
            };
            let (request, mut respond) = match request {
                Ok(request) => request,
                Err(_) if chunks.is_none() && wait_for_observation => {
                    break;
                }
                Err(error) => panic!("fixture connection failed: {error}"),
            };
            if request.method() == http::Method::POST {
                if let Some(signal) = headers_received.take() {
                    let _ = signal.send(());
                }
                // Keep polling the connection while the request body arrives.
                let init = init.clone();
                posts.spawn(async move {
                    let _body = read_body(request).await;
                    respond_json(&mut respond, &init, true);
                });
            } else {
                let mut stream = open_sse(&mut respond);
                let mut chunks = chunks
                    .take()
                    .expect("one stream opens")
                    .into_iter()
                    .peekable();
                while let Some(chunk) = chunks.next() {
                    stream.send_data(chunk, chunks.peek().is_none()).unwrap();
                }
                if terminal_observed.is_none() {
                    connection.graceful_shutdown();
                }
            }
        }
        if let Some(ended) = connection_ended {
            let _ = ended.send(());
        }
        if chunks.is_none()
            && let Some(observed) = terminal_observed
        {
            observed.await.expect("client observes terminal event");
        }
        while let Some(result) = posts.join_next().await {
            result.unwrap();
        }
    })
}

#[test]
fn terminal_fixture_waits_for_observation_after_connection_ends() {
    super::run_scenario(async {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let (observed_tx, observed_rx) = tokio::sync::oneshot::channel();
            let (ended_tx, ended_rx) = tokio::sync::oneshot::channel();
            let server = terminal_sse_server(
                listener,
                vec![Bytes::from_static(b"data: x\n\n")],
                None,
                Some(observed_rx),
                Some(ended_tx),
            );
            let socket = tokio::net::TcpStream::connect(address).await.unwrap();
            let (mut client, connection) = h2::client::handshake(socket).await.unwrap();
            let driver = tokio::spawn(connection);
            let (response, _) = client
                .send_request(
                    Request::get(format!("http://{address}/acp"))
                        .body(())
                        .unwrap(),
                    true,
                )
                .unwrap();
            response.await.unwrap();
            drop(client);
            driver.abort();
            let _ = driver.await;
            ended_rx.await.expect("server sees connection end");
            assert!(!server.is_finished());
            observed_tx
                .send(())
                .expect("server retains observation receiver");
            server.await.unwrap();
        })
        .await
        .expect("fixture shutdown settles");
    });
}

#[test]
fn disconnect_fixture_accepts_a_post_body_after_headers() {
    super::run_scenario(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (headers_tx, headers_rx) = tokio::sync::oneshot::channel();
        let server = terminal_sse_server(
            listener,
            vec![HTTP_DISCONNECT_CORPUS.into()],
            Some(headers_tx),
            None,
            None,
        );
        let socket = tokio::net::TcpStream::connect(address).await.unwrap();
        let (mut client, connection) = h2::client::handshake(socket).await.unwrap();
        let driver = tokio::spawn(connection);
        let request = Request::post(format!("http://{address}/acp"))
            .body(())
            .unwrap();
        let (response, mut body) = client.send_request(request, false).unwrap();
        headers_rx.await.unwrap();
        body.send_data(Bytes::from_static(b"initialize"), true)
            .unwrap();
        let response = tokio::time::timeout(std::time::Duration::from_secs(10), response)
            .await
            .expect("fixture reads POST body after headers")
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        server.abort();
        driver.abort();
        let _ = server.await;
        let _ = driver.await;
    });
}

pub(super) async fn http_non_responding_peer_fails_within_deadline() {
    use swallowtail_runtime::{Deadline, MonotonicInstant};

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (accepted_tx, accepted_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        // Accept the connection, hold it open, and never answer the HTTP/2
        // preface.
        let (stream, _) = listener.accept().await.unwrap();
        let _open = stream;
        let _ = accepted_tx.send(());
        let _ = release_rx.await;
    });
    let clock = Arc::new(swallowtail_testkit::FakeClock::at(100));
    let time: Arc<dyn swallowtail_runtime::TimeService> = clock.clone();
    let deadline = Deadline::at(MonotonicInstant::from_ticks(200));
    let endpoint = Url::parse(&format!("http://{address}/acp")).unwrap();
    let (mut commands, command_rx, event_tx, _events, ready_tx, _ready_rx) = channels().await;
    let worker = tokio::spawn(crate::http::run(
        config(endpoint, RemoteAcpTransport::StreamableHttpSse),
        command_rx,
        event_tx,
        ready_tx,
        Some(deadline),
        Some(time),
        &NO_CLOSE_EVIDENCE,
    ));
    send(&mut commands, initialize()).await;
    accepted_rx.await.unwrap();
    clock.advance_to(200);
    let error = tokio::time::timeout(std::time::Duration::from_secs(5), worker)
        .await
        .expect("non-responding HTTP peer fails within the deadline")
        .unwrap()
        .expect_err("non-responding HTTP peer fails transport");
    assert_eq!(error.kind(), RemoteAcpErrorKind::DeadlineExceeded);
    let _ = release_tx.send(());
    server.await.unwrap();
}

/// With no connection deadline, a POST the peer never answers must not hold
/// the worker: cancel and close still end it.
pub(super) async fn http_hung_post_without_deadline_is_interrupted_by_cancel_and_close() {
    for command in [WorkerCommand::Cancel, WorkerCommand::Close] {
        let expect_cancelled = matches!(command, WorkerCommand::Cancel);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (accepted_tx, accepted_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            // Accept and hold the connection without answering the HTTP/2 preface.
            let (stream, _) = listener.accept().await.unwrap();
            let _open = stream;
            let _ = accepted_tx.send(());
            let _ = release_rx.await;
        });
        let endpoint = Url::parse(&format!("http://{address}/acp")).unwrap();
        let (mut commands, command_rx, event_tx, _events, ready_tx, _ready_rx) = channels().await;
        let worker = tokio::spawn(crate::http::run(
            config(endpoint, RemoteAcpTransport::StreamableHttpSse),
            command_rx,
            event_tx,
            ready_tx,
            None,
            None,
            &NO_CLOSE_EVIDENCE,
        ));
        send(&mut commands, initialize()).await;
        accepted_rx.await.unwrap();
        commands.send(command).await.unwrap();
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(5), worker)
            .await
            .expect("an unanswered POST must not outlive cancel or close")
            .unwrap();
        if expect_cancelled {
            let error = outcome.expect_err("cancel ends the worker with an error");
            assert_eq!(error.kind(), RemoteAcpErrorKind::Cancelled);
        } else {
            outcome.expect("close ends the worker cleanly before a connection exists");
        }
        let _ = release_tx.send(());
        server.await.unwrap();
    }
}

pub(super) async fn http_deadline_expiry_sends_delete_during_close_grace() {
    use swallowtail_runtime::{Deadline, MonotonicInstant};

    for send_command in [false, true] {
        let (endpoint, server, evidence) = portability_server().await;
        let clock = Arc::new(swallowtail_testkit::FakeClock::at(100));
        let time: Arc<dyn swallowtail_runtime::TimeService> = clock.clone();
        let deadline = Deadline::at(MonotonicInstant::from_ticks(200));
        let (mut commands, command_rx, event_tx, mut events, ready_tx, ready_rx) = channels().await;
        let worker = tokio::spawn(crate::http::run(
            config(endpoint, RemoteAcpTransport::StreamableHttpSse),
            command_rx,
            event_tx,
            ready_tx,
            Some(deadline),
            Some(time),
            &NO_CLOSE_EVIDENCE,
        ));
        ready_rx.await.unwrap().unwrap();
        send(&mut commands, initialize()).await;
        assert_initialize(&message(&mut events, "HTTP deadline initialize arrives").await);
        // Advance the controlled clock past the connection deadline (200), while
        // keeping close grace (250 + 2s) active so DELETE completes.
        clock.advance_to(250);
        if send_command {
            let _ = commands.send(WorkerCommand::Deadline).await;
        }
        let error = tokio::time::timeout(std::time::Duration::from_secs(3), worker)
            .await
            .expect("HTTP deadline worker exits promptly")
            .unwrap()
            .expect_err("HTTP deadline fails transport");
        assert_eq!(error.kind(), RemoteAcpErrorKind::DeadlineExceeded);
        assert!(
            evidence.lock_unpoisoned().delete_seen,
            "HTTP peer must receive DELETE during close grace (send_command={send_command})"
        );
        server.abort();
        let _ = server.await;
    }
}

async fn read_body(request: Request<h2::RecvStream>) -> Vec<u8> {
    let mut body = request.into_body();
    let mut bytes = BytesMut::new();
    while let Some(chunk) = body.data().await {
        let chunk = chunk.unwrap();
        bytes.extend_from_slice(&chunk);
        body.flow_control()
            .release_capacity(chunk.len())
            .expect("fixture releases capacity");
    }
    bytes.to_vec()
}

fn open_sse(respond: &mut SendResponse<Bytes>) -> h2::SendStream<Bytes> {
    let response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream")
        .body(())
        .unwrap();
    respond.send_response(response, false).unwrap()
}

fn respond_json(respond: &mut SendResponse<Bytes>, message: &Message, initialize: bool) {
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/json");
    if initialize {
        response = response
            .header("acp-connection-id", "connection-private")
            .header("set-cookie", "affinity=opaque-cookie; HttpOnly; Path=/");
    }
    let response = response.body(()).unwrap();
    let mut stream = respond.send_response(response, false).unwrap();
    let body = crate::wire::encode(message, 64 * 1024).unwrap();
    stream.send_data(Bytes::from(body), true).unwrap();
}
