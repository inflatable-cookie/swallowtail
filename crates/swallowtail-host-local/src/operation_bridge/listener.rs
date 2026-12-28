//! The single operation-scoped private loopback listener.
//!
//! This module owns the socket, accept loop, HTTP framing, bearer admission,
//! namespace/path demux, and every connection join. Closed profiles only
//! register frame handlers here; they never bind or accept independently.

use crate::output::failure;
use crate::wire::REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{RuntimeFailure, WATCHER_BRIDGE_MAX_BODY_BYTES};
use zeroize::Zeroizing;

/// Transport stall bound. It covers progress inside one frame, the first
/// frame of a connection that has not authenticated, and every write.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// Whole-frame budget once the first byte of a frame has arrived. Each read
/// is bounded by `IO_TIMEOUT` and by what remains of this budget.
const FRAME_BUDGET: Duration = Duration::from_secs(10);
/// How often an authenticated idle wait re-checks route revocation and close.
/// Close also shuts the read side, so this only bounds revocation latency.
const IDLE_POLL: Duration = Duration::from_millis(250);
/// Concurrent connection bound for one operation listener. A bridge serves a
/// handful of local tool processes; the bound stops a local client from
/// exhausting threads and descriptors before it has to authenticate.
const MAX_CONNECTIONS: usize = 32;
const HEADER_TERMINATOR: &[u8] = b"\r\n\r\n";
const WATCHER_NAMESPACE: &str = "watcher";
const REGISTERED_TOOL_NAMESPACE: &str = "registered-tool";

/// Stable namespace label used by watcher route registration.
pub(crate) const fn namespace_watcher() -> &'static str {
    WATCHER_NAMESPACE
}

/// Stable namespace label used by registered-tool route registration.
pub(crate) const fn namespace_registered_tool() -> &'static str {
    REGISTERED_TOOL_NAMESPACE
}

/// Transport timing for one listener. Production always uses
/// `PRODUCTION_TIMING`; unit tests inject short boundaries to prove each branch.
#[derive(Clone, Copy)]
struct Timing {
    io: Duration,
    frame: Duration,
    idle_poll: Duration,
    /// Most connections one listener serves at once. Past it, a new
    /// connection is closed before a thread is spawned for it.
    max_connections: usize,
}

const PRODUCTION_TIMING: Timing = Timing {
    io: IO_TIMEOUT,
    frame: FRAME_BUDGET,
    idle_poll: IDLE_POLL,
    max_connections: MAX_CONNECTIONS,
};

/// One frame after the operation kernel has authenticated its route.
pub(crate) struct OperationBridgeFrame {
    /// The accepted TCP connection identity, stable across its frames.
    pub(crate) connection_id: u64,
    /// The bounded JSON-RPC body. The bearer is deliberately absent.
    pub(crate) body: Vec<u8>,
}

/// A profile response written by the operation-owned connection loop.
pub(crate) struct OperationBridgeResponse {
    pub(crate) status: u16,
    pub(crate) reason: &'static str,
    pub(crate) body: Vec<u8>,
    pub(crate) connection: &'static str,
}

impl OperationBridgeResponse {
    pub(crate) fn close(status: u16, reason: &'static str, body: Vec<u8>) -> Self {
        Self {
            status,
            reason,
            body,
            connection: "close",
        }
    }

    pub(crate) fn keep_alive(status: u16, reason: &'static str, body: Vec<u8>) -> Self {
        Self {
            status,
            reason,
            body,
            connection: "keep-alive",
        }
    }
}

pub(crate) type FrameHandler =
    Arc<dyn Fn(OperationBridgeFrame) -> OperationBridgeResponse + Send + Sync>;

pub(crate) struct OperationBridgeRouteSpec {
    pub(crate) path: &'static str,
    pub(crate) transport_generation: Option<u64>,
    pub(crate) server_name: Option<&'static str>,
    pub(crate) handler: FrameHandler,
}

struct Route {
    /// Unique per registration on this listener. A replacement at the same
    /// path gets a new id, so connections bound to the old one never match it.
    id: u64,
    namespace: &'static str,
    generation: u64,
    transport_generation: Option<u64>,
    server_name: Option<&'static str>,
    handler: FrameHandler,
}

struct RouteAdmission {
    id: u64,
    identity_current: bool,
    body_limit: usize,
}

/// A registration held by one profile lease. Dropping it removes the route;
/// the operation listener remains until the registry observes that no profile
/// lease remains for the operation.
pub(crate) struct OperationBridgeRoute {
    owner: Arc<OperationBridgeListener>,
    path: String,
    id: u64,
}

impl Drop for OperationBridgeRoute {
    fn drop(&mut self) {
        {
            let mut routes = self.owner.routes.lock_unpoisoned();
            // Remove only this registration: a replacement at the same path stays.
            if routes
                .get(&self.path)
                .is_some_and(|route| route.id == self.id)
            {
                routes.remove(&self.path);
            }
        }
        // Wake the idle readers that authenticated on this registration, so they
        // end now rather than on their next poll.
        for connection in self.owner.connections.lock_unpoisoned().iter() {
            if connection.bound.load(Ordering::SeqCst) == self.id {
                shutdown_wake(&connection.wake);
            }
        }
    }
}

