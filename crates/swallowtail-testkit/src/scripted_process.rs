//! Scriptable in-memory process handle and process service for adapter tests.
//!
//! Built on [`OneShotSignal`] so adapters can drive deterministic stdout/stderr
//! framing, stdin reactions, stop escalation, and hung or late exits without
//! spawning OS processes or duplicating `ProcessHandle` stubs.

use std::collections::VecDeque;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::{
    BoxFuture, OneShotSignal, ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk,
    ProcessOutputStream, ProcessRequest, ProcessService, RuntimeFailure, ScopeId,
};

type StdinHandler =
    Arc<dyn Fn(&[u8], &ScriptedProcess) -> Result<(), RuntimeFailure> + Send + Sync>;
type ProcessFactory =
    Arc<dyn Fn(ScopeId, ProcessRequest) -> Result<ScriptedProcess, RuntimeFailure> + Send + Sync>;

/// Outcome behavior for a single scripted [`ProcessHandle`] operation.
#[derive(Clone, Debug)]
pub enum ScriptedOutcome<T> {
    /// Resolves immediately with the supplied result.
    Ready(Result<T, RuntimeFailure>),
    /// Never resolves unless replaced or cancelled.
    Pending,
}

impl<T: Clone> ScriptedOutcome<T> {
    fn ready_ok(value: T) -> Self {
        Self::Ready(Ok(value))
    }
}

enum OutputEntry {
    Chunk(ProcessOutputChunk),
    Error(RuntimeFailure),
}

enum ScriptedWait {
    Pending,
    Configured(Result<ProcessExit, RuntimeFailure>),
    Published(Result<ProcessExit, RuntimeFailure>),
}

struct ScriptedProcessState {
    outputs: VecDeque<OutputEntry>,
    output_closed: bool,
    close_output_on_stop: bool,
    output_wakers: Vec<Waker>,
    written_stdin: Vec<Vec<u8>>,
    stdin_closed: bool,
    write_stdin_outcome: ScriptedOutcome<()>,
    stdin_handler: Option<StdinHandler>,
    close_stdin_outcome: ScriptedOutcome<()>,
    request_stop_outcome: ScriptedOutcome<()>,
    force_stop_outcome: ScriptedOutcome<()>,
    exit_on_request_stop: Option<ProcessExit>,
    exit_on_force_stop: Option<ProcessExit>,
    wait: ScriptedWait,
    wait_wakers: Vec<Waker>,
    read_output_calls: usize,
    request_stop_calls: usize,
    force_stop_calls: usize,
    wait_calls: usize,
    write_stdin_signal: Arc<OneShotSignal>,
    request_stop_signal: Arc<OneShotSignal>,
    force_stop_signal: Arc<OneShotSignal>,
}

impl Default for ScriptedProcessState {
    fn default() -> Self {
        Self {
            outputs: VecDeque::new(),
            output_closed: true,
            close_output_on_stop: false,
            output_wakers: Vec::new(),
            written_stdin: Vec::new(),
            stdin_closed: false,
            write_stdin_outcome: ScriptedOutcome::ready_ok(()),
            stdin_handler: None,
            close_stdin_outcome: ScriptedOutcome::ready_ok(()),
            request_stop_outcome: ScriptedOutcome::ready_ok(()),
            force_stop_outcome: ScriptedOutcome::ready_ok(()),
            exit_on_request_stop: None,
            exit_on_force_stop: None,
            wait: ScriptedWait::Configured(Ok(ProcessExit::new(true, Some(0)))),
            wait_wakers: Vec::new(),
            read_output_calls: 0,
            request_stop_calls: 0,
            force_stop_calls: 0,
            wait_calls: 0,
            write_stdin_signal: OneShotSignal::new(),
            request_stop_signal: OneShotSignal::new(),
            force_stop_signal: OneShotSignal::new(),
        }
    }
}

impl ScriptedProcessState {
    fn configure_wait(&mut self, wait: ScriptedWait) {
        if !matches!(self.wait, ScriptedWait::Published(_)) {
            self.wait = wait;
        }
    }

    fn publish_wait(&mut self, result: Result<ProcessExit, RuntimeFailure>) -> Vec<Waker> {
        if matches!(self.wait, ScriptedWait::Published(_)) {
            return Vec::new();
        }
        self.wait = ScriptedWait::Published(result);
        std::mem::take(&mut self.wait_wakers)
    }
}

