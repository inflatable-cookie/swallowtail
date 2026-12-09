//! Consumer call shapes for the consumer proof (`effigy proof:consumers`).
//!
//! Each case repeats one consumer's exact call sequence against fakes, where
//! the consumer has no provider-free test of its own for that behaviour:
//! Soundcheck's `codex.exec` schema run and cancellation
//! (`src-tauri/src/swallowtail_codex/run.rs`), and Bovine Desktop's
//! `codex.app-server` persisted binding restore (`src/agent/route.rs`). Keep a
//! case in step with its consumer; config/consumer-proof.json pins the
//! revisions.

use super::*;
use futures_util::StreamExt;
use swallowtail_core::{
    CredentialMechanism, EndpointAudience, EntitlementMetering, FilesystemBoundary,
    HarnessIsolation,
};
use swallowtail_runtime::{
    CancellationAcknowledgement, PersistedSessionResumeBinding, ScopeId, SessionResumeBinding,
    TerminalStatus,
};

const SOUNDCHECK_SCHEMA: &[u8] =
    br#"{"type":"object","properties":{"primary_function_id":{"type":"string"}}}"#;
const SCHEMA_MAX_BYTES: usize = 1024 * 1024;

/// Soundcheck `preparation::prepare`: caller-asserted interactive OAuth
/// access on the structured exec driver.
fn soundcheck_prepared_exec() -> swallowtail_adapter_codex::CodexPreparedIntegration {
    let access_id = AccessProfileId::new("soundcheck.codex.oauth").unwrap();
    let profile = AccessProfile::new(
        access_id.clone(),
        CredentialMechanism::InteractiveOauth,
        EntitlementMetering::SubscriptionAllowance,
        EndpointAudience::new("codex").unwrap(),
        SupportAuthority::ProviderSupported,
    );
    let status = AccessStatus::new(
        access_id,
        CredentialState::Ready,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::ProviderSupported,
    );
    let input = CodexPreparationInput::new(
        CodexPreparedDriver::StructuredExec,
        ConfiguredInstanceId::new("soundcheck.codex.exec").unwrap(),
        InstanceRevision::new("1").unwrap(),
        ExecutionHostId::new("host.local").unwrap(),
        InstalledExecutableTarget::new(
            ExecutableRef::new("soundcheck.codex").unwrap(),
            InterfaceVersionAxis::new(CODEX_CLI_AXIS).unwrap(),
        ),
        EnvironmentRef::new("soundcheck.codex.environment").unwrap(),
        profile,
        PreparedAccessEvidence::caller_asserted(status),
    );
    let probe = CodexPreparationProbe::new(
        RequestId::new("soundcheck-exec-preparation").unwrap(),
        ScopeId::new("soundcheck-exec-preparation").unwrap(),
        Deadline::at(MonotonicInstant::from_ticks(100)),
        DiscoveryCancellation::new(),
    );
    // Soundcheck prepares on its full local host composition.
    let (process, _) = FakeProcessService::completed("codex-cli 0.145.0\n");
    let services = host_services_with(
        process,
        &RecordingHostServices::default(),
        [
            HostServiceKind::Attachment,
            HostServiceKind::Schema,
            HostServiceKind::Network,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_time(Arc::new(swallowtail_testkit::FakeClock::default()));
    block_on(prepare_codex(input, probe, services)).expect("Soundcheck exec prepares")
}

/// Soundcheck `run_structured`: schema, screenshot, reasoning, deadline and
/// search, all bound before the run starts.
fn soundcheck_profile(request: &str) -> CodexExecProfileInput {
    let attachment = AttachmentDescriptor::new(
        AttachmentRef::new("soundcheck.plugin-screenshot").unwrap(),
        "image/png",
        AttachmentRole::Input,
    )
    .unwrap()
    .with_known_length(13);
    CodexExecProfileInput::new(
        RequestId::new(request).unwrap(),
        OperationContent::new("classify this plugin").unwrap(),
        CodexModelSelection::new(
            ModelRouteId::new("soundcheck.codex.model-route").unwrap(),
            ModelRouteRevision::new("1").unwrap(),
            ModelId::new("gpt-5.6-luna").unwrap(),
        ),
        working_resource(),
        ExternalNetworkPolicy::HostApproved,
        ExternalSearchPolicy::Enabled,
    )
    .with_reasoning_mode(ReasoningMode::new("medium").unwrap())
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(1_000_000)))
    .with_structured_output(
        StructuredOutputDescriptor::new(
            SchemaDocument::inline(SOUNDCHECK_SCHEMA.to_vec(), SCHEMA_MAX_BYTES).unwrap(),
            "application/schema+json",
            "json-schema-2020-12",
        )
        .unwrap(),
    )
    .with_attachments([attachment])
}

fn soundcheck_run_services(
    process: Arc<dyn swallowtail_runtime::ProcessService>,
    recording: &RecordingHostServices,
) -> swallowtail_runtime::HostServices {
    host_services_with(
        process,
        recording,
        [
            HostServiceKind::Attachment,
            HostServiceKind::Schema,
            HostServiceKind::Network,
        ],
    )
    .with_time(Arc::new(swallowtail_testkit::FakeClock::default()))
}

