use crate::support;

use futures_executor::block_on;
use futures_util::StreamExt;
use std::sync::{Arc, Mutex};
use support::{
    FakeProcessService, bind_current_exec_policy, current_exec_policy, host_services,
    host_services_with, plan, plan_with, working_resource,
};
use swallowtail_adapter_codex::CodexExecDriver;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityRequirement, Diagnostic, HostServiceKind,
    ReasoningMode,
};
use swallowtail_runtime::{
    ActivityAssistantPhase, ActivityKind, ActivityLifecyclePhase, AttachmentDescriptor,
    AttachmentRef, AttachmentRole, CancellationAcknowledgement, CleanupOutcome, Deadline,
    DebugObservation, DebugObservationKind, DiagnosticObserver, EnvironmentRef,
    ExternalNetworkPolicy, ExternalSearchPolicy, MonotonicInstant, OperationContent,
    OperationPolicy, RequestId, RuntimeEventKind, SchemaDocument, StructuredOutputDescriptor,
    StructuredRunDriver, StructuredRunRequest, TerminalStatus,
};
use swallowtail_testkit::{RecordedHostCall, RecordingHostServices};

const COMPLETED_JSONL: &str = concat!(
    "{\"type\":\"thread.started\",\"thread_id\":\"private-thread\"}\n",
    "{\"type\":\"turn.started\"}\n",
    "{\"type\":\"item.completed\",\"item\":{\"id\":\"message-1\",\"type\":\"agent_message\",\"text\":\"finished\"}}\n",
    "{\"type\":\"turn.completed\"}\n"
);