/// Deterministic, scriptable in-memory [`ProcessHandle`].
///
/// Cloning a `ScriptedProcess` shares the same underlying state, so a test can
/// keep a handle for inspecting stdin, pushing output, or completing exit while
/// passing a clone to an adapter or [`ScriptedProcessService`].
/// The first published wait result is shared by all clones and future waits.
#[derive(Clone)]
pub struct ScriptedProcess {
    state: Arc<Mutex<ScriptedProcessState>>,
}

impl Default for ScriptedProcess {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptedProcess {
    pub(crate) fn exit_observed(&self) -> bool {
        matches!(
            self.state
                .lock()
                .expect("scripted process lock poisoned")
                .wait,
            ScriptedWait::Configured(Ok(_)) | ScriptedWait::Published(Ok(_))
        )
    }

    /// Creates a process that returns immediate EOF on output and exits cleanly with status 0.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(ScriptedProcessState::default())),
        }
    }

    /// Appends one stdout chunk to the scripted output queue.
    #[must_use]
    pub fn with_stdout(self, bytes: impl Into<Vec<u8>>) -> Self {
        self.push_stdout(bytes);
        self
    }

    /// Appends stdout lines (each terminated with `\n`) to the scripted output queue.
    #[must_use]
    pub fn with_stdout_lines<I, S>(self, lines: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for line in lines {
            let mut bytes = line.as_ref().as_bytes().to_vec();
            if !bytes.ends_with(b"\n") {
                bytes.push(b'\n');
            }
            self.push_stdout(bytes);
        }
        self
    }

    /// Appends one stderr chunk to the scripted output queue.
    #[must_use]
    pub fn with_stderr(self, bytes: impl Into<Vec<u8>>) -> Self {
        self.push_stderr(bytes);
        self
    }

    /// Appends raw [`ProcessOutputChunk`] items to the scripted output queue.
    #[must_use]
    pub fn with_output_chunks(self, chunks: impl IntoIterator<Item = ProcessOutputChunk>) -> Self {
        for chunk in chunks {
            self.push_output(chunk);
        }
        self
    }

    /// Appends an error to the scripted output queue.
    #[must_use]
    pub fn with_output_error(self, error: RuntimeFailure) -> Self {
        self.push_output_error(error);
        self
    }

    /// Keeps [`ProcessHandle::read_output`] pending once queued chunks drain until
    /// [`Self::close_output`] or a configured stop closes it.
    #[must_use]
    pub fn with_open_output(self) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .output_closed = false;
        self
    }

    /// Closes open output with EOF when [`ProcessHandle::request_stop`] or
    /// [`ProcessHandle::force_stop`] is called.
    #[must_use]
    pub fn with_close_output_on_stop(self) -> Self {
        let mut state = self.state.lock().expect("scripted process lock poisoned");
        state.close_output_on_stop = true;
        drop(state);
        self
    }

    /// Makes [`ProcessHandle::write_stdin`] return `error`.
    #[must_use]
    pub fn with_write_stdin_error(self, error: RuntimeFailure) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .write_stdin_outcome = ScriptedOutcome::Ready(Err(error));
        self
    }

    /// Makes [`ProcessHandle::write_stdin`] stay pending.
    #[must_use]
    pub fn with_write_stdin_pending(self) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .write_stdin_outcome = ScriptedOutcome::Pending;
        self
    }

    /// Runs `handler` on each [`ProcessHandle::write_stdin`] call, allowing the
    /// test to push scripted stdout/stderr chunks or complete exit in response.
    #[must_use]
    pub fn with_on_write_stdin<F>(self, handler: F) -> Self
    where
        F: Fn(&[u8], &Self) -> Result<(), RuntimeFailure> + Send + Sync + 'static,
    {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .stdin_handler = Some(Arc::new(handler));
        self
    }

    /// Makes [`ProcessHandle::close_stdin`] return `error`.
    #[must_use]
    pub fn with_close_stdin_error(self, error: RuntimeFailure) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .close_stdin_outcome = ScriptedOutcome::Ready(Err(error));
        self
    }

    /// Makes [`ProcessHandle::close_stdin`] stay pending.
    #[must_use]
    pub fn with_close_stdin_pending(self) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .close_stdin_outcome = ScriptedOutcome::Pending;
        self
    }

    /// Makes [`ProcessHandle::request_stop`] return `error`.
    #[must_use]
    pub fn with_request_stop_error(self, error: RuntimeFailure) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .request_stop_outcome = ScriptedOutcome::Ready(Err(error));
        self
    }

    /// Makes [`ProcessHandle::request_stop`] stay pending.
    #[must_use]
    pub fn with_request_stop_pending(self) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .request_stop_outcome = ScriptedOutcome::Pending;
        self
    }

    /// Makes [`ProcessHandle::force_stop`] return `error`.
    #[must_use]
    pub fn with_force_stop_error(self, error: RuntimeFailure) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .force_stop_outcome = ScriptedOutcome::Ready(Err(error));
        self
    }

    /// Makes [`ProcessHandle::force_stop`] stay pending.
    #[must_use]
    pub fn with_force_stop_pending(self) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .force_stop_outcome = ScriptedOutcome::Pending;
        self
    }

    /// Configures the exit for the first [`ProcessHandle::wait`] poll.
    #[must_use]
    pub fn with_exit(self, exit: ProcessExit) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .configure_wait(ScriptedWait::Configured(Ok(exit)));
        self
    }

    /// Makes [`ProcessHandle::wait`] return `error`.
    #[must_use]
    pub fn with_wait_error(self, error: RuntimeFailure) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .configure_wait(ScriptedWait::Configured(Err(error)));
        self
    }

    /// Makes [`ProcessHandle::wait`] stay pending until [`Self::complete_wait`]
    /// or a configured stop resolves it.
    #[must_use]
    pub fn with_wait_pending(self) -> Self {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .configure_wait(ScriptedWait::Pending);
        self
    }

    /// Holds [`ProcessHandle::wait`] pending until [`ProcessHandle::request_stop`]
    /// is called, then resolves it with `exit`.
    #[must_use]
    pub fn with_exit_on_request_stop(self, exit: ProcessExit) -> Self {
        let mut state = self.state.lock().expect("scripted process lock poisoned");
        state.configure_wait(ScriptedWait::Pending);
        state.exit_on_request_stop = Some(exit);
        drop(state);
        self
    }

    /// Holds [`ProcessHandle::wait`] pending until [`ProcessHandle::force_stop`]
    /// is called, then resolves it with `exit`.
    #[must_use]
    pub fn with_exit_on_force_stop(self, exit: ProcessExit) -> Self {
        let mut state = self.state.lock().expect("scripted process lock poisoned");
        state.configure_wait(ScriptedWait::Pending);
        state.exit_on_force_stop = Some(exit);
        drop(state);
        self
    }

    /// Pushes a stdout chunk and wakes any pending [`ProcessHandle::read_output`].
    pub fn push_stdout(&self, bytes: impl Into<Vec<u8>>) {
        self.push_output(ProcessOutputChunk::new(
            ProcessOutputStream::Stdout,
            bytes.into(),
        ));
    }

    /// Pushes a stderr chunk and wakes any pending [`ProcessHandle::read_output`].
    pub fn push_stderr(&self, bytes: impl Into<Vec<u8>>) {
        self.push_output(ProcessOutputChunk::new(
            ProcessOutputStream::Stderr,
            bytes.into(),
        ));
    }

    /// Pushes one [`ProcessOutputChunk`] and wakes any pending output reader.
    pub fn push_output(&self, chunk: ProcessOutputChunk) {
        let wakers = {
            let mut state = self.state.lock().expect("scripted process lock poisoned");
            state.outputs.push_back(OutputEntry::Chunk(chunk));
            std::mem::take(&mut state.output_wakers)
        };
        wake_all(wakers);
    }

    /// Pushes one output error and wakes any pending output reader.
    pub fn push_output_error(&self, error: RuntimeFailure) {
        let wakers = {
            let mut state = self.state.lock().expect("scripted process lock poisoned");
            state.outputs.push_back(OutputEntry::Error(error));
            std::mem::take(&mut state.output_wakers)
        };
        wake_all(wakers);
    }

    /// Marks the output stream closed (EOF after queued entries) and wakes readers.
    pub fn close_output(&self) {
        let wakers = {
            let mut state = self.state.lock().expect("scripted process lock poisoned");
            state.output_closed = true;
            std::mem::take(&mut state.output_wakers)
        };
        wake_all(wakers);
    }

    /// Publishes `result` to pending and future waits if exit is still unsettled.
    pub fn complete_wait(&self, result: Result<ProcessExit, RuntimeFailure>) {
        let wakers = {
            self.state
                .lock()
                .expect("scripted process lock poisoned")
                .publish_wait(result)
        };
        wake_all(wakers);
    }

    /// Returns every stdin chunk written so far, in order.
    #[must_use]
    pub fn written_stdin(&self) -> Vec<Vec<u8>> {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .written_stdin
            .clone()
    }

    /// Returns all written stdin chunks concatenated into one buffer.
    #[must_use]
    pub fn written_stdin_bytes(&self) -> Vec<u8> {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .written_stdin
            .concat()
    }

    /// Returns whether [`ProcessHandle::close_stdin`] was called.
    #[must_use]
    pub fn stdin_closed(&self) -> bool {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .stdin_closed
    }

    /// Returns how many times [`ProcessHandle::read_output`] was called.
    #[must_use]
    pub fn read_output_calls(&self) -> usize {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .read_output_calls
    }

    /// Returns how many times [`ProcessHandle::request_stop`] was called.
    #[must_use]
    pub fn request_stop_calls(&self) -> usize {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .request_stop_calls
    }

    /// Returns how many times [`ProcessHandle::force_stop`] was called.
    #[must_use]
    pub fn force_stop_calls(&self) -> usize {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .force_stop_calls
    }

    /// Returns how many times [`ProcessHandle::wait`] was called.
    #[must_use]
    pub fn wait_calls(&self) -> usize {
        self.state
            .lock()
            .expect("scripted process lock poisoned")
            .wait_calls
    }

    /// Returns the signal triggered on the first [`ProcessHandle::write_stdin`] call.
    #[must_use]
    pub fn write_stdin_signal(&self) -> Arc<OneShotSignal> {
        Arc::clone(
            &self
                .state
                .lock()
                .expect("scripted process lock poisoned")
                .write_stdin_signal,
        )
    }

    /// Returns the signal triggered on the first [`ProcessHandle::request_stop`] call.
    #[must_use]
    pub fn request_stop_signal(&self) -> Arc<OneShotSignal> {
        Arc::clone(
            &self
                .state
                .lock()
                .expect("scripted process lock poisoned")
                .request_stop_signal,
        )
    }

    /// Returns the signal triggered on the first [`ProcessHandle::force_stop`] call.
    #[must_use]
    pub fn force_stop_signal(&self) -> Arc<OneShotSignal> {
        Arc::clone(
            &self
                .state
                .lock()
                .expect("scripted process lock poisoned")
                .force_stop_signal,
        )
    }
}

