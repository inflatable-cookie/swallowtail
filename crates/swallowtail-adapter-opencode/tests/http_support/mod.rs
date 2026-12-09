use std::any::Any;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

mod v2;
pub(crate) use v2::ReadFixture;

#[derive(Clone, Copy, Eq, PartialEq)]
#[allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) enum StreamFixture {
    OpenCodeV2,
    OpenCodeV2Read(ReadFixture),
}

pub(crate) struct FixtureServer {
    endpoint: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    server_panic: Arc<Mutex<Option<Box<dyn Any + Send>>>>,
}

impl FixtureServer {
    pub(crate) fn start(fixture: StreamFixture) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("fixture listener binds");
        listener
            .set_nonblocking(true)
            .expect("fixture listener is nonblocking");
        let address = listener.local_addr().expect("fixture address is available");
        let endpoint = format!("http://{address}");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let server_requests = Arc::clone(&requests);
        let server_stop = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let mut probes = 0;
            while !server_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => handle(stream, fixture, &server_requests, &mut probes),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            endpoint,
            requests,
            stop,
            thread: Some(thread),
            server_panic: Arc::new(Mutex::new(None)),
        }
    }

    pub(crate) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub(crate) fn requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .expect("fixture request lock poisoned")
            .clone()
    }

    /// Explicit non-`Drop` teardown: stops the server, joins its thread, and
    /// resumes any recorded fixture-thread panic. Tests that drive the fixture
    /// gate call this so a fixture defect is still a loud test failure; `Drop`
    /// itself can never do this without risking an abort.
    pub(crate) fn shutdown(&mut self) {
        self.stop_and_join();
        if let Some(payload) = self.take_server_panic()
            && !thread::panicking()
        {
            std::panic::resume_unwind(payload);
        }
    }

    fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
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

include!("handlers.rs");
include!("responses.rs");