/// One accepted connection's join handle and its shutdown wake.
///
/// The wake is a `try_clone` of the accepted stream. Shutting its read side
/// down ends the connection loop's blocking peek on an event instead of on
/// the idle poll; the write side stays open so a handler already in flight
/// still delivers its response before the loop exits. The connection thread
/// drops the wake on exit, so the clone's descriptor never outlives the
/// connection. The join handle never leaves this entry: `close` joins every
/// entry, and the accept loop joins entries whose threads have finished.
struct AcceptedConnection {
    thread: JoinHandle<()>,
    wake: Arc<Mutex<Option<TcpStream>>>,
    /// The id of the route registration this connection authenticated on, or 0.
    bound: Arc<AtomicU64>,
}

/// Shuts the read side of one connection's wake, if the connection still holds it.
fn shutdown_wake(wake: &Mutex<Option<TcpStream>>) {
    if let Some(stream) = wake.lock_unpoisoned().as_ref() {
        let _ = stream.shutdown(Shutdown::Read);
    }
}

/// One listener and one accept loop for one operation.
pub(crate) struct OperationBridgeListener {
    listener_addr: SocketAddr,
    bearer: Zeroizing<String>,
    listener: Mutex<Option<TcpListener>>,
    timing: Timing,
    routes: Mutex<BTreeMap<String, Route>>,
    closed: AtomicBool,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
    connections: Mutex<Vec<AcceptedConnection>>,
    next_connection_id: AtomicU64,
    next_route_id: AtomicU64,
}

impl OperationBridgeListener {
    /// Binds the operation listener exactly once and starts its sole accept
    /// loop. The private bearer is minted by this owner, not by a profile.
    pub(crate) fn bind() -> Result<Arc<Self>, RuntimeFailure> {
        Self::bind_with_timing(PRODUCTION_TIMING)
    }

