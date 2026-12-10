//! Plan-target binding and close evidence, driven through the public client.

use super::{
    HTTP_CORPUS, NO_CLOSE_EVIDENCE, assert_initialize, channels, config, corpus_messages, host,
    http, initialize, message, send,
};
use crate::{RemoteAcpClient, RemoteAcpConnectRequest, RemoteAcpConnection, RemoteAcpErrorKind};
use async_tungstenite::tungstenite::Message as WebSocketMessage;
use async_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use futures_util::StreamExt;
use std::sync::Arc;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{ExecutionHostId, PreflightPlan, RemoteAcpTransport};
use swallowtail_runtime::{AuthorizedEndpoint, CleanupOutcome, EndpointRef, NetworkGrant, ScopeId};
use swallowtail_testkit::RemoteAcpPreflightFixture;
use tokio::net::TcpListener;
use url::Url;

fn host_id() -> ExecutionHostId {
    ExecutionHostId::new("fixture.host.remote-acp-close").unwrap()
}

fn plan(transport: RemoteAcpTransport) -> PreflightPlan {
    RemoteAcpPreflightFixture::new(transport, host_id())
        .preflight()
        .unwrap()
}

async fn connect_to(
    plan: &PreflightPlan,
    endpoint_ref: EndpointRef,
    endpoint: &Url,
) -> Result<RemoteAcpConnection, crate::RemoteAcpError> {
    let scope = ScopeId::new("fixture.remote-acp-close").unwrap();
    let grant = NetworkGrant::new(
        scope.clone(),
        endpoint_ref.clone(),
        plan.endpoint_audience().clone(),
        AuthorizedEndpoint::new(endpoint.as_str()).unwrap(),
    );
    RemoteAcpClient
        .connect(
            plan,
            RemoteAcpConnectRequest::new(scope, endpoint_ref),
            grant,
            host::services(host_id()),
        )
        .await
}

pub(super) async fn connect(transport: RemoteAcpTransport, endpoint: &Url) -> RemoteAcpConnection {
    let plan = plan(transport);
    let target = EndpointRef::from_instance_target(plan.instance_target_ref());
    connect_to(&plan, target, endpoint).await.unwrap()
}

