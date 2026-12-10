use crate::exec::{ExecDeadline, before_deadline};
use crate::model_verbosity::CodexModelVerbosity;
use crate::selection::CodexExecBehavior;
use std::sync::Arc;
use std::sync::Mutex;
use swallowtail_core::ModelId;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::{
    CleanupOutcome, ExternalSearchPolicy, HostServices, RuntimeFailure, ScopeId,
    SharedAttachmentMaterialization, SharedSchemaMaterialization, StructuredRunRequest,
    materialize_attachment_file, materialize_schema_file,
};

pub(crate) struct PreparedExecInput {
    arguments: Vec<String>,
    materializations: ExecMaterializations,
}

impl PreparedExecInput {
    pub(crate) fn into_parts(self) -> (Vec<String>, ExecMaterializations) {
        (self.arguments, self.materializations)
    }
}

#[derive(Default)]
pub(crate) struct ExecMaterializations {
    attachments: Vec<SharedAttachmentMaterialization>,
    schema: Option<SharedSchemaMaterialization>,
}

#[derive(Clone)]
pub(crate) struct SharedExecMaterializations(Arc<Mutex<Option<ExecMaterializations>>>);

impl SharedExecMaterializations {
    pub(crate) fn new(materializations: ExecMaterializations) -> Self {
        Self(Arc::new(Mutex::new(Some(materializations))))
    }

    pub(crate) async fn release(&self) -> CleanupOutcome {
        let materializations = self.0.lock_unpoisoned().take();
        match materializations {
            Some(materializations) => materializations.release().await,
            None => CleanupOutcome::NotApplicable,
        }
    }
}

impl ExecMaterializations {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) async fn release(self) -> CleanupOutcome {
        let mut cleanup = CleanupOutcome::Clean;
        if let Some(schema) = self.schema {
            cleanup = CleanupOutcome::merge(cleanup, schema.release().await);
        }
        for attachment in self.attachments.into_iter().rev() {
            cleanup = CleanupOutcome::merge(cleanup, attachment.release().await);
        }
        cleanup
    }
}

pub(crate) async fn prepare(
    request: &StructuredRunRequest,
    services: &HostServices,
    scope: &ScopeId,
    model: &ModelId,
    behavior: CodexExecBehavior,
    model_verbosity: Option<CodexModelVerbosity>,
    deadline: &mut ExecDeadline,
) -> Result<PreparedExecInput, RuntimeFailure> {
    let mut materializations = ExecMaterializations::new();
    let mut arguments = base_arguments(model, request, behavior);

    if let Some(mode) = request.policy().reasoning_mode() {
        arguments.extend([
            "--config".to_owned(),
            config_string("model_reasoning_effort", mode.as_str()),
        ]);
    }

    if let Some(verbosity) = model_verbosity {
        arguments.extend([
            "--config".to_owned(),
            config_string("model_verbosity", verbosity.as_str()),
        ]);
    }

    for descriptor in request.attachments() {
        let (file, lease) = match before_deadline(deadline, async {
            materialize_attachment_file(services, scope.clone(), descriptor.clone()).await
        })
        .await
        {
            Ok(materialized) => materialized,
            Err(error) => {
                return Err(error.with_cleanup(materializations.release().await));
            }
        };
        arguments.extend(["--image".to_owned(), file.as_driver_value().to_owned()]);
        materializations.attachments.push(lease);
    }

    if let Some(output) = request.structured_output() {
        let (file, lease) = match before_deadline(deadline, async {
            materialize_schema_file(services, scope.clone(), output.document().clone()).await
        })
        .await
        {
            Ok(materialized) => materialized,
            Err(error) => {
                return Err(error.with_cleanup(materializations.release().await));
            }
        };
        arguments.extend([
            "--output-schema".to_owned(),
            file.as_driver_value().to_owned(),
        ]);
        materializations.schema = Some(lease);
    }

    arguments.push("-".to_owned());
    Ok(PreparedExecInput {
        arguments,
        materializations,
    })
}