#[test]
fn structured_run_translates_request_and_normalizes_jsonl() {
    let (process, state) = FakeProcessService::completed(COMPLETED_JSONL);
    let driver = CodexExecDriver::new(
        EnvironmentRef::new("codex-saved-login").expect("environment is valid"),
    );
    let request = StructuredRunRequest::new(
        RequestId::new("request-1").expect("request id is valid"),
        OperationContent::new("private prompt").expect("content is valid"),
        current_exec_policy(),
    )
    .with_working_resource(working_resource());
    let mut handle =
        block_on(driver.start_run(plan(), request, host_services(process))).expect("run starts");
    let events = block_on(
        handle
            .take_events()
            .expect("event stream is available")
            .collect::<Vec<_>>(),
    );
    let terminal = block_on(
        handle
            .take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    let cleanup = block_on(handle.close());

    assert!(events.iter().all(Result::is_ok));
    let activities = events
        .iter()
        .filter_map(|event| match event.as_ref().ok()?.kind() {
            RuntimeEventKind::Activity(activity) => Some(activity),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(activities.len(), 1);
    assert_eq!(activities[0].kind(), &ActivityKind::AssistantMessage);
    assert_eq!(
        activities[0].assistant_phase(),
        Some(ActivityAssistantPhase::Final)
    );
    assert_eq!(activities[0].phase(), ActivityLifecyclePhase::Completed);
    assert!(activities[0].provider_activity_ref().is_some());
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal.output().map(|content| content.as_str()),
        Some("finished")
    );
    assert_eq!(cleanup, CleanupOutcome::Clean);
    let observed = state.request();
    assert_eq!(observed.executable, "codex-executable");
    assert_eq!(
        observed.arguments,
        [
            "exec",
            "--json",
            "--ephemeral",
            "--color",
            "never",
            "--ignore-user-config",
            "--ignore-rules",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
            "--model",
            "gpt-5.4-mini",
            "--config",
            "approval_policy=\"never\"",
            "--config",
            "shell_environment_policy.inherit=\"none\"",
            "--config",
            "hide_agent_reasoning=false",
            "--config",
            "show_raw_agent_reasoning=false",
            "--config",
            "web_search=\"disabled\"",
            "-"
        ]
    );
    assert_eq!(observed.environments, ["codex-saved-login"]);
    assert_eq!(observed.working_resource.as_deref(), Some("workspace.main"));
    assert_eq!(state.stdin(), b"private prompt");
    assert!(state.stdin_closed());
    assert!(state.waited());
    assert!(!format!("{terminal:?}").contains("finished"));
}

#[test]
fn structured_inputs_use_only_host_materializations_and_explicit_policy() {
    let (process, state) = FakeProcessService::completed(COMPLETED_JSONL);
    let recording = RecordingHostServices::default();
    let reasoning = ReasoningMode::new("low").expect("reasoning mode is valid");
    let capabilities = [
        CapabilityRequirement::new(
            Capability::Attachments,
            [
                CapabilityConstraint::attachment_media_type("image/png")
                    .expect("media type is valid"),
                CapabilityConstraint::AttachmentMaximumBytes(1024),
                CapabilityConstraint::AttachmentMaximumCount(1),
            ],
        ),
        CapabilityRequirement::new(
            Capability::StructuredOutput,
            [CapabilityConstraint::schema_dialect("json-schema-2020-12")
                .expect("schema dialect is valid")],
        ),
        CapabilityRequirement::new(
            Capability::ReasoningSelection,
            [CapabilityConstraint::reasoning_mode(reasoning.clone())],
        ),
        CapabilityRequirement::new(Capability::ExternalSearch, []),
    ];
    let optional_services = [
        HostServiceKind::Attachment,
        HostServiceKind::Schema,
        HostServiceKind::Network,
    ];
    let attachment = AttachmentDescriptor::new(
        AttachmentRef::new("screenshot.main").expect("attachment reference is valid"),
        "image/png",
        AttachmentRole::Input,
    )
    .expect("attachment descriptor is valid")
    .with_known_length(512);
    let schema = StructuredOutputDescriptor::new(
        SchemaDocument::inline(br#"{"type":"object"}"#.to_vec(), 1024).expect("schema is bounded"),
        "application/schema+json",
        "json-schema-2020-12",
    )
    .expect("structured output is valid");
    let policy = bind_current_exec_policy(
        OperationPolicy::new(
            ExternalNetworkPolicy::HostApproved,
            ExternalSearchPolicy::Enabled,
        )
        .expect("search policy is explicit"),
    )
    .with_reasoning_mode(reasoning);
    let request = StructuredRunRequest::new(
        RequestId::new("request-structured").expect("request id is valid"),
        OperationContent::new("private prompt").expect("content is valid"),
        policy,
    )
    .with_working_resource(working_resource())
    .with_attachments([attachment])
    .with_structured_output(schema);
    let mut handle = block_on(driver().start_run(
        plan_with(capabilities, optional_services),
        request,
        host_services_with(process, &recording, optional_services),
    ))
    .expect("structured run starts");
    let terminal = block_on(
        handle
            .take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(block_on(handle.close()), CleanupOutcome::Clean);

    assert_eq!(
        state.request().arguments,
        [
            "exec",
            "--json",
            "--ephemeral",
            "--color",
            "never",
            "--ignore-user-config",
            "--ignore-rules",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
            "--model",
            "gpt-5.4-mini",
            "--config",
            "approval_policy=\"never\"",
            "--config",
            "shell_environment_policy.inherit=\"none\"",
            "--config",
            "hide_agent_reasoning=false",
            "--config",
            "show_raw_agent_reasoning=false",
            "--config",
            "web_search=\"live\"",
            "--config",
            "model_reasoning_effort=\"low\"",
            "--image",
            "/private/recording/attachment.png",
            "--output-schema",
            "/private/recording/schema.json",
            "-"
        ]
    );
    assert_eq!(
        recording.count(RecordedHostCall::AttachmentMaterializeFile),
        1
    );
    assert_eq!(recording.count(RecordedHostCall::AttachmentFileRelease), 1);
    assert_eq!(recording.count(RecordedHostCall::SchemaMaterializeFile), 1);
    assert_eq!(recording.count(RecordedHostCall::SchemaFileRelease), 1);
    assert!(!format!("{terminal:?}").contains("/private/recording"));
}

#[test]
fn unsupported_inputs_fail_before_process_side_effects() {
    let (process, state) = FakeProcessService::completed("");
    let driver = CodexExecDriver::new(
        EnvironmentRef::new("codex-saved-login").expect("environment is valid"),
    );
    let request = StructuredRunRequest::new(
        RequestId::new("request-deadline").expect("request id is valid"),
        OperationContent::new("bounded prompt").expect("content is valid"),
        current_exec_policy(),
    )
    .with_working_resource(working_resource())
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(10)));

    let result = block_on(driver.start_run(plan(), request, host_services(process)));

    assert!(result.is_err());
    assert!(!state.started());

    let request = StructuredRunRequest::new(
        RequestId::new("request-search").expect("request id is valid"),
        OperationContent::new("bounded prompt").expect("content is valid"),
        bind_current_exec_policy(
            OperationPolicy::new(
                ExternalNetworkPolicy::HostApproved,
                ExternalSearchPolicy::Enabled,
            )
            .expect("search policy is explicit"),
        ),
    )
    .with_working_resource(working_resource());
    let (process, state) = FakeProcessService::completed("");
    let result = block_on(driver.start_run(plan(), request, host_services(process)));

    assert!(result.is_err());
    assert!(!state.started());
}

#[test]
fn cancellation_force_stops_and_joins_the_owned_process() {
    let (process, state) = FakeProcessService::held_open();
    let driver = CodexExecDriver::new(
        EnvironmentRef::new("codex-saved-login").expect("environment is valid"),
    );
    let request = StructuredRunRequest::new(
        RequestId::new("request-cancel").expect("request id is valid"),
        OperationContent::new("wait indefinitely").expect("content is valid"),
        current_exec_policy(),
    )
    .with_working_resource(working_resource());
    let mut handle =
        block_on(driver.start_run(plan(), request, host_services(process))).expect("run starts");
    assert_eq!(
        block_on(handle.cancellation().request()).expect("cancellation succeeds"),
        CancellationAcknowledgement::Requested
    );
    assert_eq!(
        block_on(handle.cancellation().request()).expect("repeat cancellation succeeds"),
        CancellationAcknowledgement::AlreadyRequested
    );
    let terminal = block_on(
        handle
            .take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    let cleanup = block_on(handle.close());

    assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert!(state.force_stopped());
    assert!(state.waited());
}

#[test]
fn malformed_jsonl_emits_correlated_debug_observation_when_observer_registered() {
    let (process, _state) = FakeProcessService::completed("not-json\n");
    let observer = Arc::new(CapturingDebugObserver::default());
    let services = host_services(process).with_diagnostic_observer(observer.clone());
    let request = StructuredRunRequest::new(
        RequestId::new("request-malformed-debug").expect("request id is valid"),
        OperationContent::new("private prompt").expect("content is valid"),
        current_exec_policy(),
    )
    .with_working_resource(working_resource());
    let mut handle = block_on(driver().start_run(plan(), request, services)).expect("run starts");
    let terminal = block_on(
        handle
            .take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    let TerminalStatus::RuntimeFailed(diagnostic) = terminal.status() else {
        panic!("malformed jsonl must fail: {:?}", terminal.status());
    };
    assert_eq!(diagnostic.code(), "swallowtail.codex.exec.malformed_jsonl");
    let observations = observer.observations();
    assert!(
        observations.iter().any(|observation| {
            observation.kind() == DebugObservationKind::ProtocolParse
                && observation.correlated_code() == Some("swallowtail.codex.exec.malformed_jsonl")
                && observation.route() == Some("codex.exec")
                && observation.stage() == Some("exec.pump.decode")
        }),
        "expected protocol-parse debug observation, got {observations:?}"
    );
    assert_eq!(block_on(handle.close()), CleanupOutcome::Clean);
}

#[derive(Default)]
struct CapturingDebugObserver {
    observations: Mutex<Vec<DebugObservation>>,
}

impl CapturingDebugObserver {
    fn observations(&self) -> Vec<DebugObservation> {
        self.observations.lock().expect("lock").clone()
    }
}

impl DiagnosticObserver for CapturingDebugObserver {
    fn observe(&self, _diagnostic: &Diagnostic) {}

    fn observe_debug(&self, observation: &DebugObservation) {
        self.observations
            .lock()
            .expect("lock")
            .push(observation.clone());
    }
}

fn driver() -> CodexExecDriver {
    CodexExecDriver::new(EnvironmentRef::new("codex-saved-login").expect("environment is valid"))
}

#[test]
fn semantic_event_overflow_terminates_as_runtime_failed_with_joined_cleanup() {
    // EVENT_CAPACITY = 256:
    // Started (1) + thread.started -> Progress (1) + 254 turn.started -> Progress (254) = 256.
    // The final item.completed overflows.
    let mut jsonl =
        String::from("{\"type\":\"thread.started\",\"thread_id\":\"private-thread\"}\n");
    for _ in 0..254 {
        jsonl.push_str("{\"type\":\"turn.started\"}\n");
    }
    jsonl.push_str(
        "{\"type\":\"item.completed\",\"item\":{\"id\":\"message-1\",\"type\":\"agent_message\",\"text\":\"overflow\"}}\n",
    );
    let (process, state) = FakeProcessService::completed(&jsonl);
    let request = StructuredRunRequest::new(
        RequestId::new("request-overflow").expect("request id is valid"),
        OperationContent::new("private prompt").expect("content is valid"),
        current_exec_policy(),
    )
    .with_working_resource(working_resource());
    let mut handle =
        block_on(driver().start_run(plan(), request, host_services(process))).expect("run starts");
    let events = handle.take_events().expect("event stream is available");
    let terminal = handle
        .take_terminal_outcome()
        .expect("terminal outcome is available");
    let observed = block_on(
        swallowtail_testkit::assert_semantic_event_overflow_conformance(
            events,
            terminal,
            handle.close(),
            256,
        ),
    );
    assert_eq!(observed.terminal().cleanup(), &CleanupOutcome::Clean);
    assert!(state.waited());
}
