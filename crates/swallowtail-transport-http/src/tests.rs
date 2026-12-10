use crate::stream::result_channel;
use crate::{
    DEFAULT_EVENT_LIMIT, HttpRequest, HttpTransport, Method, SecretHeader, SseDecodeError,
    SseDecodeErrorKind, SseDecoder, SseFrame, StreamError, StreamItem, Subscription,
    TransportError,
};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::thread;
use std::time::Duration;
use swallowtail_core::{ExecutionHostId, SafeDiagnostic};
use swallowtail_runtime::{
    BlockingJob, BlockingWorkService, BoxFuture, HostServices, RuntimeFailure, ScopeId,
};

struct ThreadedBlocking;

impl BlockingWorkService for ThreadedBlocking {
    fn run(
        &self,
        _scope: ScopeId,
        job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let (sender, receiver) = result_channel();
        thread::spawn(move || {
            let _ = sender.send(job());
        });
        Box::pin(async move {
            receiver.recv().await.ok_or_else(|| {
                RuntimeFailure::new(SafeDiagnostic::new(
                    "fixture.blocking_panicked",
                    "Fixture blocking work panicked",
                ))
            })?
        })
    }
}

fn services() -> HostServices {
    HostServices::new(ExecutionHostId::new("transport-fixture").expect("fixture host id is valid"))
        .with_blocking_work(Arc::new(ThreadedBlocking))
}

fn scope() -> ScopeId {
    ScopeId::new("transport-fixture-scope").expect("fixture scope is valid")
}

fn cancelled() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

fn serve(responder: impl FnOnce(TcpStream) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("fixture listener binds");
    let endpoint = format!(
        "http://{}",
        listener.local_addr().expect("fixture address is available")
    );
    thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            responder(stream);
        }
    });
    endpoint
}

fn read_request(stream: &mut TcpStream) -> Vec<u8> {
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
    }
    request
}

fn write_all(stream: &mut TcpStream, bytes: &[u8]) {
    let _ = stream.write_all(bytes);
    let _ = stream.flush();
}

fn read_request_line_and_body(stream: &mut TcpStream) -> (String, Vec<u8>) {
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
    }
    let body_start = request
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map_or(request.len(), |end| end + 4);
    let head = String::from_utf8_lossy(&request[..body_start]).into_owned();
    let declared = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    let mut body = request[body_start..].to_vec();
    while body.len() < declared {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => body.extend_from_slice(&chunk[..read]),
        }
    }
    let request_line = head
        .lines()
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_owned();
    (request_line, body)
}

#[test]
fn unary_exchange_returns_the_bounded_response() {
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(
            &mut stream,
            b"HTTP/1.1 200 OK\r\nX-Request-Id: fixture-id\r\nContent-Length: 2\r\n\r\nok",
        );
    });
    let response = futures_executor::block_on(HttpTransport::new().execute(
        scope(),
        &endpoint,
        HttpRequest::new(Method::Get, "/route").capture_headers(|name| name == "x-request-id"),
        &services(),
        cancelled(),
    ))
    .expect("fixture response is returned");
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"ok");
    assert_eq!(
        response.headers.get("x-request-id").map(String::as_str),
        Some("fixture-id")
    );
}

#[test]
fn duplicate_captured_headers_keep_every_value_in_wire_order() {
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(
            &mut stream,
            b"HTTP/1.1 200 OK\r\nX-Request-Id: first\r\nx-request-id:  second \r\nContent-Length: 2\r\n\r\nok",
        );
    });
    let response = futures_executor::block_on(HttpTransport::new().execute(
        scope(),
        &endpoint,
        HttpRequest::new(Method::Get, "/route").capture_headers(|name| name == "x-request-id"),
        &services(),
        cancelled(),
    ))
    .expect("fixture response is returned");
    assert_eq!(
        response.headers.get("x-request-id").map(String::as_str),
        Some("first, second")
    );
}

