use super::CleanupEvent;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::task::Waker;
use std::time::Duration;
use swallowtail_adapter_pi::sidecar::PI_SDK_SIDECAR_SDK_VERSION;
use swallowtail_core::ExecutionHostId;
use swallowtail_host_local::{LocalHostServices, LocalProcessHost};
use swallowtail_runtime::{
    AttachmentDescriptor, AttachmentFileLease, AttachmentService, BlockingJob, BlockingWorkService,
    BoxFuture, CleanupOutcome, HostServices, MaterializedFileRef, ProcessExit, ProcessOutputChunk,
    ProcessRequest, RuntimeFailure, ScopeId,
};
use swallowtail_testkit::ScratchDir;
use task_time::FixtureTaskService;

/// Large named hang guard for fixture waits that must resolve through
/// explicit test ordering. Expiry is a broken ordering contract, so it fails
/// loudly instead of hanging the run; no passing test relies on this bound.
const HANG_GUARD: Duration = Duration::from_secs(120);

mod authority;
mod process;
mod script;
mod task_time;

#[derive(Clone, Copy, Debug)]
#[allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) enum SidecarScenario {
    Complete,
    Hold,
    AbortRejected,
    Disconnect,
    Malformed,
    UnknownEvent,
    TerminalRecord,
    ProviderFailure,
    SemanticOverflowOnOutputAvailable,
    ResponseMismatch,
    BootstrapCwdMismatch,
    BootstrapVersionMismatch,
    StateMismatch,
    SessionNotFound,
    SessionSubstituted,
    SwitchCwdMismatch,
    ReplayFailure,
    ReplaySequenceGap,
    ReplayCountMismatch,
    ReplayOverflow,
    ReplayAfterResponse,
    ReplayAfterResponseSameRead,
    ReplayAfterResponseHeld,
    ReplayDuringResume,
    HoldReplay,
    ThinkingBootstrapMismatch,
    ThinkingStateMismatch,
    ThinkingStateMissing,
}

/// Provider-session reference the fixture "persists" across sidecar processes.
pub(crate) const FIXTURE_SESSION_REF: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Clone)]
pub(crate) struct SidecarFixtureHost {
    task_hosts: Option<Arc<TaskHosts>>,
    shared: Arc<Shared>,
    scenario: SidecarScenario,
    held_command: Option<&'static str>,
    unresponsive_shutdown: bool,
    sdk_version: &'static str,
    process_wait_failure: bool,
    process_exit_failure: bool,
    deadline_task_spawn_failure: bool,
}

#[derive(Default)]
struct TaskHosts(Mutex<BTreeMap<ExecutionHostId, LocalHostServices>>);

impl Drop for TaskHosts {
    fn drop(&mut self) {
        for local in self.0.get_mut().expect("fixture task hosts lock").values() {
            local
                .shutdown_task_reapers()
                .expect("fixture task reapers join");
        }
    }
}

struct Shared {
    process_request: Mutex<Option<ProcessRequest>>,
    process: Mutex<ProcessState>,
    changed: Condvar,
    credential_acquisitions: AtomicUsize,
    force_stops: AtomicUsize,
    cleanup: Mutex<Vec<CleanupEvent>>,
    time: Mutex<TimeState>,
    task_spawns: AtomicUsize,
    guardian_transfers: AtomicUsize,
    scratch_files: Mutex<BTreeMap<String, ScratchDir>>,
}

#[derive(Default)]
struct TimeState {
    now: u64,
    fire_through: Option<u64>,
    waiters: Vec<Waker>,
}

const OWNED_TREE_ROOT: &str = "root";

#[derive(Default)]
struct ProcessState {
    input: Vec<Value>,
    output: VecDeque<ProcessOutputChunk>,
    stopped: bool,
    hold_released: bool,
    close_requested: bool,
    exited: bool,
    bootstrap: Option<(String, String, String)>,
    session_ref: Option<String>,
    thinking_level: Option<String>,
    late_replay_held: bool,
    /// Exact members this fake host created. Wait may attest emptiness
    /// only after it reaps this set.
    owned_tree: BTreeSet<&'static str>,
    owned_tree_occupied: bool,
    observed_exit: Option<ProcessExit>,
}

impl ProcessState {
    fn occupy_owned_tree(&mut self) {
        self.owned_tree.insert(OWNED_TREE_ROOT);
        self.owned_tree_occupied = true;
    }

    fn reap_owned_tree(&mut self, success: bool, code: Option<i32>) -> ProcessExit {
        let attested = self.owned_tree_occupied;
        self.owned_tree.clear();
        let exit = if attested {
            ProcessExit::attesting_empty_owned_tree(success, code)
        } else {
            ProcessExit::new(success, code)
        };
        self.observed_exit = Some(exit);
        self.exited = true;
        exit
    }
}