/// A request and grant that agree with each other, with the right scope and
/// audience, still have to name the target preflight bound.
pub(super) async fn connect_rejects_an_endpoint_the_plan_did_not_target() {
    for (transport, scheme) in [
        (RemoteAcpTransport::StreamableHttpSse, "http"),
        (RemoteAcpTransport::WebSocket, "ws"),
    ] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = Url::parse(&format!(
            "{scheme}://{}/acp",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let other = EndpointRef::new("fixture.another-approved-endpoint").unwrap();
        let error = connect_to(&plan(transport), other, &endpoint)
            .await
            .err()
            .expect("an endpoint the plan did not target is rejected");
        assert_eq!(error.kind(), RemoteAcpErrorKind::BindingRejected);
        assert_eq!(
            listener.accept().expect_err("no network work").kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum Shutdown {
    Close,
    RequestCloseThenDrain,
    CancelThenClose,
}

/// A `DELETE` the peer refuses is a cleanup failure however the handshake was
/// reached, including after the consumer already took the terminal error.
pub(super) async fn rejected_http_delete_reports_failed_cleanup() {
    for shutdown in [
        Shutdown::Close,
        Shutdown::RequestCloseThenDrain,
        Shutdown::CancelThenClose,
    ] {
        let (endpoint, server, evidence) = http::portability_server().await;
        evidence.lock_unpoisoned().reject_delete = true;
        let mut connection = connect(RemoteAcpTransport::StreamableHttpSse, &endpoint).await;
        connection.send(initialize()).await.unwrap();
        assert_initialize(&connection.next_event().await.unwrap().unwrap());
        match shutdown {
            Shutdown::Close => {}
            Shutdown::RequestCloseThenDrain => {
                connection.sender().request_close().await;
                let error = connection
                    .next_event()
                    .await
                    .expect("refused DELETE is a terminal failure")
                    .expect_err("refused DELETE is a terminal failure");
                assert_eq!(error.kind(), RemoteAcpErrorKind::ProtocolRejected);
                assert!(connection.next_event().await.is_none());
            }
            Shutdown::CancelThenClose => {
                connection.cancel().await.unwrap();
                let error = connection.next_event().await.unwrap().unwrap_err();
                assert_eq!(error.kind(), RemoteAcpErrorKind::Cancelled);
            }
        }
        let CleanupOutcome::Failed(diagnostic) = connection.close().await else {
            panic!("a refused DELETE must not report clean: {shutdown:?}");
        };
        assert_eq!(diagnostic.code(), "swallowtail.remote_acp.cleanup_failed");
        assert!(evidence.lock_unpoisoned().delete_seen);
        server.abort();
        let _ = server.await;
    }
}

/// HTTP delivery cannot block within the plan's bounds, so drive the worker with
/// its event receiver already closed, as `close` leaves it: once for a `POST`
/// reply and once for a stream event.
pub(super) async fn closed_events_still_send_the_http_delete() {
    for after_initialize in [false, true] {
        let (endpoint, server, evidence) = http::portability_server().await;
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
        let session_new = corpus_messages(HTTP_CORPUS, "client_request").swap_remove(1);
        if after_initialize {
            send(&mut commands, initialize()).await;
            assert_initialize(&message(&mut events, "HTTP initialize response arrives").await);
        }
        events.close();
        let next = if after_initialize {
            session_new
        } else {
            initialize()
        };
        send(&mut commands, next).await;
        tokio::time::timeout(std::time::Duration::from_secs(10), worker)
            .await
            .expect("worker ends once events are refused")
            .unwrap()
            .expect("refused delivery closes the connection");
        assert!(evidence.lock_unpoisoned().delete_seen);
        server.abort();
        let _ = server.await;
    }
}

/// Closing with more events pending than the connection buffers must still send
/// the close frame: the worker's blocked delivery is not a transport failure.
pub(super) async fn close_with_undelivered_events_still_closes_the_websocket() {
    #[allow(
        clippy::unnecessary_wraps,
        clippy::result_large_err,
        reason = "the upgrade callback signature is fixed by tungstenite"
    )]
    fn upgrade(_: &Request, mut response: Response) -> Result<Response, ErrorResponse> {
        response
            .headers_mut()
            .insert("acp-connection-id", "connection-flood".parse().unwrap());
        Ok(response)
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = async_tungstenite::tokio::accept_hdr_async(stream, upgrade)
            .await
            .unwrap();
        let _initialize = socket.next().await.unwrap().unwrap();
        let response = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#;
        socket
            .send(WebSocketMessage::Text(response.into()))
            .await
            .unwrap();
        // The fixture plan buffers 1024 + 2048 events.
        let update = r#"{"jsonrpc":"2.0","method":"session/update","params":{}}"#;
        for _ in 0..3_200 {
            if socket
                .send(WebSocketMessage::Text(update.into()))
                .await
                .is_err()
            {
                break;
            }
        }
        while let Some(frame) = socket.next().await {
            if matches!(frame, Ok(WebSocketMessage::Close(_))) {
                return true;
            }
        }
        false
    });
    let blocked = Arc::new(tokio::sync::Notify::new());
    *crate::websocket::BLOCKED_EVENT_SEND_HOOK.lock_unpoisoned() = Some(Arc::clone(&blocked));

    let endpoint = Url::parse(&format!("ws://{address}/acp")).unwrap();
    let mut connection = connect(RemoteAcpTransport::WebSocket, &endpoint).await;
    connection.send(initialize()).await.unwrap();
    let parked = tokio::time::timeout(std::time::Duration::from_secs(10), blocked.notified()).await;
    *crate::websocket::BLOCKED_EVENT_SEND_HOOK.lock_unpoisoned() = None;
    parked.expect("worker parks on a full events channel");

    assert_eq!(connection.close().await, CleanupOutcome::Clean);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(10), server)
            .await
            .expect("peer sees the connection end")
            .unwrap(),
        "peer must receive the close frame"
    );
}