#[test]
fn single_dispatch_delivers_417_without_expectation_resend() {
    let endpoint = serve(|mut stream| {
        let request = String::from_utf8(read_request(&mut stream)).unwrap();
        assert!(request.starts_with("POST /route HTTP/1.1\r\n"));
        assert!(!request.to_ascii_lowercase().contains("\r\nexpect:"));
        write_all(
            &mut stream,
            b"HTTP/1.1 417 Expectation Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    });
    let response = HttpTransport::new()
        .execute_blocking(
            &endpoint,
            HttpRequest::new(Method::Post, "/route")
                .with_single_dispatch_http1()
                .with_header("Expect", "100-continue")
                .with_body(b"fixture payload".to_vec()),
            &cancelled(),
        )
        .expect("the first provider response must reach the caller");
    assert_eq!(response.status, 417);
}

#[test]
fn write_verbs_attach_their_request_bodies() {
    for (method, verb) in [(Method::Put, "PUT"), (Method::Patch, "PATCH")] {
        let endpoint = serve(move |mut stream| {
            let (request_line, body) = read_request_line_and_body(&mut stream);
            let response_body = format!("{request_line}\n{}", String::from_utf8_lossy(&body));
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                response_body.len()
            );
            write_all(&mut stream, header.as_bytes());
            write_all(&mut stream, response_body.as_bytes());
        });
        let response = futures_executor::block_on(HttpTransport::new().execute(
            scope(),
            &endpoint,
            HttpRequest::new(method, "/route").with_body(b"payload".to_vec()),
            &services(),
            cancelled(),
        ))
        .expect("fixture response is returned");
        assert_eq!(
            String::from_utf8_lossy(&response.body),
            format!("{verb} /route HTTP/1.1\npayload"),
            "{verb} must carry its body and its own request line"
        );
    }
}

#[test]
fn response_limit_aborts_instead_of_truncating() {
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        let body = vec![b'x'; 65];
        let header = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
        write_all(&mut stream, header.as_bytes());
        write_all(&mut stream, &body);
    });
    let error = futures_executor::block_on(HttpTransport::new().execute(
        scope(),
        &endpoint,
        HttpRequest::new(Method::Get, "/overflow").with_response_limit(64),
        &services(),
        cancelled(),
    ))
    .expect_err("an oversized response aborts");
    assert_eq!(error, TransportError::ResponseLimit);
}

#[test]
fn finite_exchanges_honour_an_explicit_transfer_timeout() {
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        thread::sleep(Duration::from_secs(2));
    });
    let error = futures_executor::block_on(HttpTransport::new().execute(
        scope(),
        &endpoint,
        HttpRequest::new(Method::Get, "/slow").with_transfer_timeout(Duration::from_millis(200)),
        &services(),
        cancelled(),
    ))
    .expect_err("a wedged peer times out");
    assert_eq!(error, TransportError::Transport);
}

#[test]
fn streaming_backpressure_delivers_every_frame_beyond_the_channel_capacity() {
    const FRAMES: usize = 200;
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(&mut stream, b"HTTP/1.1 200 OK\r\n\r\n");
        let mut body = Vec::new();
        body.extend_from_slice(b": keep-alive\r\n\n");
        for index in 0..FRAMES {
            body.extend_from_slice(format!("event: delta\r\ndata: {index}\n\r\n").as_bytes());
        }
        write_all(&mut stream, &body);
    });
    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events").stream_response_headers(),
            SseDecoder::new(),
            &services(),
            cancelled(),
        )
        .expect("fixture subscription starts");
    let items = futures_executor::block_on(async {
        let mut items = Vec::new();
        loop {
            let next =
                futures_util::future::poll_fn(|context| match subscription.poll_next(context) {
                    Poll::Ready(item) => Poll::Ready(item),
                    Poll::Pending => Poll::Pending,
                })
                .await;
            match next {
                Some(Ok(item)) => items.push(item),
                Some(Err(error)) => panic!("stream failed: {error:?}"),
                None => break,
            }
        }
        items
    });
    let frames: Vec<_> = items
        .into_iter()
        .filter_map(|item| match item {
            StreamItem::Body(frame) => Some(frame),
            StreamItem::Headers(_) => None,
        })
        .collect();
    assert_eq!(frames.len(), FRAMES);
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(frame.name(), Some("delta"));
        assert_eq!(frame.data(), index.to_string().as_bytes());
    }
}

#[test]
fn non_success_stream_reports_the_bounded_error_body() {
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(
            &mut stream,
            b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 7\r\n\r\nlimited",
        );
    });
    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &services(),
            cancelled(),
        )
        .expect("fixture subscription starts");
    let error = futures_executor::block_on(async {
        futures_util::future::poll_fn(|context| match subscription.poll_next(context) {
            Poll::Ready(item) => Poll::Ready(item),
            Poll::Pending => Poll::Pending,
        })
        .await
    })
    .expect("the rejection is surfaced")
    .expect_err("a rejection is a stream error");
    match error {
        StreamError::Status { status, body, .. } => {
            assert_eq!(status, 429);
            assert_eq!(body, b"limited");
        }
        other => panic!("expected a status failure, got {other:?}"),
    }
}

#[test]
fn a_terminal_stream_failure_is_polled_once_and_then_fused() {
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(
            &mut stream,
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\n\r\nfail",
        );
    });
    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &services(),
            cancelled(),
        )
        .expect("fixture subscription starts");
    let poll = |subscription: &mut Subscription<SseFrame, SseDecodeError>| {
        futures_executor::block_on(futures_util::future::poll_fn(|context| match subscription
            .poll_next(context)
        {
            Poll::Ready(item) => Poll::Ready(item),
            Poll::Pending => Poll::Pending,
        }))
    };
    let failure = poll(&mut subscription).expect("the rejection is surfaced");
    assert!(failure.is_err(), "a rejection is a stream error");
    assert!(
        poll(&mut subscription).is_none(),
        "a terminal outcome must fuse the subscription instead of repeating the failure"
    );
}