fn base_arguments(
    model: &ModelId,
    request: &StructuredRunRequest,
    behavior: CodexExecBehavior,
) -> Vec<String> {
    let mut arguments = vec!["exec".to_owned(), "--json".to_owned()];
    if matches!(
        behavior,
        CodexExecBehavior::EphemeralAmbient | CodexExecBehavior::EphemeralSuppressed
    ) {
        arguments.push("--ephemeral".to_owned());
    }
    arguments.extend(["--color".to_owned(), "never".to_owned()]);
    if behavior == CodexExecBehavior::EphemeralSuppressed {
        arguments.extend([
            "--ignore-user-config".to_owned(),
            "--ignore-rules".to_owned(),
        ]);
    }
    arguments.extend([
        "--skip-git-repo-check".to_owned(),
        "--sandbox".to_owned(),
        "read-only".to_owned(),
        "--model".to_owned(),
        model.as_str().to_owned(),
        "--config".to_owned(),
        config_string("approval_policy", "never"),
        "--config".to_owned(),
        config_string("shell_environment_policy.inherit", "none"),
        "--config".to_owned(),
        "hide_agent_reasoning=false".to_owned(),
        "--config".to_owned(),
        "show_raw_agent_reasoning=false".to_owned(),
        "--config".to_owned(),
        search_config(request.policy().external_search(), behavior),
    ]);
    arguments
}