    fn bind_with_timing(timing: Timing) -> Result<Arc<Self>, RuntimeFailure> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|_| {
            failure(
                "swallowtail.operation_bridge.bind_failed",
                "Operation bridge could not bind a loopback listener",
            )
        })?;
        listener.set_nonblocking(false).map_err(|_| {
            failure(
                "swallowtail.operation_bridge.bind_failed",
                "Operation bridge could not configure its listener",
            )
        })?;
        let listener_addr = listener.local_addr().map_err(|_| {
            failure(
                "swallowtail.operation_bridge.bind_failed",
                "Operation bridge could not inspect its listener",
            )
        })?;
        let owner = Arc::new(Self {
            listener_addr,
            bearer: super::secret::generate_operation_secret()?,
            listener: Mutex::new(Some(listener)),
            timing,
            routes: Mutex::new(BTreeMap::new()),
            closed: AtomicBool::new(false),
            accept_thread: Mutex::new(None),
            connections: Mutex::new(Vec::new()),
            next_connection_id: AtomicU64::new(1),
            next_route_id: AtomicU64::new(1),
        });
        let accept_owner = Arc::clone(&owner);
        let thread = thread::Builder::new()
            .name("swallowtail-operation-bridge".to_owned())
            .spawn(move || accept_owner.accept_loop())
            .map_err(|_| {
                failure(
                    "swallowtail.operation_bridge.spawn_failed",
                    "Operation bridge could not start its listener",
                )
            })?;
        *owner.accept_thread.lock_unpoisoned() = Some(thread);
        Ok(owner)
    }

    pub(crate) fn endpoint(&self) -> SocketAddr {
        self.listener_addr
    }

    pub(crate) fn bearer(&self) -> Zeroizing<String> {
        self.bearer.clone()
    }

    /// Registers one closed-profile namespace/path against this operation.
    pub(crate) fn register(
        self: &Arc<Self>,
        namespace: &'static str,
        generation: u64,
        spec: OperationBridgeRouteSpec,
    ) -> Result<OperationBridgeRoute, RuntimeFailure> {
        let mut routes = self.routes.lock_unpoisoned();
        if self.closed.load(Ordering::Acquire) || routes.contains_key(spec.path) {
            return Err(failure(
                "swallowtail.operation_bridge.route_unavailable",
                "Operation bridge route is unavailable",
            ));
        }
        let id = self.next_route_id.fetch_add(1, Ordering::Relaxed);
        routes.insert(
            spec.path.to_owned(),
            Route {
                id,
                namespace,
                generation,
                transport_generation: spec.transport_generation,
                server_name: spec.server_name,
                handler: spec.handler,
            },
        );
        Ok(OperationBridgeRoute {
            owner: Arc::clone(self),
            path: spec.path.to_owned(),
            id,
        })
    }

    /// Closes the one accept loop and joins every connection accepted by it.
    pub(crate) fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        // Wake every accepted connection's blocking read so the joins below
        // wait for work, not for a timeout. Read-only shutdown keeps the
        // write side of each socket open, so a handler already in flight
        // still writes its response before its loop exits. The idle poll and
        // the write timeout remain the backstop for a peer that resists
        // shutdown, and for a stream whose clone could not be taken.
        for connection in self.connections.lock_unpoisoned().iter() {
            shutdown_wake(&connection.wake);
        }
        wake_accept(self.listener_addr);
        if let Some(thread) = self.accept_thread.lock_unpoisoned().take() {
            let _ = thread.join();
        }
        let _ = self.listener.lock_unpoisoned().take();
        let connections = std::mem::take(&mut *self.connections.lock_unpoisoned());
        for connection in connections {
            shutdown_wake(&connection.wake);
            let _ = connection.thread.join();
        }
    }

    /// Returns how many accepted connections the listener still tracks.
    #[cfg(test)]
    fn tracked_connection_count(&self) -> usize {
        self.connections.lock_unpoisoned().len()
    }

    fn accept_loop(self: Arc<Self>) {
        loop {
            if self.closed.load(Ordering::Acquire) {
                break;
            }
            let accepted = {
                let listener = self.listener.lock_unpoisoned();
                let Some(listener) = listener.as_ref() else {
                    break;
                };
                listener.accept()
            };
            match accepted {
                Ok((stream, _)) => {
                    // Registration, the closed re-check, and the spawn share
                    // one lock section so a concurrent close either sees this
                    // connection in the registry or observes `closed` before
                    // spawning; a spawned connection is always joined.
                    let mut connections = self.connections.lock_unpoisoned();
                    if self.closed.load(Ordering::Acquire) {
                        drop(stream);
                        break;
                    }
                    // Join connections whose threads have already finished, so
                    // their descriptors and handles do not accumulate. Joining
                    // a finished thread never waits on a live connection.
                    let (finished, live): (Vec<_>, Vec<_>) = std::mem::take(&mut *connections)
                        .into_iter()
                        .partition(|connection| connection.thread.is_finished());
                    *connections = live;
                    for connection in finished {
                        let _ = connection.thread.join();
                    }
                    // Refuse before spawning: the bound is on threads, and a
                    // refused peer has not authenticated, so it gets no reply.
                    if connections.len() >= self.timing.max_connections {
                        drop(stream);
                        continue;
                    }
                    let connection_owner = Arc::clone(&self);
                    let connection_id = self.next_connection_id.fetch_add(1, Ordering::Relaxed);
                    let wake = Arc::new(Mutex::new(stream.try_clone().ok()));
                    let thread_wake = Arc::clone(&wake);
                    let bound = Arc::new(AtomicU64::new(0));
                    let thread_bound = Arc::clone(&bound);
                    if let Ok(thread) = thread::Builder::new()
                        .name("swallowtail-operation-bridge-conn".to_owned())
                        .spawn(move || {
                            connection_owner.connection_loop(stream, connection_id, thread_bound);
                            // Release the wake clone's descriptor with the
                            // connection. The join handle stays with the listener.
                            thread_wake.lock_unpoisoned().take();
                        })
                    {
                        connections.push(AcceptedConnection {
                            thread,
                            wake,
                            bound,
                        });
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    }

    fn connection_loop(&self, mut stream: TcpStream, connection_id: u64, bound: Arc<AtomicU64>) {
        if configure_stream(&stream, self.timing).is_err() {
            return;
        }
        // A connection whose first byte does not arrive within the IO timeout of
        // accept closes silently. Once one frame passes the bearer check, the
        // idle wait is bound to that frame's route registration, not its path.
        let unauthenticated_deadline = Instant::now() + self.timing.io;
        let mut authenticated: Option<(String, u64)> = None;
        let mut pending = Vec::new();
        loop {
            let waiting_on = authenticated
                .as_ref()
                .map(|(path, route_id)| (path.as_str(), *route_id));
            if !self.await_frame_start(&stream, &pending, waiting_on, unauthenticated_deadline) {
                break;
            }
            let deadline = Instant::now() + self.timing.frame;
            let head = match read_request_head(&mut stream, &mut pending, self.timing, deadline) {
                Ok(head) => head,
                Err(reject) => {
                    let _ = write_response(&mut stream, reject.response());
                    break;
                }
            };
            // Bearer admission precedes route lookup. The default bound and
            // framing errors apply even when there is no authenticated route.
            let bearer_valid = constant_time_eq(
                self.bearer.as_bytes(),
                head.bearer.as_deref().map_or("", String::as_str).as_bytes(),
            );
            let route = if bearer_valid {
                self.admit_route(&head, &bound)
            } else {
                None
            };
            let body_limit = route
                .as_ref()
                .map_or(WATCHER_BRIDGE_MAX_BODY_BYTES, |route| route.body_limit);
            let body = match read_request_body(
                &mut stream,
                &mut pending,
                self.timing,
                deadline,
                head.content_length,
                body_limit,
            ) {
                Ok(body) => body,
                Err(reject) => {
                    let _ = write_response(&mut stream, reject.response());
                    break;
                }
            };
            if !bearer_valid {
                let _ = write_response(
                    &mut stream,
                    OperationBridgeResponse::close(
                        401,
                        "Unauthorized",
                        json_error("Operation bridge request was not authenticated"),
                    ),
                );
                let _ = stream.shutdown(Shutdown::Write);
                break;
            }
            // A partial body can outlive its registration. Recheck before
            // dispatch, including when a new route has taken the same path.
            let live = route.and_then(|admission| {
                let routes = self.routes.lock_unpoisoned();
                let route = routes.get(&head.path)?;
                (route.id == admission.id && !self.closed.load(Ordering::Acquire))
                    .then(|| (admission, Arc::clone(&route.handler)))
            });
            let Some((admission, handler)) = live else {
                let _ = write_response(
                    &mut stream,
                    OperationBridgeResponse::close(
                        404,
                        "Not Found",
                        json_error("Operation bridge route was not found"),
                    ),
                );
                break;
            };
            if authenticated.is_none() {
                authenticated = Some((head.path, admission.id));
            }
            if !admission.identity_current {
                let _ = write_response(
                    &mut stream,
                    OperationBridgeResponse::keep_alive(
                        409,
                        "Conflict",
                        json_error("Operation bridge generation or lease was not current"),
                    ),
                );
                continue;
            }
            let response = handler(OperationBridgeFrame {
                connection_id,
                body,
            });
            let keep_alive = response.connection == "keep-alive";
            if write_response(&mut stream, response).is_err() || !keep_alive {
                let _ = stream.shutdown(Shutdown::Write);
                break;
            }
        }
    }

    /// Called only after bearer validation. Bind under the route lock so
    /// revocation can wake even the first request while its body is in flight.
    fn admit_route(&self, head: &HttpRequestHead, bound: &AtomicU64) -> Option<RouteAdmission> {
        let routes = self.routes.lock_unpoisoned();
        let route = routes.get(&head.path)?;
        let bound_id = bound.load(Ordering::SeqCst);
        if self.closed.load(Ordering::Acquire) || (bound_id != 0 && bound_id != route.id) {
            return None;
        }
        bound.store(route.id, Ordering::SeqCst);
        let identity_current = route.transport_generation.is_none_or(|expected| {
            head.transport_generation == Some(expected)
                && head.lease_generation == Some(route.generation)
                && head.server_name.as_deref() == route.server_name
        });
        let body_limit = if route.namespace == REGISTERED_TOOL_NAMESPACE
            && route.transport_generation.is_some()
            && identity_current
        {
            REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES
        } else {
            WATCHER_BRIDGE_MAX_BODY_BYTES
        };
        Some(RouteAdmission {
            id: route.id,
            identity_current,
            body_limit,
        })
    }

    /// Waits until the next frame's first byte is available, without
    /// consuming it. Returns `false` when the connection should end silently.
    ///
    /// Before authentication the wait is bounded by `unauthenticated_deadline`.
    /// After authentication there is no transport timeout: the wait ends on the
    /// next frame, peer end-of-stream, route revocation, or listener close. The
    /// route and close checks run every `idle_poll`, so an idle reader wakes
    /// promptly even if no shutdown wake reached it.
    fn await_frame_start(
        &self,
        stream: &TcpStream,
        pending: &[u8],
        authenticated: Option<(&str, u64)>,
        unauthenticated_deadline: Instant,
    ) -> bool {
        loop {
            if self.closed.load(Ordering::Acquire) {
                return false;
            }
            let wait = match authenticated {
                Some((path, route_id)) => {
                    // Revoked, or replaced by another registration at the same path.
                    let current = self
                        .routes
                        .lock_unpoisoned()
                        .get(path)
                        .map(|route| route.id);
                    if current != Some(route_id) {
                        return false;
                    }
                    self.timing.idle_poll
                }
                None => {
                    let remaining =
                        unauthenticated_deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return false;
                    }
                    remaining
                }
            };
            if !pending.is_empty() {
                return true;
            }
            if stream.set_read_timeout(Some(wait)).is_err() {
                return false;
            }
            match stream.peek(&mut [0_u8; 1]) {
                Ok(0) => return false,
                Ok(_) => return true,
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) => {}
                Err(_) => return false,
            }
        }
    }
}

impl Drop for OperationBridgeListener {
    fn drop(&mut self) {
        self.close();
    }
}

struct HttpRequestHead {
    path: String,
    bearer: Option<Zeroizing<String>>,
    content_length: usize,
    lease_generation: Option<u64>,
    transport_generation: Option<u64>,
    server_name: Option<String>,
}

#[derive(Clone, Copy)]
enum HttpReject {
    Malformed,
    Oversized,
    Method,
}

impl HttpReject {
    fn response(self) -> OperationBridgeResponse {
        let (status, reason, message) = match self {
            Self::Malformed => (400, "Bad Request", "Malformed operation bridge request"),
            Self::Oversized => (
                413,
                "Payload Too Large",
                "Operation bridge request exceeded its bound",
            ),
            Self::Method => (
                405,
                "Method Not Allowed",
                "Operation bridge only accepts POST",
            ),
        };
        OperationBridgeResponse::close(status, reason, json_error(message))
    }
}

/// Reads one chunk of the frame that has begun. Progress waits at most `io`,
/// and the whole frame must finish by `deadline`.
fn read_within(
    stream: &mut TcpStream,
    chunk: &mut [u8],
    timing: Timing,
    deadline: Instant,
) -> Result<usize, HttpReject> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(HttpReject::Malformed);
    }
    stream
        .set_read_timeout(Some(remaining.min(timing.io)))
        .map_err(|_| HttpReject::Malformed)?;
    stream.read(chunk).map_err(|_| HttpReject::Malformed)
}