impl ProcessHandle for ScriptedProcess {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let bytes = chunk.into_bytes();
        let (outcome, handler, signal) = {
            let mut state = self.state.lock().expect("scripted process lock poisoned");
            state.written_stdin.push(bytes.clone());
            (
                state.write_stdin_outcome.clone(),
                state.stdin_handler.clone(),
                Arc::clone(&state.write_stdin_signal),
            )
        };
        signal.trigger();
        match outcome {
            ScriptedOutcome::Pending => Box::pin(std::future::pending()),
            ScriptedOutcome::Ready(Err(error)) => Box::pin(async move { Err(error) }),
            ScriptedOutcome::Ready(Ok(())) => {
                let result = if let Some(handler) = handler {
                    handler(&bytes, self)
                } else {
                    Ok(())
                };
                Box::pin(async move { result })
            }
        }
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let outcome = {
            let mut state = self.state.lock().expect("scripted process lock poisoned");
            state.stdin_closed = true;
            state.close_stdin_outcome.clone()
        };
        match outcome {
            ScriptedOutcome::Pending => Box::pin(std::future::pending()),
            ScriptedOutcome::Ready(result) => Box::pin(async move { result }),
        }
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        let state = Arc::clone(&self.state);
        state
            .lock()
            .expect("scripted process lock poisoned")
            .read_output_calls += 1;
        Box::pin(poll_fn(move |context: &mut Context<'_>| {
            let mut guard = state.lock().expect("scripted process lock poisoned");
            if let Some(entry) = guard.outputs.pop_front() {
                return Poll::Ready(match entry {
                    OutputEntry::Chunk(chunk) => Ok(Some(chunk)),
                    OutputEntry::Error(error) => Err(error),
                });
            }
            if guard.output_closed {
                return Poll::Ready(Ok(None));
            }
            guard.output_wakers.push(context.waker().clone());
            Poll::Pending
        }))
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let (outcome, signal, output_wakers, wait_wakers) = {
            let mut state = self.state.lock().expect("scripted process lock poisoned");
            state.request_stop_calls += 1;
            let output_wakers = if state.close_output_on_stop {
                state.output_closed = true;
                std::mem::take(&mut state.output_wakers)
            } else {
                Vec::new()
            };
            let wait_wakers = if let Some(exit) = state.exit_on_request_stop {
                state.publish_wait(Ok(exit))
            } else {
                Vec::new()
            };
            (
                state.request_stop_outcome.clone(),
                Arc::clone(&state.request_stop_signal),
                output_wakers,
                wait_wakers,
            )
        };
        signal.trigger();
        wake_all(output_wakers);
        wake_all(wait_wakers);
        match outcome {
            ScriptedOutcome::Pending => Box::pin(std::future::pending()),
            ScriptedOutcome::Ready(result) => Box::pin(async move { result }),
        }
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let (outcome, signal, output_wakers, wait_wakers) = {
            let mut state = self.state.lock().expect("scripted process lock poisoned");
            state.force_stop_calls += 1;
            let output_wakers = if state.close_output_on_stop {
                state.output_closed = true;
                std::mem::take(&mut state.output_wakers)
            } else {
                Vec::new()
            };
            let wait_wakers = if let Some(exit) = state.exit_on_force_stop {
                state.publish_wait(Ok(exit))
            } else {
                Vec::new()
            };
            (
                state.force_stop_outcome.clone(),
                Arc::clone(&state.force_stop_signal),
                output_wakers,
                wait_wakers,
            )
        };
        signal.trigger();
        wake_all(output_wakers);
        wake_all(wait_wakers);
        match outcome {
            ScriptedOutcome::Pending => Box::pin(std::future::pending()),
            ScriptedOutcome::Ready(result) => Box::pin(async move { result }),
        }
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        let state = Arc::clone(&self.state);
        state
            .lock()
            .expect("scripted process lock poisoned")
            .wait_calls += 1;
        Box::pin(WaitFuture { state })
    }
}

