#![allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]

pub(crate) mod app_server;
mod preflight;
pub(crate) mod registered;
mod resume;
pub(crate) mod topology;

#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) use preflight::{
    app_server_plan, app_server_plan_for, app_server_plan_for_version, app_server_plan_with,
    app_server_session_plan_without_model_route, bind_current_exec_policy, bounded_workspace_plan,
    bounded_workspace_plan_for, bounded_workspace_plan_for_version, current_exec_policy,
    exec_policy_for_version, plan, plan_with, plan_with_version, unqualified_app_server_plan,
    unqualified_exec_plan,
};
#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) use resume::{session_resume_binding, session_resume_binding_for};

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use swallowtail_core::{
    ExecutionHostId, HarnessConfigurationPosture, HostServiceKind, SafeDiagnostic,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, Deadline, HostServices, InteractiveSessionHandle, MonotonicInstant,
    OneShotSignal, ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk,
    ProcessOutputStream, ProcessRequest, ProcessService, RuntimeFailure, ScopeId,
    SessionAccessPolicy, SessionCleanupRequest, SessionPlanAgreement, WorkingResourceRef,
};

pub(crate) fn app_server_session_agreement(policy: SessionAccessPolicy) -> SessionPlanAgreement {
    SessionPlanAgreement::explicit(
        policy,
        Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
        Some(HarnessConfigurationPosture::Ambient),
    )
}

pub(crate) fn close_session(
    handle: Box<dyn InteractiveSessionHandle>,
    services: HostServices,
) -> BoxFuture<'static, CleanupOutcome> {
    let services = if services.time().is_some() {
        services
    } else {
        services.with_time(Arc::new(swallowtail_testkit::FakeClock::default()))
    };
    handle.close(
        SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(u64::MAX))),
        services,
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservedProcessRequest {
    pub executable: String,
    pub arguments: Vec<String>,
    pub environments: Vec<String>,
    pub working_resource: Option<String>,
}

pub(crate) struct ProcessState {
    request: Mutex<Option<ObservedProcessRequest>>,
    stdin: Mutex<Vec<u8>>,
    stdin_closed: AtomicBool,
    force_stopped: AtomicBool,
    force_stop_signal: Arc<OneShotSignal>,
    waited: AtomicBool,
}

impl Default for ProcessState {
    fn default() -> Self {
        Self {
            request: Mutex::new(None),
            stdin: Mutex::new(Vec::new()),
            stdin_closed: AtomicBool::new(false),
            force_stopped: AtomicBool::new(false),
            force_stop_signal: OneShotSignal::new(),
            waited: AtomicBool::new(false),
        }
    }
}

impl ProcessState {
    pub(crate) fn started(&self) -> bool {
        self.request
            .lock()
            .expect("request lock is available")
            .is_some()
    }

    pub(crate) fn request(&self) -> ObservedProcessRequest {
        self.request
            .lock()
            .expect("request lock is available")
            .clone()
            .expect("process request was captured")
    }

    pub(crate) fn stdin(&self) -> Vec<u8> {
        self.stdin.lock().expect("stdin lock is available").clone()
    }

    pub(crate) fn stdin_closed(&self) -> bool {
        self.stdin_closed.load(Ordering::SeqCst)
    }

    pub(crate) fn force_stopped(&self) -> bool {
        self.force_stopped.load(Ordering::SeqCst)
    }

    pub(crate) fn waited(&self) -> bool {
        self.waited.load(Ordering::SeqCst)
    }
}

pub(crate) struct FakeProcessService {
    state: Arc<ProcessState>,
    output: Mutex<Option<VecDeque<ProcessOutputChunk>>>,
    hold_open: bool,
    read_failure: bool,
    cleanup_failure: bool,
    exit_success: bool,
    exit_code: Option<i32>,
    missing_executable: bool,
}

impl FakeProcessService {
    pub(crate) fn completed(jsonl: &str) -> (Arc<Self>, Arc<ProcessState>) {
        Self::new(
            [ProcessOutputChunk::new(
                ProcessOutputStream::Stdout,
                jsonl.as_bytes().to_vec(),
            )],
            false,
            false,
            false,
            true,
            Some(0),
        )
    }