fn read_request_head(
    stream: &mut TcpStream,
    pending: &mut Vec<u8>,
    timing: Timing,
    deadline: Instant,
) -> Result<HttpRequestHead, HttpReject> {
    let mut buffer = std::mem::take(pending);
    let mut chunk = [0_u8; 512];
    let header_end = loop {
        if let Some(index) = find_subslice(&buffer, HEADER_TERMINATOR) {
            if index > swallowtail_runtime::WATCHER_BRIDGE_MAX_HEADER_BYTES {
                return Err(HttpReject::Oversized);
            }
            break index;
        }
        if buffer.len() > swallowtail_runtime::WATCHER_BRIDGE_MAX_HEADER_BYTES {
            return Err(HttpReject::Oversized);
        }
        let read = read_within(stream, &mut chunk, timing, deadline)?;
        if read == 0 {
            return Err(HttpReject::Malformed);
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    let header_text =
        std::str::from_utf8(&buffer[..header_end]).map_err(|_| HttpReject::Malformed)?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().ok_or(HttpReject::Malformed)?;
    let mut parts = request_line.split(' ');
    let method = parts.next().ok_or(HttpReject::Malformed)?;
    let path = parts.next().ok_or(HttpReject::Malformed)?.to_owned();
    let version = parts.next().ok_or(HttpReject::Malformed)?;
    if parts.next().is_some() {
        return Err(HttpReject::Malformed);
    }
    if method != "POST" {
        return Err(HttpReject::Method);
    }
    if version != "HTTP/1.0" && version != "HTTP/1.1" {
        return Err(HttpReject::Malformed);
    }
    let mut bearer = None;
    let mut content_type = None;
    let mut content_length = None;
    let mut lease_generation = None;
    let mut transport_generation = None;
    let mut server_name = None;
    let mut header_count = 0_usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        header_count += 1;
        if header_count > swallowtail_runtime::WATCHER_BRIDGE_MAX_HEADER_COUNT {
            return Err(HttpReject::Oversized);
        }
        let (name, value) = line.split_once(':').ok_or(HttpReject::Malformed)?;
        let name = name.trim();
        let value = value.trim();
        if name.eq_ignore_ascii_case("authorization") {
            if bearer.is_some() {
                return Err(HttpReject::Malformed);
            }
            bearer = Some(parse_bearer(value)?);
        } else if name.eq_ignore_ascii_case("content-type") {
            if content_type.is_some() {
                return Err(HttpReject::Malformed);
            }
            content_type = Some(value.to_ascii_lowercase());
        } else if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(HttpReject::Malformed);
            }
            content_length = Some(value.parse::<usize>().map_err(|_| HttpReject::Malformed)?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(HttpReject::Malformed);
        } else if name.eq_ignore_ascii_case("x-swallowtail-lease-generation") {
            if lease_generation.is_some() {
                return Err(HttpReject::Malformed);
            }
            lease_generation = Some(value.parse::<u64>().map_err(|_| HttpReject::Malformed)?);
        } else if name.eq_ignore_ascii_case("x-swallowtail-transport-generation") {
            if transport_generation.is_some() {
                return Err(HttpReject::Malformed);
            }
            transport_generation = Some(value.parse::<u64>().map_err(|_| HttpReject::Malformed)?);
        } else if name.eq_ignore_ascii_case("x-swallowtail-server-name") {
            if server_name.is_some() {
                return Err(HttpReject::Malformed);
            }
            server_name = Some(value.to_owned());
        }
    }
    let content_type = content_type.ok_or(HttpReject::Malformed)?;
    if content_type != "application/json" && content_type != "application/json; charset=utf-8" {
        return Err(HttpReject::Malformed);
    }
    let content_length = content_length.ok_or(HttpReject::Malformed)?;
    *pending = buffer.split_off(header_end + HEADER_TERMINATOR.len());
    Ok(HttpRequestHead {
        path,
        bearer,
        content_length,
        lease_generation,
        transport_generation,
        server_name,
    })
}