#[test]
fn dropping_a_subscription_cancels_its_worker() {
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let endpoint = serve(move |mut stream| {
        read_request(&mut stream);
        write_all(&mut stream, b"HTTP/1.1 200 OK\r\n\r\n");
        write_all(&mut stream, b"event: delta\ndata: held\n\n");
        let _ = release_rx.recv();
    });
    let subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &services(),
            cancelled(),
        )
        .expect("fixture subscription starts");
    let cancellation = subscription.cancellation();
    assert!(!cancellation.load(Ordering::SeqCst));
    drop(subscription);
    assert!(
        cancellation.load(Ordering::SeqCst),
        "dropping a subscription must cancel its blocking worker"
    );
    let _ = release_tx.send(());
}

#[test]
fn secret_headers_reject_header_injection_and_non_utf8_credentials() {
    assert_eq!(
        SecretHeader::bearer(b"secret\r\nx-injected: 1".to_vec()).expect_err("line breaks fail"),
        TransportError::CredentialInvalid
    );
    assert_eq!(
        SecretHeader::bearer(vec![0xff]).expect_err("non-UTF-8 fails"),
        TransportError::CredentialInvalid
    );
    assert_eq!(
        SecretHeader::bearer(Vec::new()).expect_err("an empty credential fails"),
        TransportError::CredentialInvalid
    );
    assert!(SecretHeader::bearer(b"secret".to_vec()).is_ok());
}

#[test]
fn endpoints_reject_credentials_queries_and_fragments() {
    let request = HttpRequest::new(Method::Get, "/v1/models").with_query("limit", "2");
    let url = request
        .resolve("https://provider.example/base/")
        .expect("an eligible endpoint resolves");
    assert_eq!(
        url.as_str(),
        "https://provider.example/base/v1/models?limit=2"
    );
    for rejected in [
        "ftp://provider.example",
        "https://user@provider.example",
        "https://provider.example?token=secret",
        "https://provider.example#fragment",
    ] {
        assert_eq!(
            request.resolve(rejected).expect_err("ineligible endpoint"),
            TransportError::EndpointInvalid
        );
    }
}

#[test]
fn subscription_delivers_sse_prefix_before_decode_failure() {
    assert_sse_prefix_before_error(
        SseDecoder::new,
        b"data: \xff\n\n",
        SseDecodeErrorKind::InvalidUtf8,
    );
}

#[test]
fn subscription_uses_the_decoder_event_limit_for_successful_responses() {
    assert_sse_prefix_before_error(
        || SseDecoder::with_event_limit(b"data: second\n\n".len()),
        b"data: exceeds\n\n",
        SseDecodeErrorKind::LimitExceeded,
    );
}

fn assert_sse_prefix_before_error(
    decoder: impl Fn() -> SseDecoder,
    malformed: &'static [u8],
    kind: SseDecodeErrorKind,
) {
    const PREFIX: &[u8] = b"data: first\n\ndata: second\n\n";
    const TRAILING: &[u8] = b"data: ignored\n\n";
    for split in [false, true] {
        let endpoint = serve(move |mut stream| {
            read_request(&mut stream);
            let body = [PREFIX, malformed, TRAILING].concat();
            let chunks = if split {
                vec![PREFIX, &body[PREFIX.len()..]]
            } else {
                vec![body.as_slice()]
            };
            let mut response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
            for chunk in chunks {
                writeln!(response, "{:x}\r", chunk.len()).unwrap();
                response.extend_from_slice(chunk);
                response.extend_from_slice(b"\r\n");
            }
            response.extend_from_slice(b"0\r\n\r\n");
            write_all(&mut stream, &response);
        });
        let mut subscription = HttpTransport::new()
            .subscribe(
                scope(),
                &endpoint,
                HttpRequest::new(Method::Get, "/events").with_response_limit(1),
                decoder(),
                &services(),
                cancelled(),
            )
            .expect("subscription starts");
        futures_executor::block_on(async {
            let mut items = Vec::new();
            while let Some(item) =
                futures_util::future::poll_fn(|context| subscription.poll_next(context)).await
            {
                items.push(item.map(|item| match item {
                    StreamItem::Body(frame) => frame.into_parts().1,
                    StreamItem::Headers(_) => panic!("headers were not requested"),
                }));
            }
            assert_eq!(
                items,
                [
                    Ok(b"first".to_vec()),
                    Ok(b"second".to_vec()),
                    Err(StreamError::Decode(SseDecodeError::new(kind))),
                ],
                "split={split}"
            );
            assert_eq!(subscription.close().await, Ok(()));
        });
    }
}