    pub(crate) fn held_open() -> (Arc<Self>, Arc<ProcessState>) {
        Self::new([], true, false, false, true, Some(0))
    }

    pub(crate) fn missing_executable() -> (Arc<Self>, Arc<ProcessState>) {
        let state = Arc::new(ProcessState::default());
        (
            Arc::new(Self {
                state: Arc::clone(&state),
                output: Mutex::new(Some(VecDeque::new())),
                hold_open: false,
                read_failure: false,
                cleanup_failure: false,
                exit_success: false,
                exit_code: None,
                missing_executable: true,
            }),
            state,
        )
    }

    pub(crate) fn failed_exit() -> (Arc<Self>, Arc<ProcessState>) {
        Self::new([], false, false, false, false, Some(1))
    }

    pub(crate) fn failed_exit_with(
        code: i32,
        stderr: impl Into<Vec<u8>>,
    ) -> (Arc<Self>, Arc<ProcessState>) {
        Self::new(
            [ProcessOutputChunk::new(
                ProcessOutputStream::Stderr,
                stderr.into(),
            )],
            false,
            false,
            false,
            false,
            Some(code),
        )
    }

    pub(crate) fn failed_output(cleanup_failure: bool) -> (Arc<Self>, Arc<ProcessState>) {
        Self::new([], false, true, cleanup_failure, true, Some(0))
    }

    fn new(
        output: impl IntoIterator<Item = ProcessOutputChunk>,
        hold_open: bool,
        read_failure: bool,
        cleanup_failure: bool,
        exit_success: bool,
        exit_code: Option<i32>,
    ) -> (Arc<Self>, Arc<ProcessState>) {
        let state = Arc::new(ProcessState::default());
        (
            Arc::new(Self {
                state: Arc::clone(&state),
                output: Mutex::new(Some(output.into_iter().collect())),
                hold_open,
                read_failure,
                cleanup_failure,
                exit_success,
                exit_code,
                missing_executable: false,
            }),
            state,
        )
    }
}

impl ProcessService for FakeProcessService {
    fn bind_executable(
        &self,
        _scope: ScopeId,
        executable: swallowtail_runtime::ExecutableRef,
    ) -> BoxFuture<'static, Result<swallowtail_runtime::ExecutableRef, RuntimeFailure>> {
        Box::pin(async move { Ok(executable) })
    }

    fn start(
        &self,
        _scope: ScopeId,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        if self.missing_executable {
            return Box::pin(async {
                Err(RuntimeFailure::new(SafeDiagnostic::new(
                    "swallowtail.local_process.executable_not_found",
                    "Local executable was not found",
                )))
            });
        }
        *self
            .state
            .request
            .lock()
            .expect("request lock is available") = Some(ObservedProcessRequest {
            executable: request.executable().as_host_value().to_owned(),
            arguments: request.arguments().map(str::to_owned).collect(),
            environments: request
                .environment()
                .map(|value| value.as_host_value().to_owned())
                .collect(),
            working_resource: request
                .working_resource()
                .map(|value| value.as_host_value().to_owned()),
        });
        let output = self
            .output
            .lock()
            .expect("output lock is available")
            .take()
            .expect("fake process starts once");
        let handle = FakeProcessHandle {
            state: Arc::clone(&self.state),
            output: Mutex::new(output),
            hold_open: self.hold_open,
            read_failure: self.read_failure,
            cleanup_failure: self.cleanup_failure,
            exit_success: self.exit_success,
            exit_code: self.exit_code,
        };
        Box::pin(async move { Ok(Box::new(handle) as Box<dyn ProcessHandle>) })
    }
}

struct FakeProcessHandle {
    state: Arc<ProcessState>,
    output: Mutex<VecDeque<ProcessOutputChunk>>,
    hold_open: bool,
    read_failure: bool,
    cleanup_failure: bool,
    exit_success: bool,
    exit_code: Option<i32>,
}

