use super::budget::{PromptBudget, Refusal, RequestPermit};
use crate::failure::failure;
use futures_channel::oneshot;
use futures_executor::block_on;
use serde_json::Value;
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use swallowtail_core::sync::MutexExt as _;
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
const WRITE_WINDOW: Duration = Duration::from_secs(5);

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
        let mut active = self.state.active.lock_unpoisoned();
        *active = Some(budget);
    }

    fn signal_stop(&self) {
        self.state.stopping.store(true, Ordering::SeqCst);
        if let Some(active) = self.state.active.lock_unpoisoned().take() {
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
                let active = state.active.lock_unpoisoned().clone();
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
    // Some platforms inherit the listener's nonblocking mode on accept.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(IO_WAIT))?;
    stream.set_write_timeout(Some(IO_WAIT))?;
    let mut client = Client {
        stream,
        state,
        budget: active,
        read_expiry: Instant::now() + REQUEST_WINDOW,
    };
    let Some(budget) = active else {
        return reject(&mut client, 403, "No submitted prompt");
    };
    let Some(body) = read_request(&mut client, target)? else {
        return reject(&mut client, 400, "Unsupported provider request");
    };
    let (status, message) = match budget.admit() {
        Err(Refusal::Stopped) => (403, "Prompt stopped"),
        Err(Refusal::Exhausted) => (400, "Provider request budget exhausted"),
        Err(Refusal::RetryUnverified) => (400, "Provider recovery record unavailable"),
        Ok(permit) => return block_on(forward(&mut client, target, permit, body)),
    };
    // Let the server deliver an admission refusal even when the prompt is closed.
    client.budget = None;
    reject(&mut client, status, message)
}

struct Client<'a> {
    stream: &'a mut TcpStream,
    state: &'a State,
    budget: Option<&'a PromptBudget>,
    read_expiry: Instant,
}

impl Client<'_> {
    fn wait_for_io<T>(
        &mut self,
        expiry: Instant,
        mut operation: impl FnMut(&mut TcpStream) -> io::Result<T>,
    ) -> io::Result<T> {
        loop {
            if self.state.stopping.load(Ordering::SeqCst)
                || self.budget.is_some_and(PromptBudget::is_stopped)
            {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            if Instant::now() >= expiry {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match operation(self.stream) {
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                result => return result,
            }
        }
    }

    fn send(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        // A streaming response can outlast the request read window. Limit each
        // write and retain the prompt's cancellation and deadline throughout.
        let expiry = Instant::now() + WRITE_WINDOW;
        while !bytes.is_empty() {
            let written = self.wait_for_io(expiry, |stream| stream.write(bytes))?;
            if written == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            bytes = &bytes[written..];
        }
        Ok(())
    }
}

impl Read for Client<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.wait_for_io(self.read_expiry, |stream| stream.read(buffer))
    }
}

fn read_request(client: &mut Client<'_>, target: &Target) -> io::Result<Option<Vec<u8>>> {
    let mut reader = BufReader::new(client);
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let remaining = HEADER_LIMIT.saturating_sub(head.len());
        if remaining == 0 {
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
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(None);
        }
        let amount = (length - body.len()).min(available.len());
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

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
async fn forward(
    client: &mut Client<'_>,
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
        return reject(client, 502, "Provider transport unavailable");
    };
    let mut began = false;
    let write_result = loop {
        let item = std::future::poll_fn(|cx| subscription.poll_next(cx)).await;
        match item {
            Some(Ok(StreamItem::Body(bytes))) => {
                if !began {
                    began = true;
                    if let Err(error) =
                        client.send(response_head(200, "text/event-stream").as_bytes())
                    {
                        break Err(error);
                    }
                }
                if let Err(error) = client.send(&bytes) {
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
                    break reject(client, 502, "Provider returned an unsupported status");
                }
                permit.failed(status);
                break (|| {
                    let mut head = format!("HTTP/1.1 {status} Gateway\r\nConnection: close\r\n");
                    for (name, value) in headers {
                        if value.is_ascii() && !value.bytes().any(|byte| byte.is_ascii_control()) {
                            write!(head, "{name}: {value}\r\n")
                                .expect("writing to a String cannot fail");
                        }
                    }
                    head.push_str("\r\n");
                    client.send(head.as_bytes())?;
                    client.send(&body)
                })();
            }
            Some(Err(_)) if !began => {
                permit.failed(502);
                break reject(client, 502, "Provider transport failed");
            }
            Some(Err(_)) => break Err(io::Error::other("provider stream did not finish")),
            None if !began => {
                permit.failed(502);
                break reject(client, 502, "Provider stream was empty");
            }
            None => break Ok(()),
        }
    };
    let _ = subscription.close().await;
    write_result
}

