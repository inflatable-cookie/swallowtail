use super::budget::{PromptBudget, Refusal, RequestPermit};
use crate::failure::failure;
use futures_channel::oneshot;
use futures_executor::block_on;
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use swallowtail_runtime::{HostServices, RuntimeFailure, ScopeId};
use swallowtail_transport_http::{
    BodyDecoder, HttpRequest, HttpTransport, Method, SecretHeader, StreamError, StreamItem,
};
use zeroize::Zeroizing;

const PATH: &str = "/v1/chat/completions";
const IO_WAIT: Duration = Duration::from_millis(200);
const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 4 * 1024 * 1024;
const REQUEST_WINDOW: Duration = Duration::from_secs(5);

struct Target {
    endpoint: String,
    credential: SecretHeader,
    model: String,
    token: Zeroizing<String>,
    services: HostServices,
    scope: ScopeId,
}

#[derive(Default)]
struct State {
    active: Mutex<Option<Arc<PromptBudget>>>,
    stopping: AtomicBool,
}

pub(super) struct Gateway {
    addr: SocketAddrV4,
    state: Arc<State>,
    worker: Option<JoinHandle<()>>,
    done: oneshot::Receiver<()>,
}

impl Gateway {
    pub(super) fn start(
        endpoint: String,
        credential: SecretHeader,
        model: String,
        token: Zeroizing<String>,
        services: HostServices,
        scope: ScopeId,
    ) -> Result<Self, RuntimeFailure> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| unavailable())?;
        let std::net::SocketAddr::V4(addr) = listener.local_addr().map_err(|_| unavailable())?
        else {
            return Err(unavailable());
        };
        listener.set_nonblocking(true).map_err(|_| unavailable())?;
        let state = Arc::new(State::default());
        let worker_state = Arc::clone(&state);
        let target = Target {
            endpoint,
            credential,
            model,
            token,
            services,
            scope,
        };
        let (done_sender, done) = oneshot::channel();
        let worker = thread::Builder::new()
            .name("swallowtail-opencode-gateway".into())
            .spawn(move || {
                serve(listener, &worker_state, &target);
                let _ = done_sender.send(());
            })
            .map_err(|_| unavailable())?;
        Ok(Self {
            addr,
            state,
            worker: Some(worker),
            done,
        })
    }

    pub(super) fn port(&self) -> u16 {
        self.addr.port()
    }

    pub(super) fn arm(&self, budget: Arc<PromptBudget>) {
        let mut active = self.state.active.lock().expect("gateway lock poisoned");
        *active = Some(budget);
    }

    fn signal_stop(&self) {
        self.state.stopping.store(true, Ordering::SeqCst);
        if let Some(active) = self
            .state
            .active
            .lock()
            .expect("gateway lock poisoned")
            .take()
        {
            active.close();
        }
        if let Some(worker) = self.worker.as_ref() {
            worker.thread().unpark();
        }
    }

    pub(super) async fn close(&mut self) -> Result<(), RuntimeFailure> {
        self.signal_stop();
        if self.worker.is_some() {
            let _ = (&mut self.done).await;
        }
        if let Some(worker) = self.worker.take() {
            worker.join().map_err(|_| unavailable())?;
        }
        Ok(())
    }
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.signal_stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn serve(listener: TcpListener, state: &State, target: &Target) {
    while !state.stopping.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let active = state.active.lock().expect("gateway lock poisoned").clone();
                let _ = serve_request(&mut stream, active.as_deref(), state, target);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::park_timeout(IO_WAIT)
            }
            Err(_) => break,
        }
    }
}

fn serve_request(
    stream: &mut TcpStream,
    active: Option<&PromptBudget>,
    state: &State,
    target: &Target,
) -> io::Result<()> {
    stream.set_read_timeout(Some(IO_WAIT))?;
    stream.set_write_timeout(Some(IO_WAIT))?;
    let Some(budget) = active else {
        return reject(stream, 403, "No submitted prompt");
    };
    let Some(body) = read_request(stream, state, target)? else {
        return reject(stream, 400, "Unsupported provider request");
    };
    match budget.admit() {
        Err(Refusal::Stopped) => reject(stream, 403, "Prompt stopped"),
        Err(Refusal::Exhausted) => reject(stream, 400, "Provider request budget exhausted"),
        Err(Refusal::RetryUnverified) => {
            reject(stream, 400, "Provider recovery record unavailable")
        }
        Ok(permit) => block_on(forward(stream, target, permit, body)),
    }
}