fn search_config(policy: ExternalSearchPolicy, behavior: CodexExecBehavior) -> String {
    match behavior {
        CodexExecBehavior::RetainedBooleanSearch => format!(
            "features.web_search_request={}",
            policy == ExternalSearchPolicy::Enabled
        ),
        _ => config_string(
            "web_search",
            match policy {
                ExternalSearchPolicy::Disabled => "disabled",
                ExternalSearchPolicy::Enabled => "live",
            },
        ),
    }
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn config_string(key: &str, value: &str) -> String {
    let encoded = serde_json::to_string(value).expect("a string always serializes");
    format!("{key}={encoded}")
}

#[cfg(test)]
mod tests {
    use super::prepare;
    use crate::selection::CodexExecBehavior;
    use futures_executor::block_on;
    use std::future::{Future, poll_fn};
    use std::pin::pin;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Poll;
    use swallowtail_core::{ExecutionHostId, ModelId, SafeDiagnostic};
    use swallowtail_runtime::{
        AttachmentDescriptor, AttachmentFileLease, AttachmentRef, AttachmentRole,
        AttachmentService, BoxFuture, CleanupOutcome, ExternalNetworkPolicy, ExternalSearchPolicy,
        HostServices, MaterializedFileRef, OneShotSignal, OperationContent, OperationPolicy,
        ProviderExecutionPolicy, ProviderRecoveryPolicy, ProviderRetentionPolicy, RequestId,
        RuntimeFailure, SchemaDocument, SchemaFileLease, SchemaService, ScopeId,
        StreamReattachmentPolicy, StructuredOutputDescriptor, StructuredRunRequest,
    };
    use swallowtail_testkit::FakeTaskService;

    #[derive(Default)]
    struct LeaseCounts {
        materializations: AtomicUsize,
        releases: AtomicUsize,
    }

    struct GatedAttachmentService {
        counts: Arc<LeaseCounts>,
        gate_after: usize,
        pending_started: Option<Arc<OneShotSignal>>,
        acquire_gate: Option<Arc<OneShotSignal>>,
        first_released: Option<Arc<OneShotSignal>>,
        release_started: Option<Arc<OneShotSignal>>,
        release_gate: Option<Arc<OneShotSignal>>,
    }

    impl AttachmentService for GatedAttachmentService {
        fn materialize_file(
            &self,
            scope: ScopeId,
            descriptor: AttachmentDescriptor,
        ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
            let index = self.counts.materializations.fetch_add(1, Ordering::SeqCst) + 1;
            let gate = (index >= self.gate_after)
                .then(|| self.acquire_gate.clone())
                .flatten();
            let started = (index >= self.gate_after)
                .then(|| self.pending_started.clone())
                .flatten();
            let reference = descriptor.reference().clone();
            Box::pin(async move {
                if let Some(started) = started {
                    started.trigger();
                }
                if let Some(gate) = gate {
                    gate.future().await;
                }
                Ok(AttachmentFileLease::operation_scoped(
                    scope,
                    reference,
                    MaterializedFileRef::new(format!("/private/exec/attachment-{index}.png"))
                        .expect("fixture path is valid"),
                ))
            })
        }

        fn release_file(&self, _lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
            let counts = Arc::clone(&self.counts);
            let first_released = self.first_released.clone();
            let release_started = self.release_started.clone();
            let release_gate = self.release_gate.clone();
            Box::pin(async move {
                if let Some(release_started) = release_started {
                    release_started.trigger();
                }
                if let Some(release_gate) = release_gate {
                    release_gate.future().await;
                }
                if counts.releases.fetch_add(1, Ordering::SeqCst) == 0
                    && let Some(first_released) = first_released
                {
                    first_released.trigger();
                }
                CleanupOutcome::Clean
            })
        }
    }

    struct GatedSchemaService {
        counts: Arc<LeaseCounts>,
        pending_started: Option<Arc<OneShotSignal>>,
        acquire_gate: Option<Arc<OneShotSignal>>,
        fail: bool,
    }

    impl SchemaService for GatedSchemaService {
        fn materialize_file(
            &self,
            scope: ScopeId,
            _document: SchemaDocument,
        ) -> BoxFuture<'static, Result<SchemaFileLease, RuntimeFailure>> {
            self.counts.materializations.fetch_add(1, Ordering::SeqCst);
            let started = self.pending_started.clone();
            let gate = self.acquire_gate.clone();
            let fail = self.fail;
            Box::pin(async move {
                if let Some(started) = started {
                    started.trigger();
                }
                if let Some(gate) = gate {
                    gate.future().await;
                }
                if fail {
                    return Err(RuntimeFailure::new(SafeDiagnostic::new(
                        "test.schema_failed",
                        "schema materialization failed",
                    )));
                }
                Ok(SchemaFileLease::operation_scoped(
                    scope,
                    MaterializedFileRef::new("/private/exec/schema.json")
                        .expect("fixture path is valid"),
                ))
            })
        }

        fn release_file(&self, _lease: SchemaFileLease) -> BoxFuture<'static, CleanupOutcome> {
            let counts = Arc::clone(&self.counts);
            Box::pin(async move {
                counts.releases.fetch_add(1, Ordering::SeqCst);
                CleanupOutcome::Clean
            })
        }
    }

    fn scope() -> ScopeId {
        ScopeId::new("codex-exec-input-test").expect("scope id is valid")
    }

    fn model() -> ModelId {
        ModelId::new("gpt-5.4-mini").expect("model id is valid")
    }

    fn attachment(name: &str) -> AttachmentDescriptor {
        AttachmentDescriptor::new(
            AttachmentRef::new(name).expect("attachment ref is valid"),
            "image/png",
            AttachmentRole::Input,
        )
        .expect("attachment descriptor is valid")
    }

    fn schema() -> StructuredOutputDescriptor {
        StructuredOutputDescriptor::new(
            SchemaDocument::inline(br#"{"type":"object"}"#.to_vec(), 1024)
                .expect("schema is bounded"),
            "application/schema+json",
            "json-schema-2020-12",
        )
        .expect("structured output is valid")
    }

    fn base_request(id: &str) -> StructuredRunRequest {
        let policy = OperationPolicy::new(
            ExternalNetworkPolicy::Denied,
            ExternalSearchPolicy::Disabled,
        )
        .expect("policy is valid")
        .with_provider_execution(ProviderExecutionPolicy::Attached)
        .with_provider_recovery(ProviderRecoveryPolicy::Prohibited)
        .with_provider_retention(ProviderRetentionPolicy::Prohibited)
        .with_stream_reattachment(StreamReattachmentPolicy::Disabled);
        StructuredRunRequest::new(
            RequestId::new(id).expect("request id is valid"),
            OperationContent::new("prompt").expect("content is valid"),
            policy,
        )
    }

    fn wait_until_signal<F>(future: &mut std::pin::Pin<Box<F>>, signal: &Arc<OneShotSignal>)
    where
        F: Future + ?Sized,
    {
        let mut signal_wait = pin!(signal.future());
        block_on(poll_fn(|context| {
            let _ = future.as_mut().poll(context);
            if signal_wait.as_mut().poll(context).is_ready() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }));
    }

    #[test]
    fn dropping_prepare_while_schema_is_pending_releases_acquired_attachment() {
        let host_id = ExecutionHostId::new("codex.exec.input.test").expect("host id is valid");
        let tasks = Arc::new(FakeTaskService::threaded().with_execution_host(host_id.clone()));
        let attachment_counts = Arc::new(LeaseCounts::default());
        let schema_counts = Arc::new(LeaseCounts::default());
        let first_released = OneShotSignal::new();
        let schema_started = OneShotSignal::new();
        let schema_gate = OneShotSignal::new();
        let services = HostServices::new(host_id)
            .with_task(tasks.clone())
            .with_attachment(Arc::new(GatedAttachmentService {
                counts: Arc::clone(&attachment_counts),
                gate_after: usize::MAX,
                pending_started: None,
                acquire_gate: None,
                first_released: Some(Arc::clone(&first_released)),
                release_started: None,
                release_gate: None,
            }))
            .with_schema(Arc::new(GatedSchemaService {
                counts: Arc::clone(&schema_counts),
                pending_started: Some(Arc::clone(&schema_started)),
                acquire_gate: Some(Arc::clone(&schema_gate)),
                fail: false,
            }));
        let request = base_request("drop-on-schema")
            .with_attachments([attachment("img-1")])
            .with_structured_output(schema());
        let mut deadline = None;
        let model = model();
        let scope = scope();

        let mut preparation = Box::pin(prepare(
            &request,
            &services,
            &scope,
            &model,
            CodexExecBehavior::EphemeralSuppressed,
            None,
            &mut deadline,
        ));
        wait_until_signal(&mut preparation, &schema_started);
        assert_eq!(attachment_counts.materializations.load(Ordering::SeqCst), 1);
        assert_eq!(schema_counts.materializations.load(Ordering::SeqCst), 1);

        drop(preparation);
        block_on(first_released.future());
        assert_eq!(attachment_counts.releases.load(Ordering::SeqCst), 1);

        schema_gate.trigger();
        tasks.reap_wait_all();
        assert_eq!(tasks.relinquished_count(), 2);
        assert_eq!(schema_counts.releases.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn dropping_prepare_while_later_attachment_is_pending_releases_first_lease() {
        let host_id = ExecutionHostId::new("codex.exec.input.test").expect("host id is valid");
        let tasks = Arc::new(FakeTaskService::threaded().with_execution_host(host_id.clone()));
        let attachment_counts = Arc::new(LeaseCounts::default());
        let first_released = OneShotSignal::new();
        let second_started = OneShotSignal::new();
        let second_gate = OneShotSignal::new();
        let services = HostServices::new(host_id)
            .with_task(tasks.clone())
            .with_attachment(Arc::new(GatedAttachmentService {
                counts: Arc::clone(&attachment_counts),
                gate_after: 2,
                pending_started: Some(Arc::clone(&second_started)),
                acquire_gate: Some(Arc::clone(&second_gate)),
                first_released: Some(Arc::clone(&first_released)),
                release_started: None,
                release_gate: None,
            }));
        let request = base_request("drop-on-second-attachment")
            .with_attachments([attachment("img-1"), attachment("img-2")]);
        let mut deadline = None;
        let model = model();
        let scope = scope();

        let mut preparation = Box::pin(prepare(
            &request,
            &services,
            &scope,
            &model,
            CodexExecBehavior::EphemeralSuppressed,
            None,
            &mut deadline,
        ));
        wait_until_signal(&mut preparation, &second_started);
        assert_eq!(attachment_counts.materializations.load(Ordering::SeqCst), 2);

        drop(preparation);
        block_on(first_released.future());
        assert_eq!(attachment_counts.releases.load(Ordering::SeqCst), 1);

        second_gate.trigger();
        tasks.reap_wait_all();
        assert_eq!(tasks.relinquished_count(), 2);
        assert_eq!(attachment_counts.releases.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn dropping_prepare_during_error_cleanup_leaves_release_with_host() {
        let host_id = ExecutionHostId::new("codex.exec.input.test").expect("host id is valid");
        let tasks = Arc::new(FakeTaskService::threaded().with_execution_host(host_id.clone()));
        let attachment_counts = Arc::new(LeaseCounts::default());
        let schema_counts = Arc::new(LeaseCounts::default());
        let release_started = OneShotSignal::new();
        let release_gate = OneShotSignal::new();
        let services = HostServices::new(host_id)
            .with_task(tasks.clone())
            .with_attachment(Arc::new(GatedAttachmentService {
                counts: Arc::clone(&attachment_counts),
                gate_after: usize::MAX,
                pending_started: None,
                acquire_gate: None,
                first_released: None,
                release_started: Some(Arc::clone(&release_started)),
                release_gate: Some(Arc::clone(&release_gate)),
            }))
            .with_schema(Arc::new(GatedSchemaService {
                counts: Arc::clone(&schema_counts),
                pending_started: None,
                acquire_gate: None,
                fail: true,
            }));
        let request = base_request("drop-on-cleanup")
            .with_attachments([attachment("img-1")])
            .with_structured_output(schema());
        let mut deadline = None;
        let model = model();
        let scope = scope();

        let mut preparation = Box::pin(prepare(
            &request,
            &services,
            &scope,
            &model,
            CodexExecBehavior::EphemeralSuppressed,
            None,
            &mut deadline,
        ));
        wait_until_signal(&mut preparation, &release_started);
        assert_eq!(attachment_counts.releases.load(Ordering::SeqCst), 0);

        drop(preparation);
        release_gate.trigger();
        tasks.reap_wait_all();
        assert_eq!(tasks.relinquished_count(), 1);
        assert_eq!(attachment_counts.releases.load(Ordering::SeqCst), 1);
    }
}
