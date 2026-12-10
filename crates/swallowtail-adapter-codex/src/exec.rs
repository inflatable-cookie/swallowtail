use crate::exec_events::ExecEventParser;
use crate::exec_handle::{CodexExecRunHandle, ProcessCancellation};
use crate::exec_input::{SharedExecMaterializations, prepare};
use crate::exec_pump::{process_cleanup_diagnostic, pump};
use crate::exec_validation::validate;
use crate::model_verbosity::CodexModelVerbosity;
use crate::process_close::{AppServerTask, close_budget, force_cleanup};
use crate::selection::{classify_exec_plan, codex_exec_claim};
use std::sync::Arc;
use swallowtail_core::{
    AdapterId, AdapterIdentity, AdapterVersion, DriverDescriptor, DriverRole, ExecutionLayer,
    HostServiceKind, IntegrationFamilyId, OperationShape, PreflightPlan, SafeDiagnostic,
    TransportFamilyId,
};
use swallowtail_runtime::{
    BoxFuture, ControlPriority, Controlled, DeadlineObservation, EnvironmentRef, ExecutableRef,
    HostServices, ProcessHandle, ProcessInputChunk, ProcessRequest, RunHandle, RuntimeEvent,
    RuntimeEventKind, RuntimeFailure, RuntimeRunId, ScopeId, StructuredRunDriver,
    StructuredRunRequest, race_with_controls, runtime_event_channel, terminal_outcome_channel,
};

const EVENT_CAPACITY: usize = 256;

pub(crate) type ExecDeadline = Option<BoxFuture<'static, DeadlineObservation>>;

/// Low-level driver for one-shot Codex exec JSONL runs.
pub struct CodexExecDriver {
    environment: EnvironmentRef,
    model_verbosity: Option<CodexModelVerbosity>,
}

impl CodexExecDriver {
    /// Creates an exec driver using the approved execution environment.
    #[must_use]
    pub const fn new(environment: EnvironmentRef) -> Self {
        Self {
            environment,
            model_verbosity: None,
        }
    }

    /// Selects one closed adapter-local `model_verbosity` value.
    #[must_use]
    pub const fn with_model_verbosity(mut self, verbosity: CodexModelVerbosity) -> Self {
        self.model_verbosity = Some(verbosity);
        self
    }
}

#[must_use]
/// Describes Codex's one-shot exec JSONL route.
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn codex_exec_descriptor() -> DriverDescriptor {
    DriverDescriptor::new(
        AdapterIdentity::new(
            AdapterId::new("swallowtail.codex.exec").expect("static adapter id is valid"),
            AdapterVersion::new(env!("CARGO_PKG_VERSION"))
                .expect("package version is a valid adapter version"),
        ),
        IntegrationFamilyId::new("codex").expect("static family id is valid"),
        TransportFamilyId::new("structured-cli").expect("static transport id is valid"),
    )
    .with_roles([DriverRole::Discovery, DriverRole::StructuredRun])
    .with_execution_layers([ExecutionLayer::HarnessInteraction])
    .with_operation_shapes([OperationShape::StructuredRun])
    .with_required_host_services(
        DriverRole::StructuredRun,
        [HostServiceKind::Task, HostServiceKind::Process],
    )
    .with_required_host_services(
        DriverRole::Discovery,
        [
            HostServiceKind::Task,
            HostServiceKind::Time,
            HostServiceKind::Process,
        ],
    )
    .with_discovery_actions([swallowtail_core::DiscoveryAction::Probe])
    .with_interface_compatibility(codex_exec_claim())
}