fn read_request(
    stream: &mut TcpStream,
    state: &State,
    target: &Target,
) -> io::Result<Option<Vec<u8>>> {
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    let expiry = Instant::now() + REQUEST_WINDOW;
    while !head.ends_with(b"\r\n\r\n") {
        let remaining = HEADER_LIMIT.saturating_sub(head.len());
        if remaining == 0 || Instant::now() >= expiry || state.stopping.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if reader
            .by_ref()
            .take(remaining as u64)
            .read_until(b'\n', &mut head)?
            == 0
        {
            return Ok(None);
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut request = httparse::Request::new(&mut headers);
    if !matches!(request.parse(&head), Ok(httparse::Status::Complete(_)))
        || request.method != Some("POST")
        || request.path != Some(PATH)
    {
        return Ok(None);
    }
    let mut length = None;
    let mut authorization = None;
    for header in request.headers.iter() {
        if header.name.eq_ignore_ascii_case("transfer-encoding") {
            return Ok(None);
        }
        if header.name.eq_ignore_ascii_case("content-length")
            && length.replace(header.value).is_some()
        {
            return Ok(None);
        }
        if header.name.eq_ignore_ascii_case("authorization")
            && authorization.replace(header.value).is_some()
        {
            return Ok(None);
        }
    }
    let Some(length) = length
        .and_then(|raw| std::str::from_utf8(raw).ok())
        .and_then(|text| text.parse::<usize>().ok())
        .filter(|length| (1..=BODY_LIMIT).contains(length))
    else {
        return Ok(None);
    };
    if authorization.and_then(|value| value.strip_prefix(b"Bearer "))
        != Some(target.token.as_bytes())
    {
        return Ok(None);
    }
    let mut body = Vec::with_capacity(length);
    while body.len() < length {
        if Instant::now() >= expiry || state.stopping.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let amount = (length - body.len()).min(8192);
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(None);
        }
        let amount = amount.min(available.len());
        body.extend_from_slice(&available[..amount]);
        reader.consume(amount);
    }
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return Ok(None);
    };
    if payload.get("model").and_then(Value::as_str) != Some(target.model.as_str())
        || payload.get("stream").and_then(Value::as_bool) != Some(true)
    {
        return Ok(None);
    }
    Ok(Some(body))
}

async fn forward(
    stream: &mut TcpStream,
    target: &Target,
    permit: RequestPermit<'_>,
    body: Vec<u8>,
) -> io::Result<()> {
    let request = HttpRequest::new(Method::Post, PATH)
        .with_single_dispatch_http1()
        .with_header("content-type", "application/json")
        .with_secret_header(target.credential.clone())
        .capture_headers(|name| matches!(name, "content-type" | "retry-after" | "retry-after-ms"))
        .with_body(body);
    let subscription = HttpTransport::new().subscribe(
        target.scope.clone(),
        &target.endpoint,
        request,
        Chunks,
        &target.services,
        permit.cancellation(),
    );
    let Ok(mut subscription) = subscription else {
        permit.failed(502);
        return reject(stream, 502, "Provider transport unavailable");
    };
    let mut began = false;
    let write_result = loop {
        let item = std::future::poll_fn(|cx| subscription.poll_next(cx)).await;
        match item {
            Some(Ok(StreamItem::Body(bytes))) => {
                if !began {
                    began = true;
                    if let Err(error) = start_response(stream, 200, "text/event-stream") {
                        break Err(error);
                    }
                }
                if let Err(error) = stream.write_all(&bytes) {
                    break Err(error);
                }
            }
            Some(Ok(StreamItem::Headers(_))) => {}
            Some(Err(StreamError::Status {
                status,
                headers,
                body,
            })) if !began => {
                if !(400..=599).contains(&status) {
                    permit.failed(502);
                    break reject(stream, 502, "Provider returned an unsupported status");
                }
                permit.failed(status);
                break (|| {
                    write!(stream, "HTTP/1.1 {status} Gateway\r\nConnection: close\r\n")?;
                    for (name, value) in headers {
                        if value.is_ascii() && !value.bytes().any(|byte| byte.is_ascii_control()) {
                            write!(stream, "{name}: {value}\r\n")?;
                        }
                    }
                    stream.write_all(b"\r\n")?;
                    stream.write_all(&body)
                })();
            }
            Some(Err(_)) if !began => {
                permit.failed(502);
                break reject(stream, 502, "Provider transport failed");
            }
            Some(Err(_)) => break Err(io::Error::other("provider stream did not finish")),
            None if !began => {
                permit.failed(502);
                break reject(stream, 502, "Provider stream was empty");
            }
            None => break Ok(()),
        }
    };
    let _ = subscription.close().await;
    write_result
}

fn start_response(stream: &mut TcpStream, status: u32, content_type: &str) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status} Gateway\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n"
    )
}

fn reject(stream: &mut TcpStream, status: u32, message: &'static str) -> io::Result<()> {
    start_response(stream, status, "application/json")?;
    write!(stream, r#"{{"error":{{"message":"{message}"}}}}"#)
}

struct Chunks;

impl BodyDecoder for Chunks {
    type Item = Vec<u8>;
    type Error = std::convert::Infallible;

    fn push(&mut self, chunk: &[u8]) -> Result<Vec<Self::Item>, Self::Error> {
        Ok(vec![chunk.to_vec()])
    }

    fn finish(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn unavailable() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.managed.gateway_unavailable",
        "OpenCode model gateway is unavailable",
    )
}