fn response_head(status: u32, content_type: &str) -> String {
    format!(
        "HTTP/1.1 {status} Gateway\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n"
    )
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn reject(client: &mut Client<'_>, status: u32, message: &'static str) -> io::Result<()> {
    let mut response = response_head(status, "application/json");
    write!(response, r#"{{"error":{{"message":"{message}"}}}}"#)
        .expect("writing to a String cannot fail");
    client.send(response.as_bytes())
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

#[cfg(test)]
mod tests {
    use super::super::budget::tests::Clock;
    use super::*;
    use std::num::NonZeroU32;
    use swallowtail_core::ExecutionHostId;

    #[test]
    fn gateway_reads_a_delayed_header_and_piecewise_large_body() {
        let mut gateway = Gateway::start(
            "http://127.0.0.1:1".to_owned(),
            SecretHeader::new("authorization", "Bearer upstream-fixture").unwrap(),
            "fixture".to_owned(),
            Zeroizing::new("gateway-fixture".to_owned()),
            HostServices::new(ExecutionHostId::new("gateway-host").unwrap()),
            ScopeId::new("gateway-scope").unwrap(),
        )
        .unwrap();
        let budget = Arc::new(PromptBudget::new(
            NonZeroU32::MIN,
            None,
            Arc::new(Clock::default()),
        ));
        // Fill the budget so parsing must complete but no upstream can be used.
        drop(budget.admit().unwrap());
        gateway.arm(Arc::clone(&budget));
        let body = format!(
            r#"{{"model":"fixture","stream":true,"image":"{}"}}"#,
            "x".repeat(3 * 1024 * 1024)
        );
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, gateway.port())).unwrap();
        client.set_read_timeout(Some(REQUEST_WINDOW)).unwrap();
        client.set_write_timeout(Some(REQUEST_WINDOW)).unwrap();
        thread::sleep(IO_WAIT + Duration::from_millis(50));
        write!(client, "POST {PATH} HTTP/1.1\r\nAuthorization: Bearer ").unwrap();
        thread::sleep(IO_WAIT + Duration::from_millis(50));
        write!(
            client,
            "gateway-fixture\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        for (index, chunk) in body.as_bytes().chunks(64 * 1024).enumerate() {
            client.write_all(chunk).unwrap();
            if index == 4 {
                thread::sleep(IO_WAIT + Duration::from_millis(50));
            }
        }
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        block_on(gateway.close()).unwrap();
        assert!(response.starts_with("HTTP/1.1 400 Gateway\r\n"));
        assert!(response.contains("Provider request budget exhausted"));
        assert!(budget.exhausted());
    }

    #[test]
    fn socket_writes_preserve_bytes_when_the_reader_pauses() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        reader.set_read_timeout(Some(WRITE_WINDOW)).unwrap();
        let (mut writer, _) = listener.accept().unwrap();
        writer.set_write_timeout(Some(IO_WAIT)).unwrap();
        let state = State::default();
        let payload: Vec<_> = (0..=255).cycle().take(4 * 1024 * 1024).collect();
        thread::scope(|scope| {
            let transfer = scope.spawn(|| {
                let mut client = Client {
                    stream: &mut writer,
                    state: &state,
                    budget: None,
                    read_expiry: Instant::now(),
                };
                let result = client.send(&payload);
                writer.shutdown(std::net::Shutdown::Write).unwrap();
                result
            });
            thread::sleep(IO_WAIT + Duration::from_millis(50));
            let mut received = Vec::new();
            reader.read_to_end(&mut received).unwrap();
            transfer.join().unwrap().unwrap();
            assert_eq!(received, payload);
        });
    }
}