#[test]
fn sse_decoder_classifies_framing_and_encoding_errors() {
    let too_large = vec![b'x'; DEFAULT_EVENT_LIMIT + 1];
    let error = SseDecoder::new().push(&too_large).unwrap_err();
    assert_eq!(error.kind(), SseDecodeErrorKind::LimitExceeded);

    let mut decoder = SseDecoder::new();
    decoder
        .push(b"event: delta\ndata: partial")
        .expect("prefix decodes");
    let error = decoder.finish().expect_err("a partial stream fails");
    assert_eq!(error.kind(), SseDecodeErrorKind::IncompleteFrame);

    let mut decoder = SseDecoder::new();
    let error = decoder
        .push(b"\xff\xfe\n\n")
        .expect_err("invalid UTF-8 fails");
    assert_eq!(error.kind(), SseDecodeErrorKind::InvalidUtf8);
}

#[test]
fn sse_frame_diagnostics_redact_the_payload() {
    let mut decoder = SseDecoder::new();
    let frames = decoder
        .push(b"event: delta\ndata: private-payload\n\n")
        .expect("frame decodes");
    let dump = format!("{frames:?}");
    assert!(!dump.contains("private-payload"));
    let error = SseDecodeError::new(SseDecodeErrorKind::IncompleteFrame);
    assert!(!format!("{error} {error:?}").contains("private-payload"));
}

#[test]
fn routes_cannot_escape_the_endpoint_base_path() {
    let endpoint = "https://provider.example/base/v1";
    for escaping in [
        "../../other",
        "../../../secret",
        "/../../other",
        "%2e%2e/%2e%2e/other",
    ] {
        assert_eq!(
            HttpRequest::new(Method::Get, escaping)
                .resolve(endpoint)
                .expect_err("a route that climbs above the base is rejected"),
            TransportError::EndpointInvalid,
            "route {escaping}"
        );
    }
    let inside = HttpRequest::new(Method::Get, "a/../models")
        .resolve(endpoint)
        .expect("a dot segment that stays under the base resolves");
    assert_eq!(inside.as_str(), "https://provider.example/base/v1/models");
}

#[test]
fn non_secret_headers_reject_invalid_names_and_line_breaks() {
    let endpoint = "http://127.0.0.1:1";
    for (name, value) in [
        ("", "value"),
        ("bad header", "value"),
        ("x-name:injected", "value"),
        ("x-valid", "ok\r\nx-injected: 1"),
        ("x-valid", "ok\nline"),
    ] {
        let request = HttpRequest::new(Method::Get, "/route").with_header(name, value);
        assert_eq!(
            futures_executor::block_on(HttpTransport::new().execute(
                scope(),
                endpoint,
                request.clone(),
                &services(),
                cancelled(),
            ))
            .expect_err("invalid header must fail execute"),
            TransportError::Transport,
            "execute rejected ({name:?}, {value:?})"
        );
        assert_eq!(
            HttpTransport::new()
                .execute_blocking(endpoint, request.clone(), &cancelled())
                .expect_err("invalid header must fail execute_blocking"),
            TransportError::Transport,
            "execute_blocking rejected ({name:?}, {value:?})"
        );
        assert_eq!(
            HttpTransport::new()
                .subscribe(
                    scope(),
                    endpoint,
                    request,
                    SseDecoder::new(),
                    &services(),
                    cancelled(),
                )
                .err()
                .expect("invalid header must fail subscribe"),
            TransportError::Transport,
            "subscribe rejected ({name:?}, {value:?})"
        );
    }
}

#[test]
fn streaming_response_clears_interim_headers_and_emits_headers_for_empty_body() {
    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(
            &mut stream,
            b"HTTP/1.1 100 Continue\r\nX-Interim: drop-me\r\n\r\nHTTP/1.1 200 OK\r\nX-Request-Id: final-id\r\nContent-Length: 0\r\n\r\n",
        );
    });
    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/empty")
                .capture_headers(|name| name == "x-request-id" || name == "x-interim")
                .stream_response_headers(),
            SseDecoder::new(),
            &services(),
            cancelled(),
        )
        .expect("fixture subscription starts");
    let items = futures_executor::block_on(async {
        let mut items = Vec::new();
        loop {
            let next =
                futures_util::future::poll_fn(|context| match subscription.poll_next(context) {
                    Poll::Ready(item) => Poll::Ready(item),
                    Poll::Pending => Poll::Pending,
                })
                .await;
            match next {
                Some(Ok(item)) => items.push(item),
                Some(Err(error)) => panic!("stream failed: {error:?}"),
                None => break,
            }
        }
        items
    });
    assert_eq!(items.len(), 1, "empty-body 2xx must still emit headers");
    match &items[0] {
        StreamItem::Headers(headers) => {
            assert_eq!(
                headers.get("x-request-id").map(String::as_str),
                Some("final-id")
            );
            assert!(
                !headers.contains_key("x-interim"),
                "headers from 100 Continue must be cleared on the final status line"
            );
        }
        other => panic!("expected StreamItem::Headers, got {other:?}"),
    }
}