impl StructuredRunDriver for CodexExecDriver {
    fn start_run(
        &self,
        plan: PreflightPlan,
        request: StructuredRunRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn RunHandle>, RuntimeFailure>> {
        Box::pin(async move { self.start(plan, request, services).await })
    }
}

impl CodexExecDriver {
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    async fn start(
        &self,
        plan: PreflightPlan,
        request: StructuredRunRequest,
        services: HostServices,
    ) -> Result<Box<dyn RunHandle>, RuntimeFailure> {
        if plan.driver_identity().id().as_str() != "swallowtail.codex.exec" {
            return Err(failure(
                "swallowtail.codex.exec.plan_driver_mismatch",
                "Preflight plan is bound to a different driver",
            ));
        }
        let behavior = classify_exec_plan(&plan)?;
        services.require_execution_host(plan.execution_host_id())?;
        let task_service = services.task().cloned().ok_or_else(|| {
            failure(
                "swallowtail.codex.exec.task_service_missing",
                "Codex exec requires a scoped task service",
            )
        })?;
        let process_service = services.process().cloned().ok_or_else(|| {
            failure(
                "swallowtail.codex.exec.process_service_missing",
                "Codex exec requires a process service",
            )
        })?;
        let model = plan.model_id().ok_or_else(|| {
            failure(
                "swallowtail.codex.exec.model_missing",
                "Codex exec requires a preflight-bound model",
            )
        })?;
        let working_resource = request.working_resource().ok_or_else(|| {
            failure(
                "swallowtail.codex.exec.working_resource_missing",
                "Codex exec requires a working resource",
            )
        })?;
        let scope = ScopeId::new(format!("codex-exec:{}", request.request_id().as_str()))
            .expect("request id produces a non-empty scope id");
        let run_id = RuntimeRunId::new(format!("codex-exec:{}", request.request_id().as_str()))
            .expect("request id produces a non-empty run id");
        let parser = ExecEventParser::for_plan(run_id.clone(), &plan)?;
        let (event_sender, event_stream) = runtime_event_channel(EVENT_CAPACITY)?;
        validate(
            &plan,
            &request,
            &services,
            behavior,
            model,
            self.model_verbosity,
        )?;
        let mut deadline = request.deadline().map(|deadline| {
            services
                .time()
                .expect("validated time service is present")
                .wait_until(deadline)
        });
        let prepared = prepare(
            &request,
            &services,
            &scope,
            model,
            behavior,
            self.model_verbosity,
            &mut deadline,
        )
        .await?;
        let (arguments, materializations) = prepared.into_parts();
        let materializations = SharedExecMaterializations::new(materializations);
        let executable = ExecutableRef::from_instance_target(plan.instance_target_ref());
        let process_request = ProcessRequest::new(executable)
            .with_arguments(arguments)
            .with_environment([self.environment.clone()])
            .with_working_resource(working_resource.clone());
        let process: Arc<dyn ProcessHandle> = match before_deadline(&mut deadline, async {
            process_service.start(scope.clone(), process_request).await
        })
        .await
        {
            Ok(process) => Arc::from(process),
            Err(error) => {
                return Err(error.with_cleanup(materializations.release().await));
            }
        };
        if let Err(error) = write_prompt(process.as_ref(), &request, &mut deadline).await {
            return Err(cleanup_failed_start(
                error,
                process.as_ref(),
                &materializations,
                &services,
            )
            .await);
        }
        if let Err(error) = before_deadline(&mut deadline, async {
            event_sender.send(RuntimeEvent::new(0, RuntimeEventKind::Started))
        })
        .await
        {
            return Err(cleanup_failed_start(
                error,
                process.as_ref(),
                &materializations,
                &services,
            )
            .await);
        }
        let (terminal_sender, terminal_future) = terminal_outcome_channel();
        let cancellation = Arc::new(ProcessCancellation::new(Arc::clone(&process)));
        let task = AppServerTask::spawn(
            task_service,
            scope,
            Box::pin({
                let pump_cancellation = Arc::clone(&cancellation);
                let finish_marker = Arc::clone(&cancellation);
                let process = Arc::clone(&process);
                let materializations = materializations.clone();
                let services = services.clone();
                async move {
                    let outcome = pump(
                        process,
                        event_sender.clone(),
                        pump_cancellation,
                        deadline,
                        materializations,
                        parser,
                        services,
                    )
                    .await;
                    finish_marker.mark_finished();
                    let _ = terminal_sender.complete(outcome);
                    event_sender.mark_terminal();
                }
            }),
        );
        let task = match task {
            Ok(task) => task,
            Err(error) => {
                return Err(cleanup_failed_start(
                    error,
                    process.as_ref(),
                    &materializations,
                    &services,
                )
                .await);
            }
        };
        let budget = close_budget(&services, request.deadline());
        Ok(Box::new(CodexExecRunHandle::new(
            request.request_id().clone(),
            run_id,
            Box::pin(event_stream),
            Box::pin(terminal_future),
            cancellation,
            task,
            budget,
        )))
    }
}

async fn write_prompt(
    process: &dyn ProcessHandle,
    request: &StructuredRunRequest,
    deadline: &mut ExecDeadline,
) -> Result<(), RuntimeFailure> {
    before_deadline(deadline, async {
        process
            .write_stdin(ProcessInputChunk::new(
                request.content().as_str().as_bytes().to_vec(),
            ))
            .await
    })
    .await?;
    before_deadline(deadline, async { process.close_stdin().await }).await
}

pub(crate) async fn before_deadline<T>(
    deadline: &mut ExecDeadline,
    work: impl Future<Output = Result<T, RuntimeFailure>>,
) -> Result<T, RuntimeFailure> {
    match race_with_controls(
        work,
        None,
        deadline.as_mut(),
        ControlPriority::ControlsFirst,
    )
    .await
    {
        Controlled::Completed(result) => result,
        Controlled::Deadline | Controlled::Cancelled => Err(failure(
            "swallowtail.codex.exec.start_timed_out",
            "Codex exec deadline elapsed during startup",
        )),
    }
}

async fn cleanup_failed_start(
    error: RuntimeFailure,
    process: &dyn ProcessHandle,
    materializations: &SharedExecMaterializations,
    services: &HostServices,
) -> RuntimeFailure {
    let process = force_cleanup(process, services, process_cleanup_diagnostic).await;
    error.with_cleanup(process.merge(materializations.release().await))
}

pub(crate) fn failure(code: &'static str, message: impl Into<String>) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}