fn read_request_body(
    stream: &mut TcpStream,
    pending: &mut Vec<u8>,
    timing: Timing,
    deadline: Instant,
    content_length: usize,
    body_limit: usize,
) -> Result<Vec<u8>, HttpReject> {
    let mut body = std::mem::take(pending);
    let mut chunk = [0_u8; 512];
    if content_length > body_limit {
        // Drain a bounded prefix so near-limit senders can receive the 413
        // before close. Never buffer the discarded bytes.
        let drain_to = content_length.min(body_limit + 4096);
        let mut remaining = drain_to.saturating_sub(body.len());
        while remaining > 0 {
            let chunk_len = remaining.min(chunk.len());
            let read = read_within(stream, &mut chunk[..chunk_len], timing, deadline)?;
            if read == 0 {
                break;
            }
            remaining -= read;
        }
        return Err(HttpReject::Oversized);
    }
    while body.len() < content_length {
        let read = read_within(stream, &mut chunk, timing, deadline)?;
        if read == 0 {
            return Err(HttpReject::Malformed);
        }
        body.extend_from_slice(&chunk[..read]);
    }
    if body.len() > content_length {
        *pending = body.split_off(content_length);
    }
    Ok(body)
}

fn configure_stream(stream: &TcpStream, timing: Timing) -> Result<(), RuntimeFailure> {
    stream.set_nodelay(true).map_err(|_| transport_failure())?;
    stream
        .set_write_timeout(Some(timing.io))
        .map_err(|_| transport_failure())?;
    Ok(())
}

fn write_response(
    stream: &mut TcpStream,
    response: OperationBridgeResponse,
) -> Result<(), RuntimeFailure> {
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n",
        response.status,
        response.reason,
        response.body.len(),
        response.connection,
    );
    stream
        .write_all(header.as_bytes())
        .map_err(|_| transport_failure())?;
    stream
        .write_all(&response.body)
        .map_err(|_| transport_failure())?;
    stream.flush().map_err(|_| transport_failure())
}

