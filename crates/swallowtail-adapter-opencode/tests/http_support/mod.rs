use futures_channel::oneshot;
use futures_executor::block_on;
use std::any::Any;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use swallowtail_runtime::{
    BlockingJob, BlockingWorkService, BoxFuture, Deadline, DeadlineObservation, JoinedTask,
    MonotonicInstant, RuntimeFailure, ScopeId, ScopedTaskService, TimeService,
};

const HTTP_SUCCESS: &str = include_str!("../fixtures/opencode-1.14.48/http-success.json");
const SUCCESS: &str = include_str!("../fixtures/opencode-1.14.48/success.sse");
const PROVIDER_ERROR: &str = include_str!("../fixtures/opencode-1.14.48/provider-error.sse");
const OVERFLOW_RECOVERY: &str =
    include_str!("../fixtures/opencode-http-1.19.6/overflow-recovery.sse");
const UNKNOWN: &str = include_str!("../fixtures/opencode-1.14.48/unknown-event.sse");
const DISCONNECT: &str = include_str!("../fixtures/opencode-1.14.48/disconnect.sse");
const ABORTED: &str = include_str!("../fixtures/opencode-1.14.48/aborted.sse");
const DUPLICATE_USAGE: &str = include_str!("../fixtures/opencode-1.14.48/duplicate-usage.sse");
const MISSING_USAGE: &str = include_str!("../fixtures/opencode-1.14.48/missing-usage.sse");
const COMPACTION: &str = include_str!("../fixtures/opencode-v1.14.48-v1.18.10/compaction.sse");

mod delete_gate;
mod v2;
use delete_gate::DeleteResponseGate;
pub(crate) use v2::ReadFixture;

#[derive(Clone, Copy, Eq, PartialEq)]
#[allow(dead_code)]
pub enum StreamFixture {
    Success,
    OpenCodeV2,
    OpenCodeV2Read(ReadFixture),
    ProviderError,
    OverflowRecovery,
    Unknown,
    Disconnect,
    DuplicateUsage,
    MissingUsage,
    Compaction,
    InputCallbacks,
    MessageLifecycleCallbacks,
    GatedCallbackReply,
    GatedCallbackCompletion,
    GatedCallbackDisconnect,
    WaitForAbort,
    DeleteMissing,
    DeleteUnauthorized,
    DeleteServerError,
    DeleteMalformedSuccess,
    DeleteDisconnect,
    DeleteGated,
    DeleteHealthDrift,
    ImportTitleDrift,
    ImportGated,
    ReconciliationActive,
    RepeatedCursor,
    PanicOnEvent,
    HoldPromptAndAbort,
    HoldPromptAbortAndMalformedSse,
    HoldHistoryPage,
}

pub struct FixtureServer {
    endpoint: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    delete_gate: DeleteResponseGate,
    thread: Option<JoinHandle<()>>,
    server_panic: Arc<Mutex<Option<Box<dyn Any + Send>>>>,
}

struct HandleState {
    requests: Arc<Mutex<Vec<String>>>,
    aborted: Arc<AtomicBool>,
    callback_replies: Arc<AtomicUsize>,
    health_requests: Arc<AtomicUsize>,
    delete_gate: DeleteResponseGate,
    stop: Arc<AtomicBool>,
}

impl FixtureServer {
    pub fn start(fixture: StreamFixture) -> Self {
        Self::start_with_version(fixture, "1.14.48")
    }