impl ProcessHandle for FakeProcessHandle {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state
            .stdin
            .lock()
            .expect("stdin lock is available")
            .extend_from_slice(chunk.bytes());
        Box::pin(async { Ok(()) })
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.stdin_closed.store(true, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        Box::pin(async move {
            if self.read_failure {
                return Err(fixture_failure("fixture process output failed"));
            }
            loop {
                if let Some(chunk) = self
                    .output
                    .lock()
                    .expect("output lock is available")
                    .pop_front()
                {
                    return Ok(Some(chunk));
                }
                if !self.hold_open || self.state.force_stopped.load(Ordering::SeqCst) {
                    return Ok(None);
                }
                self.state.force_stop_signal.future().await;
            }
        })
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.stdin_closed.store(true, Ordering::SeqCst);
        let cleanup_failure = self.cleanup_failure;
        Box::pin(async move {
            if cleanup_failure {
                Err(fixture_failure("fixture process stop failed"))
            } else {
                Ok(())
            }
        })
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.state.force_stopped.store(true, Ordering::SeqCst);
        self.state.force_stop_signal.trigger();
        let cleanup_failure = self.cleanup_failure;
        Box::pin(async move {
            if cleanup_failure {
                Err(fixture_failure("fixture process force-stop failed"))
            } else {
                Ok(())
            }
        })
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        self.state.waited.store(true, Ordering::SeqCst);
        let exit_success = self.exit_success;
        let exit_code = self.exit_code;
        Box::pin(async move { Ok(ProcessExit::new(exit_success, exit_code)) })
    }
}

fn fixture_failure(message: &'static str) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(
        "swallowtail.codex.fixture_failure",
        message,
    ))
}

pub(crate) fn host_services(process: Arc<dyn ProcessService>) -> HostServices {
    host_services_for(
        ExecutionHostId::new("host.local").expect("host id is valid"),
        process,
    )
}

pub(crate) fn host_services_for(
    execution_host_id: ExecutionHostId,
    process: Arc<dyn ProcessService>,
) -> HostServices {
    HostServices::new(execution_host_id)
        .with_task(Arc::new(swallowtail_testkit::FakeTaskService::threaded()))
        .with_process(process)
}

pub(crate) fn host_services_with(
    process: Arc<dyn ProcessService>,
    recording: &swallowtail_testkit::RecordingHostServices,
    optional: impl IntoIterator<Item = HostServiceKind>,
) -> HostServices {
    host_services_with_for(
        ExecutionHostId::new("host.local").expect("host id is valid"),
        process,
        recording,
        optional,
    )
}

pub(crate) fn host_services_with_for(
    execution_host_id: ExecutionHostId,
    process: Arc<dyn ProcessService>,
    recording: &swallowtail_testkit::RecordingHostServices,
    optional: impl IntoIterator<Item = HostServiceKind>,
) -> HostServices {
    let mut services = host_services_for(execution_host_id, process);
    for kind in optional {
        services = match kind {
            HostServiceKind::Time => services.with_time(
                recording
                    .services()
                    .time()
                    .expect("recording time service is present")
                    .clone(),
            ),
            HostServiceKind::Network => services.with_network(
                recording
                    .services()
                    .network()
                    .expect("recording network service is present")
                    .clone(),
            ),
            HostServiceKind::Attachment => services.with_attachment(
                recording
                    .services()
                    .attachment()
                    .expect("recording attachment service is present")
                    .clone(),
            ),
            HostServiceKind::Schema => services.with_schema(
                recording
                    .services()
                    .schema()
                    .expect("recording schema service is present")
                    .clone(),
            ),
            HostServiceKind::WorkingResource => services.with_working_resource(
                recording
                    .services()
                    .working_resource()
                    .expect("recording working-resource service is present")
                    .clone(),
            ),
            _ => panic!("unsupported optional fixture service {kind:?}"),
        };
    }
    services
}

pub(crate) fn working_resource() -> WorkingResourceRef {
    WorkingResourceRef::new("workspace.main").expect("resource is valid")
}