impl SidecarFixtureHost {
    pub(crate) fn new(scenario: SidecarScenario) -> Self {
        Self {
            task_hosts: Some(Arc::default()),
            shared: Arc::new(Shared {
                process_request: Mutex::new(None),
                process: Mutex::new(ProcessState::default()),
                changed: Condvar::new(),
                credential_acquisitions: AtomicUsize::new(0),
                force_stops: AtomicUsize::new(0),
                cleanup: Mutex::new(Vec::new()),
                time: Mutex::new(TimeState::default()),
                task_spawns: AtomicUsize::new(0),
                guardian_transfers: AtomicUsize::new(0),
                scratch_files: Mutex::new(BTreeMap::new()),
            }),
            scenario,
            held_command: None,
            unresponsive_shutdown: false,
            sdk_version: PI_SDK_SIDECAR_SDK_VERSION,
            process_wait_failure: false,
            process_exit_failure: false,
            deadline_task_spawn_failure: false,
        }
    }

    pub(crate) fn with_sdk_version(mut self, version: &'static str) -> Self {
        self.sdk_version = version;
        self
    }

    pub(crate) fn with_held_command(mut self, command: &'static str) -> Self {
        self.held_command = Some(command);
        self
    }

    pub(crate) fn with_unresponsive_shutdown(mut self) -> Self {
        self.unresponsive_shutdown = true;
        self
    }

    pub(crate) fn force_stops(&self) -> usize {
        self.shared.force_stops.load(Ordering::SeqCst)
    }

    pub(crate) fn with_immediate_time(self) -> Self {
        self.fire_all_deadlines();
        self
    }

    pub(crate) fn fire_all_deadlines(&self) {
        let mut time = self
            .shared
            .time
            .lock()
            .expect("sidecar fixture time lock poisoned");
        time.now = 1_000;
        time.fire_through = Some(u64::MAX);
        for waiter in std::mem::take(&mut time.waiters) {
            waiter.wake();
        }
    }

    pub(crate) fn with_process_wait_failure(mut self) -> Self {
        self.process_wait_failure = true;
        self
    }

    pub(crate) fn with_process_exit_failure(mut self) -> Self {
        self.process_exit_failure = true;
        self
    }

    pub(crate) fn with_deadline_task_spawn_failure(mut self) -> Self {
        self.deadline_task_spawn_failure = true;
        self
    }

    pub(crate) fn services(&self, host: ExecutionHostId) -> HostServices {
        let local = self
            .task_hosts
            .as_ref()
            .expect("outer fixture owns the task hosts")
            .0
            .lock()
            .expect("fixture task hosts lock")
            .entry(host.clone())
            .or_insert_with(|| {
                LocalProcessHost::builder(Default::default()).build_services(host.clone())
            })
            .task_service()
            .clone();
        let port = Arc::new(self.port());
        HostServices::new(host)
            .with_task(Arc::new(FixtureTaskService {
                local,
                shared: Arc::clone(&self.shared),
                reject_deadline_spawn: self.deadline_task_spawn_failure,
            }))
            .with_process(port.clone())
            .with_credential(port.clone())
            .with_working_resource(port.clone())
            .with_time(port.clone())
            .with_blocking_work(port.clone())
            .with_attachment(port)
    }

    pub(crate) fn port(&self) -> Self {
        Self {
            task_hosts: None,
            ..self.clone()
        }
    }

    pub(crate) fn shutdown_task_reapers(&self) {
        for local in self
            .task_hosts
            .as_ref()
            .expect("outer fixture owns the task hosts")
            .0
            .lock()
            .expect("fixture task hosts lock")
            .values()
        {
            local
                .shutdown_task_reapers()
                .expect("fixture task reapers join");
        }
    }

    pub(crate) fn guardian_transfers(&self) -> usize {
        self.shared.guardian_transfers.load(Ordering::SeqCst)
    }

    pub(crate) fn process_started(&self) -> bool {
        self.shared
            .process_request
            .lock()
            .expect("sidecar fixture process lock poisoned")
            .is_some()
    }

    pub(crate) fn process_arguments(&self) -> Vec<String> {
        self.shared
            .process_request
            .lock()
            .expect("sidecar fixture process lock poisoned")
            .as_ref()
            .expect("sidecar fixture process started")
            .arguments()
            .map(str::to_owned)
            .collect()
    }

    pub(crate) fn process_environment(&self) -> Vec<String> {
        self.shared
            .process_request
            .lock()
            .expect("sidecar fixture process lock poisoned")
            .as_ref()
            .expect("sidecar fixture process started")
            .environment()
            .map(|value| value.as_host_value().to_owned())
            .collect()
    }