struct WaitFuture {
    state: Arc<Mutex<ScriptedProcessState>>,
}

impl Future for WaitFuture {
    type Output = Result<ProcessExit, RuntimeFailure>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut guard = self.state.lock().expect("scripted process lock poisoned");
        match &guard.wait {
            ScriptedWait::Pending => {
                guard.wait_wakers.push(context.waker().clone());
                Poll::Pending
            }
            ScriptedWait::Configured(result) => {
                let result = result.clone();
                let wakers = guard.publish_wait(result.clone());
                drop(guard);
                wake_all(wakers);
                Poll::Ready(result)
            }
            ScriptedWait::Published(result) => Poll::Ready(result.clone()),
        }
    }
}

enum StartBehavior {
    Queue(VecDeque<Result<ScriptedProcess, RuntimeFailure>>),
    Factory(ProcessFactory),
    Pending,
}

struct ScriptedProcessServiceState {
    behavior: StartBehavior,
    requests: Vec<ProcessRequest>,
}

/// Scriptable [`ProcessService`] that serves [`ScriptedProcess`] instances and
/// records every started [`ProcessRequest`].
pub struct ScriptedProcessService {
    state: Mutex<ScriptedProcessServiceState>,
}

impl Default for ScriptedProcessService {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptedProcessService {
    /// Creates an empty process service; callers queue processes via [`Self::push_process`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Mutex::new(ScriptedProcessServiceState {
                behavior: StartBehavior::Queue(VecDeque::new()),
                requests: Vec::new(),
            }),
        }
    }

    /// Creates a process service preloaded with one [`ScriptedProcess`].
    #[must_use]
    pub fn with_process(process: ScriptedProcess) -> Self {
        Self::with_processes([process])
    }

    /// Creates a process service preloaded with an ordered sequence of processes.
    #[must_use]
    pub fn with_processes(processes: impl IntoIterator<Item = ScriptedProcess>) -> Self {
        Self {
            state: Mutex::new(ScriptedProcessServiceState {
                behavior: StartBehavior::Queue(processes.into_iter().map(Ok).collect()),
                requests: Vec::new(),
            }),
        }
    }

    /// Creates a process service whose [`ProcessService::start`] fails with `error`.
    #[must_use]
    pub fn failing(error: RuntimeFailure) -> Self {
        Self {
            state: Mutex::new(ScriptedProcessServiceState {
                behavior: StartBehavior::Queue(VecDeque::from([Err(error)])),
                requests: Vec::new(),
            }),
        }
    }

    /// Creates a process service whose [`ProcessService::start`] stays pending.
    #[must_use]
    pub fn pending() -> Self {
        Self {
            state: Mutex::new(ScriptedProcessServiceState {
                behavior: StartBehavior::Pending,
                requests: Vec::new(),
            }),
        }
    }

    /// Creates a process service backed by a dynamic factory closure.
    #[must_use]
    pub fn with_factory<F>(factory: F) -> Self
    where
        F: Fn(ScopeId, ProcessRequest) -> Result<ScriptedProcess, RuntimeFailure>
            + Send
            + Sync
            + 'static,
    {
        Self {
            state: Mutex::new(ScriptedProcessServiceState {
                behavior: StartBehavior::Factory(Arc::new(factory)),
                requests: Vec::new(),
            }),
        }
    }

    /// Appends a [`ScriptedProcess`] to a queued process service.
    pub fn push_process(&self, process: ScriptedProcess) {
        let mut state = self
            .state
            .lock()
            .expect("scripted process service lock poisoned");
        if let StartBehavior::Queue(queue) = &mut state.behavior {
            queue.push_back(Ok(process));
        }
    }

    /// Appends a start error to a queued process service.
    pub fn push_start_error(&self, error: RuntimeFailure) {
        let mut state = self
            .state
            .lock()
            .expect("scripted process service lock poisoned");
        if let StartBehavior::Queue(queue) = &mut state.behavior {
            queue.push_back(Err(error));
        }
    }

    /// Returns every [`ProcessRequest`] passed to [`ProcessService::start`].
    #[must_use]
    pub fn started_requests(&self) -> Vec<ProcessRequest> {
        self.state
            .lock()
            .expect("scripted process service lock poisoned")
            .requests
            .clone()
    }

    /// Returns how many times [`ProcessService::start`] was called.
    #[must_use]
    pub fn start_count(&self) -> usize {
        self.state
            .lock()
            .expect("scripted process service lock poisoned")
            .requests
            .len()
    }
}