#[test]
fn sse_decoder_strips_at_most_one_leading_space_in_data() {
    let mut decoder = SseDecoder::new();
    let frames = decoder
        .push(b"data:  two spaces\n\ndata:\ttab\n\ndata:nospace\n\n")
        .expect("frames decode");
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0].data(), b" two spaces");
    assert_eq!(frames[1].data(), b"\ttab");
    assert_eq!(frames[2].data(), b"nospace");
    decoder.finish().expect("drained stream finishes");
}

#[test]
fn secret_header_line_retains_bytes_until_zeroize_and_transmits_header() {
    use zeroize::Zeroize;

    let secret = SecretHeader::bearer(b"top-secret-token".to_vec()).expect("valid secret");
    let mut line = crate::client::format_secret_header_line(&secret);
    assert_eq!(
        line.as_str(),
        "authorization: Bearer top-secret-token",
        "formatted secret line must remain intact until Zeroizing::drop / zeroize"
    );
    line.zeroize();
    assert!(
        line.is_empty(),
        "zeroize() must wipe the still-owned secret header line"
    );

    let endpoint = serve(|mut stream| {
        let mut request = Vec::new();
        let mut chunk = [0u8; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => request.extend_from_slice(&chunk[..read]),
            }
        }
        let head = String::from_utf8_lossy(&request).to_ascii_lowercase();
        let body = if head.contains("authorization: bearer top-secret-token") {
            b"ok".as_slice()
        } else {
            b"missing".as_slice()
        };
        let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
        write_all(&mut stream, response.as_bytes());
        write_all(&mut stream, body);
    });
    let response = futures_executor::block_on(HttpTransport::new().execute(
        scope(),
        &endpoint,
        HttpRequest::new(Method::Get, "/auth").with_secret_header(secret),
        &services(),
        cancelled(),
    ))
    .expect("secret header exchange succeeds");
    assert_eq!(response.body, b"ok");
}

#[test]
fn channel_sender_releases_lock_before_waking_on_send_and_drop() {
    use std::sync::Mutex;
    use std::task::{Context, Wake, Waker};

    struct ReentrantWaker {
        receiver: Arc<Mutex<crate::stream::ChannelReceiver<u32>>>,
        observed: Arc<Mutex<Vec<Option<u32>>>>,
    }

    impl Wake for ReentrantWaker {
        fn wake(self: Arc<Self>) {
            let mut receiver = self.receiver.lock().expect("test receiver lock");
            let mut noop_cx = Context::from_waker(Waker::noop());
            if let Poll::Ready(item) = receiver.poll_next(&mut noop_cx) {
                self.observed.lock().expect("observed lock").push(item);
            }
        }
    }

    let (sender, receiver) = crate::stream::channel::<u32>(1);
    let receiver = Arc::new(Mutex::new(receiver));
    let observed = Arc::new(Mutex::new(Vec::new()));
    let waker = Waker::from(Arc::new(ReentrantWaker {
        receiver: Arc::clone(&receiver),
        observed: Arc::clone(&observed),
    }));
    let mut cx = Context::from_waker(&waker);

    assert!(
        receiver
            .lock()
            .expect("test receiver lock")
            .poll_next(&mut cx)
            .is_pending(),
        "empty channel registers waker"
    );
    assert!(
        sender.send(42),
        "send must release its mutex before waking so an inline waker can poll without deadlocking"
    );
    assert_eq!(
        *observed.lock().expect("observed lock"),
        vec![Some(42)],
        "re-entrant waker polled the sent item synchronously"
    );

    assert!(
        receiver
            .lock()
            .expect("test receiver lock")
            .poll_next(&mut cx)
            .is_pending(),
        "drained channel re-registers waker"
    );
    drop(sender);
    assert_eq!(
        *observed.lock().expect("observed lock"),
        vec![Some(42), None],
        "drop must release its mutex before waking so an inline waker observes EOF without deadlocking"
    );
}

#[test]
fn secret_header_name_validation_matches_rfc9110_token_and_embedded_query_rejects_fragment() {
    for invalid_name in [
        "",
        "bad header",
        "x-name:injected",
        "x-bad(name)",
        "x-bad/name",
        "x-bad=name",
        "x-bad;name",
    ] {
        assert_eq!(
            SecretHeader::new(invalid_name, "value").expect_err("non-token header name must fail"),
            TransportError::CredentialInvalid,
            "name {invalid_name:?}"
        );
    }
    assert!(SecretHeader::new("x-api-key", "secret").is_ok());

    let endpoint = "https://provider.example/base";
    for rejected in [
        "/v1/models#fragment",
        "/v1/models?limit=2#fragment",
        "/v1/models?#fragment",
    ] {
        assert_eq!(
            HttpRequest::new(Method::Get, rejected)
                .resolve(endpoint)
                .expect_err("fragment in route or embedded query must be rejected"),
            TransportError::EndpointInvalid,
            "route {rejected:?}"
        );
    }
    let valid = HttpRequest::new(Method::Get, "/v1/models?limit=2")
        .resolve(endpoint)
        .expect("embedded query without fragment resolves");
    assert_eq!(
        valid.as_str(),
        "https://provider.example/base/v1/models?limit=2"
    );
}