#[test]
fn soundcheck_schema_exec_completes_with_output_and_clean_cleanup() {
    let recording = RecordingHostServices::default();
    let structured = soundcheck_prepared_exec()
        .prepare_structured_exec(soundcheck_profile("soundcheck-run-complete"))
        .expect("Soundcheck profile prepares");
    assert!(structured.request().structured_output().is_some());
    assert_eq!(structured.request().attachments().len(), 1);

    let (process, state) = FakeProcessService::completed(COMPLETED_JSONL);
    let mut handle = block_on(structured.start_run(soundcheck_run_services(process, &recording)))
        .expect("Soundcheck run starts");
    let mut events = handle.take_events().expect("event channel");
    let terminal = handle.take_terminal_outcome().expect("terminal channel");
    while let Some(event) = block_on(events.next()) {
        event.expect("ordered progress event");
    }
    let terminal = block_on(terminal);
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert!(
        terminal.output().is_some(),
        "Soundcheck decodes this output"
    );
    assert_eq!(block_on(handle.close()), CleanupOutcome::Clean);

    let arguments = state.request().arguments;
    assert!(
        arguments
            .iter()
            .any(|argument| argument == "--output-schema")
    );
    assert!(arguments.iter().any(|argument| argument == "--image"));
    assert!(state.waited());
}

#[test]
fn soundcheck_cancellation_settles_cancelled_and_joins_the_process() {
    let recording = RecordingHostServices::default();
    let structured = soundcheck_prepared_exec()
        .prepare_structured_exec(soundcheck_profile("soundcheck-run-cancel"))
        .expect("Soundcheck profile prepares");
    let (process, state) = FakeProcessService::held_open();
    let mut handle = block_on(structured.start_run(soundcheck_run_services(process, &recording)))
        .expect("Soundcheck run starts");

    // `CodexCancellation::install`/`request`: cancel through the installed
    // handle, then drain events and terminal as the run loop does.
    assert_eq!(
        block_on(handle.cancellation().request()).expect("cancellation is accepted"),
        CancellationAcknowledgement::Requested
    );
    let mut events = handle.take_events().expect("event channel");
    let terminal = handle.take_terminal_outcome().expect("terminal channel");
    while let Some(event) = block_on(events.next()) {
        let _ = event;
    }
    assert_eq!(block_on(terminal).status(), &TerminalStatus::Cancelled);
    assert_eq!(block_on(handle.close()), CleanupOutcome::Clean);
    assert!(state.force_stopped());
    assert!(state.waited());
}

/// Bovine `attach_codex`: developer instructions, reasoning, no open deadline,
/// and the typed user-input exchange.
fn bovine_session_input(request: &str) -> CodexSessionProfileInput {
    let options = SessionOptions::default()
        .with_developer_instructions(OperationContent::new("Do not run Git commands.").unwrap())
        .with_reasoning_mode(ReasoningMode::new("medium").unwrap());
    CodexSessionProfileInput::new(
        RequestId::new(request).unwrap(),
        CodexModelSelection::new(
            ModelRouteId::new("bovine.harness.codex.route").unwrap(),
            ModelRouteRevision::new("1").unwrap(),
            ModelId::new("gpt-5.4-mini").unwrap(),
        ),
        working_resource(),
        None,
        options,
    )
    .with_user_input_exchange()
}

#[test]
fn bovine_persisted_codex_binding_restores_and_resumes_the_same_thread() {
    let recording = RecordingHostServices::default();
    let prepared_app = prepared(CodexPreparedDriver::AppServer, "0.145.0", &recording, false);
    let session = prepared_app
        .prepare_read_only_session(bovine_session_input("bovine-codex-session"))
        .expect("Bovine read-only session prepares");
    // Bovine `admit_enforced_boundary` refuses anything else.
    let policy = session.request().access_policy();
    assert_eq!(
        policy.harness_isolation(),
        Some(HarnessIsolation::ProviderEnforced)
    );
    assert_eq!(
        policy.filesystem_boundary(),
        Some(FilesystemBoundary::WorkingResource)
    );

    let (process, _) = ScriptedAppServer::new(AppServerMode::CompleteTurn);
    let services = host_services(process);
    let handle = block_on(session.open_session(services.clone())).expect("session opens");
    let persisted = handle
        .resume_binding()
        .expect("an opened Codex session carries a resume binding")
        .export_persisted(session.plan())
        .expect("binding exports against its plan");
    // Bovine stores these bytes (hex) and decodes them on the next attach.
    let stored = persisted.as_bytes().to_vec();
    assert_eq!(
        block_on(support::close_session(handle, services)),
        CleanupOutcome::Clean
    );

    let session = prepared_app
        .prepare_read_only_session(bovine_session_input("bovine-codex-reattach"))
        .expect("Bovine read-only session prepares again");
    let persisted = PersistedSessionResumeBinding::from_bytes(stored).expect("stored bytes decode");
    let drifted = swallowtail_runtime::WorkingResourceRef::new("workspace.other").unwrap();
    assert!(
        SessionResumeBinding::restore_persisted(
            &persisted,
            session.plan(),
            &drifted,
            session.request().access_policy(),
        )
        .is_err(),
        "a binding never reattaches to another workspace"
    );
    let binding = SessionResumeBinding::restore_persisted(
        &persisted,
        session.plan(),
        &working_resource(),
        session.request().access_policy(),
    )
    .expect("binding restores against the same prepared plan");

    let (process, state) = ScriptedAppServer::new(AppServerMode::CompleteTurn);
    let services = host_services(process);
    let resumed = block_on(
        session
            .resume_session(
                RequestId::new("bovine-codex-resume").unwrap(),
                binding,
                services.clone(),
            )
            .expect("resume prepares"),
    )
    .expect("resume opens");
    assert!(
        resumed
            .resume_binding()
            .and_then(|binding| binding.export_persisted(session.plan()).ok())
            .is_some(),
        "Bovine re-exports the binding after resume"
    );
    assert_eq!(
        block_on(support::close_session(resumed, services)),
        CleanupOutcome::Clean
    );
    let resume = state
        .messages()
        .into_iter()
        .find(|message| message["method"] == "thread/resume")
        .expect("thread/resume is on the wire");
    assert_eq!(resume["params"]["threadId"], "thread-provider-new");
}
