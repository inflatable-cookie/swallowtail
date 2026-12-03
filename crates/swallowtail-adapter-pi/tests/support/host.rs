use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Condvar, Mutex};
use std::task::Waker;
use swallowtail_core::ExecutionHostId;
use swallowtail_runtime::{
    AttachmentDescriptor, AttachmentFileLease, AttachmentService, BlockingJob, BlockingWorkService,
    BoxFuture, CleanupOutcome, HostServices, MaterializedFileRef, ProcessExit, ProcessHandle,
    ProcessInputChunk, ProcessOutputChunk, ProcessOutputStream, ProcessRequest, ProcessService,
    RuntimeFailure, ScopeId,
};

use self::script::respond;
use self::task_time::ThreadTaskService;

mod authority;
mod inspection;
mod script;
mod task_time;

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub enum Scenario {
    Complete,
    AbortRejected,
    Disconnect,
    Hold,
    Malformed,
    ProviderFailure,
    PromptUi,
    PromptHandled,
    PromptInvalidDisposition,
    PromptMissingDisposition,
    ResponseMismatch,
    RetryDrift,
    ScheduledHandled,
    CurrentComplete,
    AgentAborted,
    SettledMissingAborted,
    SummarizationRetryDrift,
    StateMismatch,
    CacheWarmTwoTurns,
    ToolSuccessAndBodyError,
    ToolPreExecRejectionAndAbortedBatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CleanupEvent {
    ProcessWait,
    ResourceRelease,
    CredentialRelease,
    AttachmentRelease,
}

#[derive(Clone)]
pub struct FixtureHost {
    shared: Arc<Shared>,
    scenario: Scenario,
    held_command: Option<&'static str>,
    unresponsive_shutdown: bool,
    process_wait_failure: bool,
    version: Option<String>,
    close_stdout_records: Vec<Value>,
}

struct Shared {
    process_request: Mutex<Option<ProcessRequest>>,
    process: Mutex<ProcessState>,
    changed: Condvar,
    credential_acquisitions: AtomicUsize,
    force_stops: AtomicUsize,
    cleanup: Mutex<Vec<CleanupEvent>>,
    time: Mutex<TimeState>,
}

#[derive(Default)]
struct TimeState {
    now: u64,
    fire_through: Option<u64>,
    waiters: Vec<Waker>,
}

#[derive(Default)]
struct ProcessState {
    input: Vec<Value>,
    output: VecDeque<ProcessOutputChunk>,
    stopped: bool,
    chunks_delivered: usize,
    waiting_for_output: bool,
}

impl FixtureHost {
    pub fn new(scenario: Scenario) -> Self {
        Self {
            shared: Arc::new(Shared {
                process_request: Mutex::new(None),
                process: Mutex::new(ProcessState::default()),
                changed: Condvar::new(),
                credential_acquisitions: AtomicUsize::new(0),
                force_stops: AtomicUsize::new(0),
                cleanup: Mutex::new(Vec::new()),
                time: Mutex::new(TimeState::default()),
            }),
            scenario,
            held_command: None,
            unresponsive_shutdown: false,
            process_wait_failure: false,
            version: None,
            close_stdout_records: Vec::new(),
        }
    }

    #[allow(dead_code)]
    pub fn push_stdout_json(&self, value: Value) {
        let mut bytes = serde_json::to_vec(&value).expect("fixture JSON serializes");
        bytes.push(b'\n');
        let mut state = self
            .shared
            .process
            .lock()
            .expect("Pi fixture state lock poisoned");
        state
            .output
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
        self.shared.changed.notify_all();
    }

    #[allow(dead_code)]
    pub fn push_stdout_json_and_wait_idle_dispatch(&self, value: Value) {
        let mut bytes = serde_json::to_vec(&value).expect("fixture JSON serializes");
        bytes.push(b'\n');
        let mut state = self
            .shared
            .process
            .lock()
            .expect("Pi fixture state lock poisoned");
        let target = state.chunks_delivered + 1;
        state
            .output
            .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
        self.shared.changed.notify_all();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !state.stopped
            && !(state.chunks_delivered >= target
                && state.output.is_empty()
                && state.waiting_for_output)
        {
            let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
                panic!("timed out waiting for idle pump dispatch barrier");
            };
            let (next_state, _) = self
                .shared
                .changed
                .wait_timeout(state, remaining)
                .expect("Pi fixture wait lock poisoned");
            state = next_state;
        }
        assert!(
            !state.stopped && self.force_stops() == 0,
            "idle session notice must be dispatched without stopping the connection"
        );
    }

    #[allow(dead_code)]
    pub fn with_close_stdout_json(mut self, value: Value) -> Self {
        self.close_stdout_records.push(value);
        self
    }

    #[allow(dead_code)]
    pub fn version_probe(version: &str) -> Self {
        let mut host = Self::new(Scenario::Complete);
        host.version = Some(version.to_owned());
        host
    }

    pub fn with_immediate_time(self) -> Self {
        let mut time = self
            .shared
            .time
            .lock()
            .expect("Pi fixture time lock poisoned");
        time.now = 1_000;
        time.fire_through = Some(u64::MAX);
        drop(time);
        self
    }

    pub fn with_process_wait_failure(mut self) -> Self {
        self.process_wait_failure = true;
        self
    }

    pub fn with_held_command(mut self, command: &'static str) -> Self {
        self.held_command = Some(command);
        self
    }

    pub fn with_unresponsive_shutdown(mut self) -> Self {
        self.unresponsive_shutdown = true;
        self
    }

    pub fn force_stops(&self) -> usize {
        self.shared
            .force_stops
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn services(&self, host: ExecutionHostId) -> HostServices {
        HostServices::new(host)
            .with_task(Arc::new(ThreadTaskService))
            .with_process(Arc::new(self.clone()))
            .with_credential(Arc::new(self.clone()))
            .with_working_resource(Arc::new(self.clone()))
            .with_time(Arc::new(self.clone()))
            .with_blocking_work(Arc::new(self.clone()))
            .with_attachment(Arc::new(self.clone()))
    }
}

impl BlockingWorkService for FixtureHost {
    fn run(
        &self,
        _scope: ScopeId,
        job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        Box::pin(async move { job() })
    }
}

impl AttachmentService for FixtureHost {
    fn materialize_file(
        &self,
        scope: ScopeId,
        descriptor: AttachmentDescriptor,
    ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
        let path = std::env::temp_dir().join(format!(
            "swallowtail-pi-{}-{}.png",
            std::process::id(),
            descriptor.reference().as_host_value()
        ));
        let result = std::fs::write(&path, b"\x89PNG\r\n\x1a\n").map_err(|_| fixture_failure());
        Box::pin(async move {
            result?;
            Ok(AttachmentFileLease::operation_scoped(
                scope,
                descriptor.reference().clone(),
                MaterializedFileRef::new(path.to_string_lossy()).map_err(|_| fixture_failure())?,
            ))
        })
    }

    fn release_file(&self, lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
        let _ = std::fs::remove_file(lease.file().as_driver_value());
        self.shared
            .cleanup
            .lock()
            .expect("Pi fixture cleanup lock poisoned")
            .push(CleanupEvent::AttachmentRelease);
        Box::pin(async { CleanupOutcome::Clean })
    }
}

impl ProcessService for FixtureHost {
    fn start(
        &self,
        _scope: ScopeId,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        *self
            .shared
            .process_request
            .lock()
            .expect("Pi fixture process lock poisoned") = Some(request);
        if let Some(version) = &self.version {
            let mut state = self
                .shared
                .process
                .lock()
                .expect("Pi fixture state lock poisoned");
            state.output.push_back(ProcessOutputChunk::new(
                ProcessOutputStream::Stdout,
                format!("{version}\n").into_bytes(),
            ));
            state.stopped = true;
        }
        let handle = FixtureProcess {
            shared: Arc::clone(&self.shared),
            scenario: self.scenario,
            held_command: self.held_command,
            unresponsive_shutdown: self.unresponsive_shutdown,
            wait_failure: self.process_wait_failure,
            close_stdout_records: self.close_stdout_records.clone(),
        };
        Box::pin(async move { Ok(Box::new(handle) as Box<dyn ProcessHandle>) })
    }
}

struct FixtureProcess {
    shared: Arc<Shared>,
    scenario: Scenario,
    held_command: Option<&'static str>,
    unresponsive_shutdown: bool,
    wait_failure: bool,
    close_stdout_records: Vec<Value>,
}

impl ProcessHandle for FixtureProcess {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        let result = (|| {
            let line = chunk
                .bytes()
                .strip_suffix(b"\n")
                .ok_or_else(fixture_failure)?;
            let value: Value = serde_json::from_slice(line).map_err(|_| fixture_failure())?;
            let mut state = self
                .shared
                .process
                .lock()
                .expect("Pi fixture state lock poisoned");
            state.input.push(value.clone());
            if !self
                .held_command
                .is_some_and(|command| value["type"] == command)
            {
                respond(self.scenario, &value, &mut state)?;
            }
            self.shared.changed.notify_all();
            Ok(())
        })();
        Box::pin(async move { result })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        if !self.close_stdout_records.is_empty() {
            let mut state = self
                .shared
                .process
                .lock()
                .expect("Pi fixture state lock poisoned");
            for value in &self.close_stdout_records {
                let mut bytes = serde_json::to_vec(value).expect("fixture JSON serializes");
                bytes.push(b'\n');
                state
                    .output
                    .push_back(ProcessOutputChunk::new(ProcessOutputStream::Stdout, bytes));
            }
            self.shared.changed.notify_all();
        }
        self.request_stop()
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        Box::pin(async move {
            let mut state = self
                .shared
                .process
                .lock()
                .expect("Pi fixture state lock poisoned");
            while state.output.is_empty() && !state.stopped {
                state.waiting_for_output = true;
                self.shared.changed.notify_all();
                state = self
                    .shared
                    .changed
                    .wait(state)
                    .expect("Pi fixture wait lock poisoned");
            }
            state.waiting_for_output = false;
            let chunk = state.output.pop_front();
            if chunk.is_some() {
                state.chunks_delivered += 1;
            }
            Ok(chunk)
        })
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        if !self.unresponsive_shutdown {
            self.stop();
        }
        Box::pin(async { Ok(()) })
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.shared
            .force_stops
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.stop();
        Box::pin(async { Ok(()) })
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        self.shared
            .cleanup
            .lock()
            .expect("Pi fixture cleanup lock poisoned")
            .push(CleanupEvent::ProcessWait);
        let wait_failure = self.wait_failure;
        Box::pin(async move {
            if wait_failure {
                Err(fixture_failure())
            } else {
                Ok(ProcessExit::new(true, Some(0)))
            }
        })
    }
}

impl FixtureProcess {
    fn stop(&self) {
        self.shared
            .process
            .lock()
            .expect("Pi fixture state lock poisoned")
            .stopped = true;
        self.shared.changed.notify_all();
    }
}

fn fixture_failure() -> RuntimeFailure {
    RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
        "fixture.pi_rpc.failed",
        "Pi RPC fixture failed",
    ))
}
