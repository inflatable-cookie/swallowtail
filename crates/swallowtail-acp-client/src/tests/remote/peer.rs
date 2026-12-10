//! A scripted loopback ACP agent speaking HTTP/2 with SSE, or WebSocket.

use async_tungstenite::tungstenite::Message as WebSocketMessage;
use async_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::channel::{Channel, Sender};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use serde_json::{Value, json};
use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use swallowtail_core::sync::MutexExt as _;
use tokio::net::TcpListener;

const SESSION: &str = "session-remote";

type Received = Arc<Mutex<Vec<&'static str>>>;

/// The agent runs on its own thread: joining a testkit task blocks the caller,
/// which must not also be the thread that answers the client.
pub(super) struct Peer {
    endpoint: String,
    received: Received,
    server: std::thread::JoinHandle<()>,
}

impl Peer {
    pub(super) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub(super) fn received(&self) -> Vec<&'static str> {
        self.received.lock_unpoisoned().clone()
    }

    /// Waits for the agent to finish serving its one connection, then returns
    /// what it received.
    pub(super) fn join(self) -> Vec<&'static str> {
        self.server.join().expect("peer completes");
        self.received.lock_unpoisoned().clone()
    }

    pub(super) fn websocket() -> Self {
        Self::start("ws", serve_websocket)
    }

    pub(super) fn http2(refuse_delete: bool) -> Self {
        Self::start("http", move |listener, received| {
            serve_http2(listener, received, refuse_delete)
        })
    }

    fn start<F>(
        scheme: &str,
        serve: impl FnOnce(TcpListener, Received) -> F + Send + 'static,
    ) -> Self
    where
        F: Future<Output = ()>,
    {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let address = listener.local_addr().expect("loopback address");
        let received = Received::default();
        let agent_received = Arc::clone(&received);
        let server = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("agent runtime")
                .block_on(async move {
                    let listener = TcpListener::from_std(listener).expect("agent listener");
                    serve(listener, agent_received).await;
                });
        });
        Self {
            endpoint: format!("{scheme}://{address}/acp"),
            received,
            server,
        }
    }
}

async fn serve_http2(listener: TcpListener, received: Received, refuse_delete: bool) {
    let agent = Arc::new(HttpAgent {
        received,
        refuse_delete,
        connection_stream: tokio::sync::Mutex::new(None),
        session_stream: tokio::sync::Mutex::new(None),
    });
    let (stream, _) = listener.accept().await.expect("client connects");
    let service = service_fn(move |request| Arc::clone(&agent).serve(request));
    let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

/// What one client message was, and the agent messages it releases in order.
fn script(message: &Value) -> (&'static str, Vec<Value>) {
    let id = &message["id"];
    match message["method"].as_str() {
        Some("initialize") => (
            "initialize",
            vec![json!({"jsonrpc": "2.0", "id": id, "result": {
                "protocolVersion": 1,
                "connectionId": "connection-remote",
                "agentCapabilities": {"loadSession": false}
            }})],
        ),
        Some("session/new") => (
            "session/new",
            vec![json!({"jsonrpc": "2.0", "id": id, "result": {"sessionId": SESSION}})],
        ),
        Some("session/prompt") => (
            "session/prompt",
            vec![
                json!({"jsonrpc": "2.0", "method": "session/update", "params": {
                    "sessionId": SESSION,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "text", "text": "remote fixture response"}
                    }
                }}),
                json!({"jsonrpc": "2.0", "id": "permission-1",
                "method": "session/request_permission",
                "params": {
                    "sessionId": SESSION,
                    "toolCall": {"toolCallId": "tool-1"},
                    "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]
                }}),
            ],
        ),
        None if id == "permission-1" => {
            // The prompt is the third client request, after ids 0 and 1.
            (
                "permission",
                vec![json!({"jsonrpc": "2.0", "id": 2, "result": {"stopReason": "end_turn"}})],
            )
        }
        _ => ("unexpected", Vec::new()),
    }
}

async fn serve_websocket(listener: TcpListener, received: Received) {
    #[allow(
        clippy::unnecessary_wraps,
        clippy::result_large_err,
        reason = "the upgrade callback signature is fixed by tungstenite"
    )]
    fn upgrade(_: &Request, mut response: Response) -> Result<Response, ErrorResponse> {
        response.headers_mut().insert(
            "acp-connection-id",
            "connection-remote".parse().expect("header value"),
        );
        Ok(response)
    }

    let (stream, _) = listener.accept().await.expect("client connects");
    let mut socket = async_tungstenite::tokio::accept_hdr_async(stream, upgrade)
        .await
        .expect("upgrade");
    while let Some(Ok(frame)) = socket.next().await {
        match frame {
            WebSocketMessage::Text(text) => {
                let message: Value = serde_json::from_str(text.as_str()).expect("client JSON");
                let (seen, replies) = script(&message);
                received.lock_unpoisoned().push(seen);
                for reply in replies {
                    socket
                        .send(WebSocketMessage::Text(reply.to_string().into()))
                        .await
                        .expect("agent send");
                }
            }
            WebSocketMessage::Close(_) => {
                received.lock_unpoisoned().push("close");
                return;
            }
            _ => {}
        }
    }
}

type AgentBody = UnsyncBoxBody<Bytes, Infallible>;
type Events = tokio::sync::Mutex<Option<Sender<Bytes, Infallible>>>;

struct HttpAgent {
    received: Received,
    refuse_delete: bool,
    connection_stream: Events,
    session_stream: Events,
}

impl HttpAgent {
    async fn serve(
        self: Arc<Self>,
        request: hyper::Request<Incoming>,
    ) -> Result<hyper::Response<AgentBody>, Infallible> {
        let session = request.headers().contains_key("acp-session-id");
        if request.method() == hyper::Method::GET {
            let (sender, body) = Channel::new(8);
            let stream = if session {
                &self.session_stream
            } else {
                &self.connection_stream
            };
            *stream.lock().await = Some(sender);
            return Ok(hyper::Response::builder()
                .header("content-type", "text/event-stream")
                .body(body.boxed_unsync())
                .expect("stream response"));
        }
        if request.method() == hyper::Method::DELETE {
            self.received.lock_unpoisoned().push("DELETE");
            return Ok(status(if self.refuse_delete { 500 } else { 202 }));
        }
        let body = request
            .into_body()
            .collect()
            .await
            .expect("client body")
            .to_bytes();
        let message: Value = serde_json::from_slice(&body).expect("client JSON");
        let (seen, replies) = script(&message);
        self.received.lock_unpoisoned().push(seen);
        if seen == "initialize" {
            return Ok(hyper::Response::builder()
                .header("content-type", "application/json")
                .header("acp-connection-id", "connection-remote")
                .body(Full::new(Bytes::from(replies[0].to_string())).boxed_unsync())
                .expect("initialize response"));
        }
        // Session creation answers on the connection stream; everything that
        // belongs to the session answers on its own.
        let stream = if seen == "session/new" {
            &self.connection_stream
        } else {
            &self.session_stream
        };
        let mut stream = stream.lock().await;
        let sender = stream.as_mut().expect("event stream is open");
        for reply in replies {
            sender
                .send_data(Bytes::from(format!("data: {reply}\n\n")))
                .await
                .expect("agent event");
        }
        Ok(status(202))
    }
}

fn status(code: u16) -> hyper::Response<AgentBody> {
    hyper::Response::builder()
        .status(code)
        .body(Empty::new().boxed_unsync())
        .expect("status response")
}