#[test]
fn external_stream_cancellation_reports_cancelled_transport_error() {
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let endpoint = serve(move |mut stream| {
        read_request(&mut stream);
        write_all(&mut stream, b"HTTP/1.1 200 OK\r\n\r\n");
        write_all(&mut stream, b"event: delta\ndata: first\n\n");
        let _ = release_rx.recv();
    });
    let signal = cancelled();
    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &services(),
            Arc::clone(&signal),
        )
        .expect("fixture subscription starts");

    let first = futures_executor::block_on(futures_util::future::poll_fn(|context| {
        subscription.poll_next(context)
    }))
    .expect("first frame arrives")
    .expect("first frame decodes");
    assert!(matches!(first, StreamItem::Body(_)));

    signal.store(true, Ordering::SeqCst);

    let terminal = futures_executor::block_on(futures_util::future::poll_fn(|context| {
        subscription.poll_next(context)
    }))
    .expect("external cancellation must surface an error rather than clean EOF")
    .expect_err("external cancellation is a transport error");
    assert_eq!(
        terminal,
        StreamError::Transport(TransportError::Cancelled),
        "external cancellation must report TransportError::Cancelled"
    );
    assert!(
        futures_executor::block_on(futures_util::future::poll_fn(|context| {
            subscription.poll_next(context)
        }))
        .is_none(),
        "subscription fuses after cancellation error"
    );
    drop(release_tx);

    // Subscription::close() still treats cancellation as clean close on an active stream.
    let (close_release_tx, close_release_rx) = std::sync::mpsc::channel::<()>();
    let endpoint_close = serve(move |mut stream| {
        read_request(&mut stream);
        write_all(&mut stream, b"HTTP/1.1 200 OK\r\n\r\n");
        write_all(&mut stream, b"event: delta\ndata: held\n\n");
        let _ = close_release_rx.recv();
    });
    let mut close_subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint_close,
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &services(),
            cancelled(),
        )
        .expect("close fixture subscription starts");
    let held = futures_executor::block_on(futures_util::future::poll_fn(|context| {
        close_subscription.poll_next(context)
    }))
    .expect("held frame arrives before close")
    .expect("held frame decodes");
    assert!(matches!(held, StreamItem::Body(_)));
    futures_executor::block_on(close_subscription.close())
        .expect("Subscription::close treats TransportError::Cancelled as Ok(())");
    drop(close_release_tx);
}

#[test]
fn subscription_poll_next_drives_lazy_blocking_work_service_without_deadlock() {
    struct LazyThreadedBlocking {
        started: Arc<AtomicBool>,
    }

    impl BlockingWorkService for LazyThreadedBlocking {
        fn run(
            &self,
            _scope: ScopeId,
            job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            let started = Arc::clone(&self.started);
            // Do not spawn the blocking thread until the returned future is polled.
            Box::pin(async move {
                started.store(true, Ordering::SeqCst);
                let (sender, receiver) = result_channel();
                thread::spawn(move || {
                    let _ = sender.send(job());
                });
                receiver.recv().await.ok_or_else(|| {
                    RuntimeFailure::new(SafeDiagnostic::new(
                        "fixture.lazy_blocking_panicked",
                        "Fixture lazy blocking work panicked",
                    ))
                })?
            })
        }
    }

    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(
            &mut stream,
            b"HTTP/1.1 200 OK\r\n\r\nevent: delta\ndata: lazy-1\n\nevent: delta\ndata: lazy-2\n\n",
        );
    });
    let started = Arc::new(AtomicBool::new(false));
    let lazy_services = HostServices::new(
        ExecutionHostId::new("transport-lazy-fixture").expect("fixture host id is valid"),
    )
    .with_blocking_work(Arc::new(LazyThreadedBlocking {
        started: Arc::clone(&started),
    }));

    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &lazy_services,
            cancelled(),
        )
        .expect("lazy subscription starts");
    assert!(
        !started.load(Ordering::SeqCst),
        "lazy BlockingWorkService must not start before poll_next"
    );

    let items = futures_executor::block_on(async {
        let mut items = Vec::new();
        while let Some(item) =
            futures_util::future::poll_fn(|context| subscription.poll_next(context)).await
        {
            items.push(item.expect("stream item decodes"));
        }
        items
    });

    assert!(
        started.load(Ordering::SeqCst),
        "poll_next must poll and drive the lazy worker future"
    );
    assert_eq!(items.len(), 2);
    assert!(matches!(
        &items[0],
        StreamItem::Body(frame) if frame.data() == b"lazy-1"
    ));
    assert!(matches!(
        &items[1],
        StreamItem::Body(frame) if frame.data() == b"lazy-2"
    ));
}