    pub fn start_with_version(fixture: StreamFixture, server_version: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("fixture listener binds");
        listener
            .set_nonblocking(true)
            .expect("fixture listener is nonblocking");
        let address = listener.local_addr().expect("fixture address is available");
        let endpoint = format!("http://{address}");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let delete_gate = DeleteResponseGate::default();
        let server_requests = Arc::clone(&requests);
        let server_stop = Arc::clone(&stop);
        let server_delete_gate = delete_gate.clone();
        let server_version = Arc::new(server_version.to_owned());
        let thread = thread::spawn(move || {
            let aborted = Arc::new(AtomicBool::new(false));
            let callback_replies = Arc::new(AtomicUsize::new(0));
            let health_requests = Arc::new(AtomicUsize::new(0));
            let mut handlers = Vec::new();
            while !server_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if matches!(
                            fixture,
                            StreamFixture::WaitForAbort
                                | StreamFixture::InputCallbacks
                                | StreamFixture::MessageLifecycleCallbacks
                                | StreamFixture::GatedCallbackReply
                                | StreamFixture::GatedCallbackCompletion
                                | StreamFixture::GatedCallbackDisconnect
                                | StreamFixture::HoldPromptAndAbort
                                | StreamFixture::HoldPromptAbortAndMalformedSse
                                | StreamFixture::HoldHistoryPage
                        ) {
                            let requests = Arc::clone(&server_requests);
                            let stop = Arc::clone(&server_stop);
                            let aborted = Arc::clone(&aborted);
                            let health_requests = Arc::clone(&health_requests);
                            let callback_replies = Arc::clone(&callback_replies);
                            let server_version = Arc::clone(&server_version);
                            let delete_gate = server_delete_gate.clone();
                            handlers.push(thread::spawn(move || {
                                handle(
                                    stream,
                                    fixture,
                                    HandleState {
                                        requests,
                                        aborted,
                                        callback_replies,
                                        health_requests,
                                        delete_gate,
                                        stop,
                                    },
                                    &server_version,
                                );
                            }));
                        } else {
                            handle(
                                stream,
                                fixture,
                                HandleState {
                                    requests: Arc::clone(&server_requests),
                                    aborted: Arc::clone(&aborted),
                                    callback_replies: Arc::clone(&callback_replies),
                                    health_requests: Arc::clone(&health_requests),
                                    delete_gate: server_delete_gate.clone(),
                                    stop: Arc::clone(&server_stop),
                                },
                                &server_version,
                            );
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(_) => break,
                }
            }
            for handler in handlers {
                join_fixture_thread(handler);
            }
        });
        Self {
            endpoint,
            requests,
            stop,
            delete_gate,
            thread: Some(thread),
            server_panic: Arc::new(Mutex::new(None)),
        }
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .expect("fixture request lock poisoned")
            .clone()
    }

    #[allow(dead_code)]
    pub fn request_log(&self) -> Arc<Mutex<Vec<String>>> {
        Arc::clone(&self.requests)
    }

    pub(crate) fn delete_response_gate(&self) -> DeleteResponseGate {
        self.delete_gate.clone()
    }

    pub(crate) fn callback_response_gate(&self) -> DeleteResponseGate {
        self.delete_gate.clone()
    }

    /// Explicit non-`Drop` teardown: stops the server, joins its thread, and
    /// resumes any recorded fixture-thread panic. Tests that drive the fixture
    /// gate call this so a fixture defect is still a loud test failure; `Drop`
    /// itself can never do this without risking an abort.
    pub fn shutdown(&mut self) {
        self.stop_and_join();
        if let Some(payload) = self.take_server_panic()
            && !thread::panicking()
        {
            std::panic::resume_unwind(payload);
        }
    }

    fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.delete_gate.release();
        let _ = TcpStream::connect(self.endpoint.trim_start_matches("http://"));
        if let Some(thread) = self.thread.take()
            && let Err(payload) = thread.join()
        {
            *self
                .server_panic
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(payload);
        }
    }

    fn take_server_panic(&self) -> Option<Box<dyn Any + Send>> {
        self.server_panic
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl Drop for FixtureServer {
    /// Never panics. A fixture-thread panic is recorded, not resumed: this
    /// `Drop` runs during test unwinding, where any panic is non-unwinding and
    /// aborts the whole binary. `shutdown` is the asserting teardown.
    fn drop(&mut self) {
        self.stop_and_join();
        if let Some(payload) = self.take_server_panic() {
            let message = panic_message(&*payload);
            eprintln!("fixture server thread panicked during teardown: {message}");
        }
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload.downcast_ref::<&str>().map_or_else(
        || {
            payload
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_else(|| "unknown fixture panic payload".to_owned())
        },
        |message| (*message).to_owned(),
    )
}

fn join_fixture_thread(handle: JoinHandle<()>) {
    if let Err(payload) = handle.join()
        && !thread::panicking()
    {
        std::panic::resume_unwind(payload);
    }
}

#[cfg(test)]
pub(crate) fn join_fixture_thread_for_test(handle: JoinHandle<()>) {
    join_fixture_thread(handle);
}

fn is_client_disconnect(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
    )
}

fn write_fixture(stream: &mut TcpStream, data: &[u8]) {
    if let Err(error) = stream.write_all(data)
        && !is_client_disconnect(&error)
    {
        panic!("fixture response writes: {error}");
    }
}

fn write_fixture_fmt(stream: &mut TcpStream, formatted: &str) {
    write_fixture(stream, formatted.as_bytes());
}

fn flush_fixture(stream: &mut TcpStream) {
    if let Err(error) = stream.flush()
        && !is_client_disconnect(&error)
    {
        panic!("fixture response flush: {error}");
    }
}

include!("handlers.rs");
include!("responses.rs");

include!("services.rs");