impl ProcessService for ScriptedProcessService {
    fn bind_executable(
        &self,
        _scope: ScopeId,
        executable: swallowtail_runtime::ExecutableRef,
    ) -> BoxFuture<'static, Result<swallowtail_runtime::ExecutableRef, RuntimeFailure>> {
        Box::pin(async move { Ok(executable) })
    }

    fn start(
        &self,
        scope: ScopeId,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        let result = self.start_scripted(scope, request);
        Box::pin(async move {
            result
                .await
                .map(|process| Box::new(process) as Box<dyn ProcessHandle>)
        })
    }
}

impl ScriptedProcessService {
    pub(crate) fn start_scripted(
        &self,
        scope: ScopeId,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<ScriptedProcess, RuntimeFailure>> {
        let mut state = self
            .state
            .lock()
            .expect("scripted process service lock poisoned");
        state.requests.push(request.clone());
        match &mut state.behavior {
            StartBehavior::Pending => Box::pin(std::future::pending()),
            StartBehavior::Factory(factory) => {
                let factory = Arc::clone(factory);
                drop(state);
                let result = factory(scope, request);
                Box::pin(async move { result })
            }
            StartBehavior::Queue(queue) => {
                let result = queue.pop_front().unwrap_or_else(|| {
                    Err(RuntimeFailure::new(SafeDiagnostic::new(
                        "swallowtail.testkit.scripted_process_exhausted",
                        "ScriptedProcessService has no remaining scripted processes",
                    )))
                });
                Box::pin(async move { result })
            }
        }
    }
}

fn wake_all(wakers: Vec<Waker>) {
    for waker in wakers {
        waker.wake();
    }
}