#[test]
fn subscription_close_surfaces_host_blocking_failure_without_worker_result() {
    struct FailingBlocking;

    impl BlockingWorkService for FailingBlocking {
        fn run(
            &self,
            _scope: ScopeId,
            _job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            Box::pin(async {
                Err(RuntimeFailure::new(SafeDiagnostic::new(
                    "fixture.blocking_rejected",
                    "Fixture blocking work rejected",
                )))
            })
        }
    }

    struct SilentNoResultBlocking;

    impl BlockingWorkService for SilentNoResultBlocking {
        fn run(
            &self,
            _scope: ScopeId,
            _job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            Box::pin(async { Ok(()) })
        }
    }

    let failing_services = HostServices::new(
        ExecutionHostId::new("transport-failing-fixture").expect("fixture host id is valid"),
    )
    .with_blocking_work(Arc::new(FailingBlocking));
    let subscription = HttpTransport::new()
        .subscribe(
            scope(),
            "http://127.0.0.1:1",
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &failing_services,
            cancelled(),
        )
        .expect("subscription starts");
    let error = futures_executor::block_on(subscription.close())
        .expect_err("host blocking failure must surface on close");
    assert_eq!(error, StreamError::Transport(TransportError::Transport));

    let silent_services = HostServices::new(
        ExecutionHostId::new("transport-silent-fixture").expect("fixture host id is valid"),
    )
    .with_blocking_work(Arc::new(SilentNoResultBlocking));
    let subscription = HttpTransport::new()
        .subscribe(
            scope(),
            "http://127.0.0.1:1",
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &silent_services,
            cancelled(),
        )
        .expect("subscription starts");
    let error = futures_executor::block_on(subscription.close())
        .expect_err("missing worker result must surface on close");
    assert_eq!(
        error,
        StreamError::Transport(TransportError::BlockingResultMissing)
    );
}

#[test]
fn subscription_close_after_poll_drain_remains_ok_and_preserves_late_work_failure() {
    struct PanickingJobBlocking;

    impl BlockingWorkService for PanickingJobBlocking {
        fn run(
            &self,
            _scope: ScopeId,
            job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            let (sender, receiver) = result_channel();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                let _ = sender.send(result);
            });
            Box::pin(async move {
                match receiver.recv().await {
                    Some(Ok(inner)) => inner,
                    Some(Err(_)) | None => Err(RuntimeFailure::new(SafeDiagnostic::new(
                        "fixture.blocking_panicked",
                        "Fixture blocking work panicked",
                    ))),
                }
            })
        }
    }

    struct PanicAfterTwoChunksDecoder {
        pushes: usize,
    }

    impl crate::BodyDecoder for PanicAfterTwoChunksDecoder {
        type Item = usize;
        type Error = ();

        fn push(&mut self, _chunk: &[u8]) -> Result<Vec<Self::Item>, Self::Error> {
            self.pushes += 1;
            if self.pushes == 1 {
                Ok(vec![1])
            } else {
                panic!("decoder panic before terminal result");
            }
        }

        fn finish(self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    let (second_tx, second_rx) = std::sync::mpsc::channel::<()>();
    let endpoint = serve(move |mut stream| {
        read_request(&mut stream);
        write_all(&mut stream, b"HTTP/1.1 200 OK\r\n\r\nfirst");
        let _ = second_rx.recv();
        write_all(&mut stream, b"second");
    });
    let panicking_services = HostServices::new(
        ExecutionHostId::new("transport-panic-fixture").expect("fixture host id is valid"),
    )
    .with_blocking_work(Arc::new(PanickingJobBlocking));

    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            PanicAfterTwoChunksDecoder { pushes: 0 },
            &panicking_services,
            cancelled(),
        )
        .expect("subscription starts");

    let first = futures_executor::block_on(futures_util::future::poll_fn(|context| {
        subscription.poll_next(context)
    }))
    .expect("first item arrives")
    .expect("first item succeeds");
    assert_eq!(first, StreamItem::Body(1));

    let _ = second_tx.send(());
    let close_error = futures_executor::block_on(subscription.close())
        .expect_err("panicked job without terminal result must fail close");
    assert_eq!(
        close_error,
        StreamError::Transport(TransportError::Transport)
    );
}