    pub(crate) fn wait_for_command(&self, command: &str) {
        let state = self
            .shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned");
        let (_state, wait) = self
            .shared
            .changed
            .wait_timeout_while(state, HANG_GUARD, |state| {
                !state
                    .input
                    .iter()
                    .any(|value| value.get("command").and_then(Value::as_str) == Some(command))
            })
            .expect("sidecar fixture wait lock poisoned");
        assert!(
            !wait.timed_out(),
            "fixture hang guard: command {command:?} was never observed within {HANG_GUARD:?}"
        );
    }

    pub(crate) fn release_hold(&self) {
        let mut state = self
            .shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned");
        state.hold_released = true;
        if state.close_requested {
            state.stopped = true;
        }
        self.shared.changed.notify_all();
    }

    pub(crate) fn release_late_replay(&self) {
        let mut state = self
            .shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned");
        assert!(
            state.late_replay_held,
            "late replay was not held for an explicit release"
        );
        state.late_replay_held = false;
        script::continuity::emit_held_late_replay(&mut state);
        self.shared.changed.notify_all();
    }

    pub(crate) fn wait_for_process_exit(&self) {
        let state = self
            .shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned");
        let (_state, wait) = self
            .shared
            .changed
            .wait_timeout_while(state, HANG_GUARD, |state| !state.exited)
            .expect("sidecar fixture wait lock poisoned");
        assert!(
            !wait.timed_out(),
            "fixture hang guard: held sidecar process never observed exit within {HANG_GUARD:?}"
        );
    }

    pub(crate) fn inputs(&self) -> Vec<Value> {
        self.shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned")
            .input
            .clone()
    }

    pub(crate) fn credential_acquisitions(&self) -> usize {
        self.shared.credential_acquisitions.load(Ordering::SeqCst)
    }

    pub(crate) fn cleanup_events(&self) -> Vec<CleanupEvent> {
        self.shared
            .cleanup
            .lock()
            .expect("sidecar fixture cleanup lock poisoned")
            .clone()
    }

    pub(crate) fn record_real_process_wait(&self, exit: ProcessExit) {
        self.shared.process.lock().unwrap().observed_exit = Some(exit);
        self.shared
            .cleanup
            .lock()
            .unwrap()
            .push(CleanupEvent::ProcessWait);
    }

    pub(crate) fn owned_tree_members(&self) -> Vec<&'static str> {
        self.shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned")
            .owned_tree
            .iter()
            .copied()
            .collect()
    }

    pub(crate) fn owned_tree_was_occupied(&self) -> bool {
        self.shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned")
            .owned_tree_occupied
    }

    pub(crate) fn observed_process_exit(&self) -> Option<ProcessExit> {
        self.shared
            .process
            .lock()
            .expect("sidecar fixture state lock poisoned")
            .observed_exit
    }
}

impl BlockingWorkService for SidecarFixtureHost {
    fn run(
        &self,
        _scope: ScopeId,
        job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        Box::pin(async move { job() })
    }
}

impl AttachmentService for SidecarFixtureHost {
    fn materialize_file(
        &self,
        scope: ScopeId,
        descriptor: AttachmentDescriptor,
    ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
        let scratch = ScratchDir::new("swallowtail-pi-sidecar");
        let path = scratch.path().join("attachment.png");
        let path_string = path.to_string_lossy().into_owned();
        let result = std::fs::write(&path, b"\x89PNG\r\n\x1a\n").map_err(|_| fixture_failure());
        if result.is_ok() {
            self.shared
                .scratch_files
                .lock()
                .expect("sidecar fixture scratch lock poisoned")
                .insert(path_string.clone(), scratch);
        }
        Box::pin(async move {
            result?;
            Ok(AttachmentFileLease::operation_scoped(
                scope,
                descriptor.reference().clone(),
                MaterializedFileRef::new(path_string).map_err(|_| fixture_failure())?,
            ))
        })
    }

    fn release_file(&self, lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
        let file_path = lease.file().as_driver_value();
        let _ = std::fs::remove_file(file_path);
        self.shared
            .scratch_files
            .lock()
            .expect("sidecar fixture scratch lock poisoned")
            .remove(file_path);
        self.shared
            .cleanup
            .lock()
            .expect("sidecar fixture cleanup lock poisoned")
            .push(CleanupEvent::AttachmentRelease);
        Box::pin(async { CleanupOutcome::Clean })
    }
}

fn fixture_failure() -> RuntimeFailure {
    RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
        "fixture.pi_sdk_sidecar.failed",
        "Pi SDK sidecar fixture failed",
    ))
}