fn parse_bearer(value: &str) -> Result<Zeroizing<String>, HttpReject> {
    let secret = value.strip_prefix("Bearer ").ok_or(HttpReject::Malformed)?;
    if secret.is_empty() || secret.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return Err(HttpReject::Malformed);
    }
    Ok(Zeroizing::new(secret.to_owned()))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0_u8, |acc, (left, right)| acc | (left ^ right))
            == 0
}

fn json_error(message: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": null,
        "error": { "code": -32600, "message": message },
    }))
    .unwrap_or_default()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn wake_accept(addr: SocketAddr) {
    let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(100));
}

fn transport_failure() -> RuntimeFailure {
    failure(
        "swallowtail.operation_bridge.transport_failed",
        "Operation bridge transport failed",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const PATH: &str = "/courier";
    const TIMING: Timing = Timing {
        io: Duration::from_millis(200),
        frame: Duration::from_millis(600),
        idle_poll: Duration::from_millis(20),
        max_connections: MAX_CONNECTIONS,
    };

    struct Fixture {
        listener: Arc<OperationBridgeListener>,
        route: Option<OperationBridgeRoute>,
        handled: Arc<AtomicUsize>,
    }

    fn fixture() -> Fixture {
        fixture_with(TIMING)
    }

    fn fixture_with(timing: Timing) -> Fixture {
        let listener = OperationBridgeListener::bind_with_timing(timing).expect("listener binds");
        let handled = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&handled);
        let route = listener
            .register(
                namespace_registered_tool(),
                1,
                OperationBridgeRouteSpec {
                    path: PATH,
                    transport_generation: Some(1),
                    server_name: Some("fixture-courier"),
                    handler: Arc::new(move |_frame| {
                        counter.fetch_add(1, Ordering::SeqCst);
                        OperationBridgeResponse::keep_alive(200, "OK", b"{}".to_vec())
                    }),
                },
            )
            .expect("route registers");
        Fixture {
            listener,
            route: Some(route),
            handled,
        }
    }

    fn connect(listener: &OperationBridgeListener) -> TcpStream {
        TcpStream::connect(listener.endpoint()).expect("loopback connect")
    }

    fn frame(bearer: &str, body: &[u8]) -> Vec<u8> {
        let mut bytes = format!(
            "POST {PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nX-Swallowtail-Lease-Generation: 1\r\nX-Swallowtail-Transport-Generation: 1\r\nX-Swallowtail-Server-Name: fixture-courier\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        bytes.extend_from_slice(body);
        bytes
    }

    /// Reads one response. `None` means the peer closed without a response.
    fn read_status(stream: &mut TcpStream) -> Option<u16> {
        stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        let mut header = Vec::new();
        let mut byte = [0_u8; 1];
        loop {
            if stream.read(&mut byte).ok()? == 0 {
                return None;
            }
            header.push(byte[0]);
            if header.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let text = String::from_utf8(header).ok()?;
        let status = text.split_whitespace().nth(1)?.parse().ok()?;
        let length: usize = text
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .and_then(|value| value.trim().parse().ok())?;
        let mut body = vec![0_u8; length];
        stream.read_exact(&mut body).ok()?;
        Some(status)
    }

    #[test]
    fn authenticated_connection_waits_past_the_io_timeout_for_its_next_frame() {
        let fixture = fixture();
        let bearer = fixture.listener.bearer();
        let mut stream = connect(&fixture.listener);
        stream
            .write_all(&frame(&bearer, b"{}"))
            .expect("first frame");
        assert_eq!(read_status(&mut stream), Some(200));
        // Idle for four IO timeouts with no frame in flight.
        thread::sleep(TIMING.io * 4);
        stream
            .write_all(&frame(&bearer, b"{}"))
            .expect("second frame");
        assert_eq!(read_status(&mut stream), Some(200));
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn an_unauthenticated_connection_must_send_its_first_frame_within_the_io_timeout() {
        let fixture = fixture();
        let bearer = fixture.listener.bearer();
        let mut stream = connect(&fixture.listener);
        thread::sleep(TIMING.io * 4);
        // The write may land in the socket buffer or fail after the server
        // closed; either way no response may come back.
        let _ = stream.write_all(&frame(&bearer, b"{}"));
        assert_eq!(read_status(&mut stream), None);
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_wrong_bearer_gets_401_and_closes_the_connection() {
        let fixture = fixture();
        let mut stream = connect(&fixture.listener);
        stream
            .write_all(&frame("not-the-bearer", b"{}"))
            .expect("wrong-bearer frame");
        assert_eq!(read_status(&mut stream), Some(401));
        // The server closes the connection immediately after 401, so even a
        // subsequent valid bearer on the same socket gets no response.
        let bearer = fixture.listener.bearer();
        let _ = stream.write_all(&frame(&bearer, b"{}"));
        assert_eq!(read_status(&mut stream), None);
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_wrong_bearer_on_an_unknown_path_gets_401_not_a_route_oracle() {
        let fixture = fixture();
        let mut stream = connect(&fixture.listener);
        let request = frame("not-the-bearer", b"{}");
        let request =
            String::from_utf8(request)
                .expect("utf8 frame")
                .replacen(PATH, "/no-such-route", 1);
        stream.write_all(request.as_bytes()).expect("unknown path");
        assert_eq!(read_status(&mut stream), Some(401));
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn an_authenticated_request_to_an_unknown_path_still_gets_404() {
        let fixture = fixture();
        let bearer = fixture.listener.bearer();
        let mut stream = connect(&fixture.listener);
        let request = String::from_utf8(frame(&bearer, b"{}"))
            .expect("utf8 frame")
            .replacen(PATH, "/no-such-route", 1);
        stream.write_all(request.as_bytes()).expect("unknown path");
        assert_eq!(read_status(&mut stream), Some(404));
    }

    #[test]
    fn wrong_bearers_and_unknown_paths_keep_the_smaller_oversize_drain() {
        let fixture = fixture();
        let bearer = fixture.listener.bearer();
        let body = vec![b'x'; WATCHER_BRIDGE_MAX_BODY_BYTES + 4096];
        for (authority, path) in [
            ("wrong-bearer", PATH),
            ("wrong-bearer", "/no-such-route"),
            (bearer.as_str(), "/no-such-route"),
        ] {
            let request = String::from_utf8(frame(authority, &body))
                .expect("utf8 frame")
                .replacen(PATH, path, 1)
                .replacen(
                    &format!("Content-Length: {}", body.len()),
                    &format!("Content-Length: {REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES}"),
                    1,
                );
            let mut stream = connect(&fixture.listener);
            stream
                .write_all(request.as_bytes())
                .expect("oversize prefix");
            // The peer leaves the remainder unsent. The server still reaches
            // 413 without waiting for more body bytes or revealing the route.
            assert_eq!(read_status(&mut stream), Some(413));
            assert_eq!(read_status(&mut stream), None);
        }
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn connections_past_the_bound_are_closed_without_a_thread() {
        let fixture = fixture_with(Timing {
            max_connections: 2,
            ..TIMING
        });
        let bearer = fixture.listener.bearer();
        // Hold two connections open by authenticating and idling.
        let mut held = Vec::new();
        for _ in 0..2 {
            let mut stream = connect(&fixture.listener);
            stream
                .write_all(&frame(&bearer, b"{}"))
                .expect("held frame");
            assert_eq!(read_status(&mut stream), Some(200));
            held.push(stream);
        }
        // A third is closed with no response, even with a valid frame.
        let mut refused = connect(&fixture.listener);
        let _ = refused.write_all(&frame(&bearer, b"{}"));
        assert_eq!(read_status(&mut refused), None);
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 2);
        assert_eq!(fixture.listener.tracked_connection_count(), 2);
        // Closing one frees a slot for a fresh connection.
        drop(held.pop());
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let mut fresh = connect(&fixture.listener);
            let _ = fresh.write_all(&frame(&bearer, b"{}"));
            if read_status(&mut fresh) == Some(200) {
                break;
            }
            assert!(Instant::now() < deadline, "slot was never freed");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn duplicate_sensitive_headers_are_rejected_with_400() {
        let fixture = fixture();
        let bearer = fixture.listener.bearer();
        let bearer = bearer.as_str();
        let cases = [
            format!(
                "POST {PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            format!(
                "POST {PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            format!(
                "POST {PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
        ];
        for request in cases {
            let mut stream = connect(&fixture.listener);
            stream
                .write_all(request.as_bytes())
                .expect("duplicate header request");
            assert_eq!(read_status(&mut stream), Some(400));
            assert_eq!(read_status(&mut stream), None);
        }
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn pipelined_requests_on_one_connection_are_not_discarded() {
        let fixture = fixture();
        let bearer = fixture.listener.bearer();
        let mut batch = Vec::new();
        for _ in 0..3 {
            batch.extend_from_slice(&frame(&bearer, b"{}"));
        }
        let mut stream = connect(&fixture.listener);
        stream.write_all(&batch).expect("pipelined batch");
        for _ in 0..3 {
            assert_eq!(read_status(&mut stream), Some(200));
        }
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_partial_header_that_stalls_is_closed_by_the_io_timeout() {
        let fixture = fixture();
        let mut stream = connect(&fixture.listener);
        stream
            .write_all(format!("POST {PATH} HTTP/1.1\r\nContent-Length: 2\r\n").as_bytes())
            .expect("partial header");
        assert_eq!(read_status(&mut stream), Some(400));
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_trickling_frame_is_closed_by_the_whole_frame_budget() {
        let fixture = fixture();
        let mut stream = connect(&fixture.listener);
        // Each byte arrives inside the progress timeout, so only the whole-frame
        // budget can end this peer.
        let started = Instant::now();
        let mut write_failed = false;
        for byte in b"POST /courier HTTP/1.1\r\nContent-Length: 2\r\n"
            .iter()
            .cycle()
        {
            if stream.write_all(&[*byte]).is_err() {
                write_failed = true;
                break;
            }
            thread::sleep(TIMING.io / 2);
            if started.elapsed() > Duration::from_secs(3) {
                break;
            }
        }
        assert!(write_failed, "frame budget never closed the trickling peer");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn revoking_the_route_wakes_an_idle_authenticated_connection() {
        let mut fixture = fixture();
        let bearer = fixture.listener.bearer();
        let mut stream = connect(&fixture.listener);
        stream
            .write_all(&frame(&bearer, b"{}"))
            .expect("first frame");
        assert_eq!(read_status(&mut stream), Some(200));
        let started = Instant::now();
        drop(fixture.route.take());
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("bounded test read");
        let mut sink = Vec::new();
        stream
            .read_to_end(&mut sink)
            .expect("server closes the idle connection");
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 1);
        // The reader ended on its own, but its thread is still owned by the
        // listener until close joins it.
        fixture.listener.close();
        assert_eq!(
            Arc::strong_count(&fixture.listener),
            1,
            "close joined the connection thread"
        );
    }

    #[test]
    fn revocation_wakes_the_first_registered_body_read_without_dispatch() {
        let mut fixture = fixture_with(Timing {
            io: Duration::from_secs(10),
            frame: Duration::from_secs(10),
            ..TIMING
        });
        let bearer = fixture.listener.bearer();
        let request = frame(&bearer, &vec![b'x'; REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES]);
        let header_end = find_subslice(&request, HEADER_TERMINATOR).expect("request header")
            + HEADER_TERMINATOR.len();
        let mut stream = connect(&fixture.listener);
        stream
            .write_all(&request[..header_end + 1])
            .expect("partial body");

        // Revocation must see the first frame's binding while its body is
        // incomplete. No frame handler can produce a signal at this stage.
        let deadline = Instant::now() + Duration::from_secs(3);
        while !fixture
            .listener
            .connections
            .lock_unpoisoned()
            .iter()
            .any(|connection| connection.bound.load(Ordering::SeqCst) != 0)
        {
            assert!(Instant::now() < deadline, "header never admitted");
            thread::sleep(Duration::from_millis(5));
        }
        drop(fixture.route.take());
        assert_eq!(read_status(&mut stream), Some(400));
        assert_eq!(read_status(&mut stream), None);
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_replacement_at_the_same_path_ends_the_idle_connection_that_authenticated_on_the_old_route()
    {
        let mut fixture = fixture();
        let bearer = fixture.listener.bearer();
        let mut stream = connect(&fixture.listener);
        stream
            .write_all(&frame(&bearer, b"{}"))
            .expect("first frame");
        assert_eq!(read_status(&mut stream), Some(200));
        // Revoke the first registration, then register a replacement at the same
        // path while the connection sits idle on the old one.
        drop(fixture.route.take());
        let replacement_calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&replacement_calls);
        let replacement = fixture
            .listener
            .register(
                namespace_registered_tool(),
                2,
                OperationBridgeRouteSpec {
                    path: PATH,
                    transport_generation: None,
                    server_name: None,
                    handler: Arc::new(move |_frame| {
                        counter.fetch_add(1, Ordering::SeqCst);
                        OperationBridgeResponse::keep_alive(200, "OK", b"{}".to_vec())
                    }),
                },
            )
            .expect("replacement registers at the same path");
        // The old connection ends without any frame from the peer. A bounded read
        // returns end-of-stream, or fails if the connection survived.
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("bounded test read");
        let mut sink = Vec::new();
        stream
            .read_to_end(&mut sink)
            .expect("the replaced connection closes");
        assert!(sink.is_empty(), "no response for the replaced connection");
        assert_eq!(fixture.handled.load(Ordering::SeqCst), 1);
        assert_eq!(replacement_calls.load(Ordering::SeqCst), 0);
        // The replacement serves a fresh connection.
        let mut fresh = connect(&fixture.listener);
        fresh
            .write_all(&frame(&bearer, b"{}"))
            .expect("fresh frame");
        assert_eq!(read_status(&mut fresh), Some(200));
        assert_eq!(replacement_calls.load(Ordering::SeqCst), 1);
        drop(replacement);
    }

    #[test]
    fn close_joins_an_idle_authenticated_connection_without_a_timeout() {
        let mut fixture = fixture();
        let bearer = fixture.listener.bearer();
        let mut stream = connect(&fixture.listener);
        stream
            .write_all(&frame(&bearer, b"{}"))
            .expect("first frame");
        assert_eq!(read_status(&mut stream), Some(200));
        drop(fixture.route.take());
        let started = Instant::now();
        fixture.listener.close();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(read_status(&mut stream), None);
        // Every thread that held the listener has exited and been joined, so
        // only this handle remains.
        assert_eq!(
            Arc::strong_count(&fixture.listener),
            1,
            "close joined every thread"
        );
        assert_eq!(fixture.listener.tracked_connection_count(), 0);
    }

    #[test]
    fn finished_connections_are_joined_as_later_connections_arrive() {
        let fixture = fixture();
        // Peers that connect and leave end their connection threads at once.
        for _ in 0..3 {
            drop(connect(&fixture.listener));
        }
        thread::sleep(TIMING.io);
        let bearer = fixture.listener.bearer();
        let mut live = connect(&fixture.listener);
        live.write_all(&frame(&bearer, b"{}")).expect("live frame");
        assert_eq!(read_status(&mut live), Some(200));
        // The finished entries were joined when the live connection was accepted,
        // so only the live entry remains tracked.
        assert!(
            fixture.listener.tracked_connection_count() <= 2,
            "finished connections were not joined: {}",
            fixture.listener.tracked_connection_count()
        );
    }
}