#[test]
fn shared_cancel_flag_wakes_delivery_blocked_on_full_queue() {
    struct SignallingBlocking {
        finished_tx: std::sync::mpsc::Sender<()>,
    }

    impl BlockingWorkService for SignallingBlocking {
        fn run(
            &self,
            _scope: ScopeId,
            job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            let finished_tx = self.finished_tx.clone();
            let (sender, receiver) = result_channel();
            thread::spawn(move || {
                let outcome = job();
                let _ = finished_tx.send(());
                let _ = sender.send(outcome);
            });
            Box::pin(async move {
                receiver.recv().await.ok_or_else(|| {
                    RuntimeFailure::new(SafeDiagnostic::new(
                        "fixture.blocking_panicked",
                        "Fixture blocking work panicked",
                    ))
                })?
            })
        }
    }

    struct OverflowSignallingDecoder {
        emitted: usize,
        overflow_tx: Option<std::sync::mpsc::Sender<()>>,
    }

    impl crate::BodyDecoder for OverflowSignallingDecoder {
        type Item = usize;
        type Error = ();

        fn push(&mut self, _chunk: &[u8]) -> Result<Vec<Self::Item>, Self::Error> {
            let total = crate::STREAM_CAPACITY + 1;
            if self.emitted >= total {
                return Ok(Vec::new());
            }
            let items: Vec<usize> = (self.emitted..total).collect();
            self.emitted = total;
            if let Some(tx) = self.overflow_tx.take() {
                let _ = tx.send(());
            }
            Ok(items)
        }

        fn finish(self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let endpoint = serve(move |mut stream| {
        read_request(&mut stream);
        write_all(&mut stream, b"HTTP/1.1 200 OK\r\n\r\nbatch");
        let _ = release_rx.recv();
    });

    let (overflow_tx, overflow_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = std::sync::mpsc::channel();
    let services = HostServices::new(
        ExecutionHostId::new("transport-full-queue-cancel").expect("fixture host id is valid"),
    )
    .with_blocking_work(Arc::new(SignallingBlocking { finished_tx }));

    let signal = cancelled();
    let subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            OverflowSignallingDecoder {
                emitted: 0,
                overflow_tx: Some(overflow_tx),
            },
            &services,
            Arc::clone(&signal),
        )
        .expect("subscription starts");

    overflow_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("decoder emits enough items to fill the queue and block");
    // Give the worker thread a moment to block inside ChannelSender::send on the last item.
    assert!(
        finished_rx.recv_timeout(Duration::from_millis(50)).is_err(),
        "worker must be blocked on the full queue before cancellation"
    );

    signal.store(true, Ordering::SeqCst);

    finished_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("shared cancel flag must wake blocked delivery without dropping subscription");
    drop(release_tx);
    futures_executor::block_on(subscription.close()).expect("cancelled stream closes cleanly");
}

#[test]
fn subscription_close_surfaces_host_failure_after_terminal_result_is_drained() {
    struct LateFailingBlocking {
        gate: Arc<std::sync::Mutex<Option<crate::stream::ChannelReceiver<()>>>>,
    }

    impl BlockingWorkService for LateFailingBlocking {
        fn run(
            &self,
            _scope: ScopeId,
            job: BlockingJob,
        ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
            let (job_done_tx, job_done_rx) = result_channel();
            thread::spawn(move || {
                let _ = job();
                let _ = job_done_tx.send(());
            });
            let gate_rx = self
                .gate
                .lock()
                .expect("test gate lock")
                .take()
                .expect("gate receiver available");
            Box::pin(async move {
                let _ = job_done_rx.recv().await;
                let _ = gate_rx.recv().await;
                Err(RuntimeFailure::new(SafeDiagnostic::new(
                    "fixture.late_host_failure",
                    "Fixture host job failed after worker published result",
                )))
            })
        }
    }

    let endpoint = serve(|mut stream| {
        read_request(&mut stream);
        write_all(
            &mut stream,
            b"HTTP/1.1 200 OK\r\n\r\nevent: delta\ndata: done\n\n",
        );
    });
    let (gate_tx, gate_rx) = result_channel();
    let late_services = HostServices::new(
        ExecutionHostId::new("transport-late-fail-fixture").expect("fixture host id is valid"),
    )
    .with_blocking_work(Arc::new(LateFailingBlocking {
        gate: Arc::new(std::sync::Mutex::new(Some(gate_rx))),
    }));

    let mut subscription = HttpTransport::new()
        .subscribe(
            scope(),
            &endpoint,
            HttpRequest::new(Method::Get, "/events"),
            SseDecoder::new(),
            &late_services,
            cancelled(),
        )
        .expect("subscription starts");

    let items = futures_executor::block_on(async {
        let mut items = Vec::new();
        while let Some(item) =
            futures_util::future::poll_fn(|context| subscription.poll_next(context)).await
        {
            items.push(item.expect("stream item decodes"));
        }
        items
    });
    assert_eq!(items.len(), 1);

    let _ = gate_tx.send(());
    let error = futures_executor::block_on(subscription.close())
        .expect_err("host failure after draining terminal result must surface on close");
    assert_eq!(error, StreamError::Transport(TransportError::Transport));
}
