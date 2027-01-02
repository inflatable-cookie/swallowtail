//! Ownership of observed tool activity on prepared registered sessions.
//!
//! The scripted peer emits the sidecar's tool events and drives the real
//! courier, so a tool result comes from the kernel and the linked dispatcher.
//! SDK `0.3.337` is the selected pair. No official SDK or provider runs.

use super::{
    CourierBinary, CourierClient, NAMESPACE, OPEN_DEADLINE_TICKS, OpenedRoute, RECONCILE,
    TURN_DEADLINE_TICKS, close_route, courier_binary, schema,
};
use crate::host_id;
use crate::sdk_support::{
    SdkFixtureHost, SdkScenario, cleanup_request, preparation_with_deadline, prepared_session,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::future::ready;
use std::sync::{Arc, Mutex};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkPackageNativePair, ClaudeAgentSdkSessionPreparation,
    ClaudeAgentSdkSessionProfile, prepare_claude_agent_sdk_session,
};
use swallowtail_core::{
    ActivityDisclosure, ActivityKindClass, CapabilityConstraint, ExecutionHostId,
    ObservableActivityProfile, ResourceAccess,
};
use swallowtail_host_local::{LocalHostServices, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    ActivityId, ActivityKind, ActivityLifecyclePhase, ActivityOperationId, ActivityStatus,
    BoxCallbackStream, BoxEventStream, BoxFuture, CallbackExchange, CallbackPayload,
    CallbackRequestKind, CallbackResponse, CallbackResult, CleanupOutcome, Deadline,
    EnvironmentRef, ExecutableRef, HostServices, InteractiveSessionHandle, MonotonicInstant,
    OperationContent, REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION, REGISTERED_TOOL_PROXY_WIRE_TAG,
    RegisteredServerId, RegisteredServerRevision, RegisteredToolAttachment, RegisteredToolBounds,
    RegisteredToolCall, RegisteredToolDeclaration, RegisteredToolDispatchContext,
    RegisteredToolDispatcher, RegisteredToolEffectPosture, RegisteredToolExecutionKind,
    RegisteredToolId, RegisteredToolLimits, RegisteredToolLocalName, RegisteredToolNamespace,
    RegisteredToolOutcome, RegisteredToolPayload, RegisteredToolPreparation,
    RegisteredToolProtocolVersion, RegisteredToolProxyRecipe, RegisteredToolResult,
    RegisteredToolRetryPosture, RegisteredToolSchemaDigest, RegisteredToolSchemaMediaType,
    RegisteredToolSelection, RegisteredToolSnapshot, RegisteredToolSnapshotInput,
    RegisteredToolSource, RegisteredToolSourceId, RegisteredToolTransport,
    RegisteredToolTransportSupport, RequestId, RuntimeEventKind, RuntimeFailure, RuntimeTurnId,
    SessionOptions, TerminalStatus, TurnHandle, TurnRequest, WorkingResourceRef,
    WorkingResourceService,
};
use swallowtail_testkit::{
    ScratchDir, ScriptedAdmissionPort, assert_observable_activity_trace, fixture_admission,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod shipped_sidecar;

const SDK_VERSION: &str = "0.3.337";
const READ_NOTE: &str = "read-note";
const WRITE_TOOL: &str = "mcp__swallowtail-registered-tools__desktop_reconcile";
const READ_TOOL: &str = "mcp__swallowtail-registered-tools__desktop_read-note";

/// Records which registered tools reached the linked host.
#[derive(Default)]
struct EffectDispatcher(Mutex<Vec<String>>);

impl EffectDispatcher {
    fn reached(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

impl RegisteredToolDispatcher for EffectDispatcher {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        _context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        self.0.lock().unwrap().push(call.tool().to_string());
        let payload = RegisteredToolPayload::new(
            RegisteredToolSchemaMediaType::new("application/json").unwrap(),
            br#"{"ok":true}"#.to_vec(),
            call.binding().effective_bounds().max_result_bytes(),
        )
        .unwrap();
        let result = RegisteredToolResult::new(
            payload,
            RegisteredToolSchemaDigest::new("sha256:output").unwrap(),
        );
        Box::pin(ready(Ok(RegisteredToolOutcome::completed(&call, result))))
    }
}

fn registered_id(local_name: &str) -> RegisteredToolId {
    RegisteredToolId::new(
        RegisteredToolNamespace::new(NAMESPACE).unwrap(),
        RegisteredToolLocalName::new(local_name).unwrap(),
    )
}

/// Declares a write and a read tool, and selects only `selected`.
fn registered_preparation(host: &ExecutionHostId, selected: &[&str]) -> RegisteredToolPreparation {
    let executable = ExecutableRef::new("fixture.registered-tool.courier").unwrap();
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").unwrap();
    let protocol =
        RegisteredToolProtocolVersion::new(REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION).unwrap();
    let declarations = [
        (RECONCILE, RegisteredToolEffectPosture::Mutating),
        (READ_NOTE, RegisteredToolEffectPosture::ReadOnly),
    ]
    .map(|(local_name, effect)| {
        RegisteredToolDeclaration::new(
            registered_id(local_name),
            RegisteredToolExecutionKind::Mcp,
            schema("sha256:input"),
            schema("sha256:output"),
            effect,
            RegisteredToolRetryPosture::ConsumerRetryable,
            RegisteredToolBounds::ceiling(),
        )
        .unwrap()
    });
    let snapshot = Arc::new(
        RegisteredToolSnapshot::new(RegisteredToolSnapshotInput {
            server_id: RegisteredServerId::new("desktop.registered-tools").unwrap(),
            revision: RegisteredServerRevision::new("2026-12-27.1").unwrap(),
            execution_host_id: host.clone(),
            declarations: declarations.into(),
            transports: vec![
                RegisteredToolTransportSupport::new(
                    RegisteredToolTransport::PrivateLoopbackHttp,
                    [protocol.clone()],
                )
                .unwrap(),
            ],
            required_services: [].into_iter().collect(),
            credential_references: Vec::new(),
            executable_recipes: vec![executable.clone()],
            environment_recipes: vec![environment.clone()],
            bounds: RegisteredToolBounds::ceiling(),
            source: RegisteredToolSource::new(
                RegisteredToolSourceId::new("desktop.registration.activity").unwrap(),
                MonotonicInstant::from_ticks(1),
            ),
        })
        .unwrap(),
    );
    let selection = RegisteredToolSelection::new(
        Arc::clone(&snapshot),
        selected.iter().map(|local_name| registered_id(local_name)),
        RegisteredToolTransport::PrivateLoopbackHttp,
        protocol,
    )
    .unwrap()
    .with_attachment(RegisteredToolAttachment::MediatedStdioProxy)
    .with_proxy_recipe(
        RegisteredToolProxyRecipe::new(executable, environment, REGISTERED_TOOL_PROXY_WIRE_TAG)
            .unwrap(),
    );
    RegisteredToolPreparation::new(
        snapshot,
        selection,
        fixture_admission(Arc::new(ScriptedAdmissionPort::current())),
        RegisteredToolLimits::ceiling(),
    )
}

enum Shape {
    RegisteredOnly,
    Additive(ClaudeAgentSdkSessionProfile),
}

fn fixture() -> SdkFixtureHost {
    SdkFixtureHost::new(SdkScenario::RegisteredToolStaged)
}

fn fixture_services(local: &LocalHostServices, fixture: &SdkFixtureHost) -> HostServices {
    local
        .services()
        .clone()
        .with_process(Arc::new(fixture.clone()))
        .with_credential(Arc::new(fixture.clone()))
        .with_working_resource(Arc::new(fixture.clone()))
        .with_time(Arc::new(fixture.clone()))
}

fn spawned_courier(fixture: &SdkFixtureHost) -> CourierClient {
    let courier = CourierClient {
        process: fixture
            .spawned_registered_courier()
            .expect("the scripted SDK spawned the declared courier"),
    };
    courier.handshake();
    courier
}

fn courier_host(
    host: &ExecutionHostId,
    fixture: &SdkFixtureHost,
    binary: &CourierBinary,
    dispatcher: Arc<EffectDispatcher>,
) -> LocalHostServices {
    LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(
            ExecutableRef::new("fixture.registered-tool.courier").unwrap(),
            binary.path(),
        )
        .approve_environment(
            EnvironmentRef::new("fixture.registered-tool.environment").unwrap(),
            [("PATH".into(), "/usr/bin".into())],
        )
        .with_registered_tool_dispatcher(dispatcher)
        .with_registered_tool_clock(Arc::new(fixture.clone()))
        .build_services(host.clone())
}

fn open(
    name: &str,
    selected: &[&str],
    shape: Shape,
    dispatcher: Arc<EffectDispatcher>,
) -> (OpenedRoute, ObservableActivityProfile) {
    let host = host_id(name);
    let fixture = fixture();
    let binary = courier_binary();
    let local = courier_host(&host, &fixture, &binary, dispatcher);
    let services = fixture_services(&local, &fixture);
    let prepared = prepare_claude_agent_sdk_session(
        registered_input(host, selected, shape, &local).with_observable_activity_constraints([
            CapabilityConstraint::ObservableActivityKind(ActivityKindClass::ConsumerOwnedTool),
        ]),
        SessionOptions::default(),
    )
    .unwrap();
    let session = block_on(prepared.open_route_session(services.clone())).unwrap_or_else(|error| {
        panic!(
            "registered session did not open: {}\n{}",
            error.diagnostic().code(),
            fixture.courier_evidence()
        )
    });
    (
        OpenedRoute {
            courier: spawned_courier(&fixture),
            session,
            fixture,
            local,
            services,
            _courier_binary: binary,
        },
        prepared.evidence().observable_activity().clone(),
    )
}

fn registered_input(
    host: ExecutionHostId,
    selected: &[&str],
    shape: Shape,
    local: &LocalHostServices,
) -> ClaudeAgentSdkSessionPreparation {
    let registered = registered_preparation(&host, selected);
    let input = preparation_with_deadline(
        host,
        Deadline::at(MonotonicInstant::from_ticks(OPEN_DEADLINE_TICKS)),
    )
    .with_package_native_pair(
        ClaudeAgentSdkPackageNativePair::from_package_version(SDK_VERSION).unwrap(),
    );
    match shape {
        Shape::RegisteredOnly => {
            input.with_registered_only(registered, local.clone(), ResourceAccess::ReadWrite)
        }
        Shape::Additive(profile) => input
            .with_session_profile(profile)
            .with_registered_tools(registered, local.clone()),
    }
    .unwrap()
}

/// One observed tool transition, without the assistant text around it.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    call: String,
    label: String,
    kind: ActivityKind,
    phase: ActivityLifecyclePhase,
    status: ActivityStatus,
}

struct Turn {
    id: RuntimeTurnId,
    handle: Box<dyn TurnHandle>,
    events: BoxEventStream,
    callbacks: CallbackExchange,
    requests: BoxCallbackStream,
    fixture: SdkFixtureHost,
}

impl Turn {
    fn start(
        session: &mut dyn InteractiveSessionHandle,
        services: &HostServices,
        fixture: &SdkFixtureHost,
        id: &str,
    ) -> Self {
        let deadline = Deadline::at(MonotonicInstant::from_ticks(
            OPEN_DEADLINE_TICKS + TURN_DEADLINE_TICKS,
        ));
        Self::start_by(session, services, fixture, id, deadline)
    }

    fn start_by(
        session: &mut dyn InteractiveSessionHandle,
        services: &HostServices,
        fixture: &SdkFixtureHost,
        id: &str,
        deadline: Deadline,
    ) -> Self {
        let id = RuntimeTurnId::new(id).unwrap();
        let request = TurnRequest::new(
            id.clone(),
            OperationContent::new("use the workspace").unwrap(),
        )
        .with_deadline(deadline);
        let handle = block_on(session.start_turn(request, services.clone())).unwrap();
        Self::with_handle(handle, fixture)
    }

    fn with_handle(mut handle: Box<dyn TurnHandle>, fixture: &SdkFixtureHost) -> Self {
        let id = handle.turn_id().clone();
        let events = handle.take_events().unwrap();
        let mut callbacks = handle.take_callbacks().unwrap();
        let requests = callbacks.take_requests().unwrap();
        Self {
            id,
            handle,
            events,
            callbacks,
            requests,
            fixture: fixture.clone(),
        }
    }

    fn opened(opened: &mut OpenedRoute, id: &str) -> Self {
        Self::start(&mut opened.session, &opened.services, &opened.fixture, id)
    }

    fn tool_started(&self, call: &str, name: &str) {
        self.fixture.emit_and_wait_until_dispatched(json!({
            "type": "event", "event": "tool_started", "toolCallId": call, "toolName": name,
        }));
    }

    fn tool_ended(&self, call: &str, failed: bool) {
        self.fixture.emit_and_wait_until_dispatched(json!({
            "type": "event", "event": "tool_ended", "toolCallId": call, "isError": failed,
        }));
    }

    /// Raises `canUseTool` for one tool and answers it as the consumer.
    fn admit(&mut self, callback: &str, name: &str, decision: &str) {
        self.fixture.emit(json!({
            "type": "callback", "id": callback, "callback": "can_use_tool", "toolName": name,
        }));
        self.answer(name, decision);
    }

    /// Answers the next `canUseTool`, which must name exactly `name`.
    fn answer(&mut self, name: &str, decision: &str) {
        let request = self.next_admission(name);
        let payload = serde_json::to_vec(&json!({"decision": decision})).unwrap();
        block_on(self.callbacks.responder().respond(CallbackResponse::new(
            request.callback_id().clone(),
            self.id.clone(),
            CallbackResult::Success(CallbackPayload::new(payload, 4096).unwrap()),
        )))
        .unwrap();
    }

    fn next_admission(&mut self, name: &str) -> swallowtail_runtime::CallbackRequest {
        let request = block_on(self.requests.next()).unwrap().unwrap();
        let CallbackRequestKind::Extension(extension) = request.kind() else {
            panic!("canUseTool is a route-local callback");
        };
        let payload: Value = serde_json::from_slice(extension.payload()).unwrap();
        assert_eq!(payload, json!({"toolName": name}));
        request
    }

    fn end(
        self,
        query: u64,
        interrupted: bool,
        profile: &ObservableActivityProfile,
    ) -> (TerminalStatus, Vec<Seen>) {
        self.fixture.finish_registered_turn(query, interrupted);
        self.settle(Some(profile))
    }

    /// Drains the stream and checks what every tool observation must hold.
    fn settle(
        mut self,
        profile: Option<&ObservableActivityProfile>,
    ) -> (TerminalStatus, Vec<Seen>) {
        let status = block_on(self.handle.take_terminal_outcome().unwrap())
            .status()
            .clone();
        let mut events = Vec::new();
        while let Some(event) = block_on(self.events.next()).transpose().unwrap() {
            events.push(event);
        }
        if let Some(profile) = profile {
            assert_observable_activity_trace(profile, &events);
        }
        let mut seen = Vec::<(ActivityId, Seen)>::new();
        for event in events {
            let RuntimeEventKind::Activity(activity) = event.kind() else {
                continue;
            };
            if activity.kind() == &ActivityKind::AssistantMessage {
                continue;
            }
            assert_eq!(
                activity.operation_id(),
                &ActivityOperationId::Turn(self.id.clone())
            );
            assert_eq!(
                activity.disclosure(),
                ActivityDisclosure::ProviderDisplayContent
            );
            assert!(activity.content().is_none(), "no input or result crosses");
            assert!(activity.correlation().is_none());
            assert!(activity.diagnostic().is_none());
            let call = activity
                .provider_activity_ref()
                .unwrap()
                .as_provider_value()
                .to_owned();
            for (id, earlier) in &seen {
                assert_eq!(
                    id == activity.activity_id(),
                    earlier.call == call,
                    "one provider call keeps one activity id"
                );
            }
            seen.push((
                activity.activity_id().clone(),
                Seen {
                    call,
                    label: activity.label().unwrap().as_str().to_owned(),
                    kind: activity.kind().clone(),
                    phase: activity.phase(),
                    status: activity.status(),
                },
            ));
        }
        assert_eq!(block_on(self.handle.close()), CleanupOutcome::NotApplicable);
        (status, seen.into_iter().map(|(_, seen)| seen).collect())
    }
}

fn started(call: &str, name: &str, kind: ActivityKind) -> Seen {
    Seen {
        call: call.to_owned(),
        label: name.to_owned(),
        kind,
        phase: ActivityLifecyclePhase::Started,
        status: ActivityStatus::InProgress,
    }
}

fn completed(call: &str, name: &str, kind: ActivityKind, status: ActivityStatus) -> Seen {
    Seen {
        phase: ActivityLifecyclePhase::Completed,
        status,
        ..started(call, name, kind)
    }
}

/// Sends the admitted call through the real courier and reports `isError`.
fn call_courier(courier: &CourierClient, id: u64, local_name: &str) -> bool {
    let reply = courier.call_tool_with_id(
        id,
        &registered_id(local_name).to_string(),
        r#"{"path":"workspace/file"}"#,
    );
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["id"], id);
    reply["result"]["isError"].as_bool().unwrap()
}

#[test]
fn registered_only_calls_are_consumer_owned_when_approved_denied_read_and_interleaved() {
    use ActivityKind::ConsumerOwnedTool;
    let dispatcher = Arc::new(EffectDispatcher::default());
    let (mut opened, activity) = open(
        "claude-agent-sdk.fixture.registered-activity",
        &[RECONCILE, READ_NOTE],
        Shape::RegisteredOnly,
        Arc::clone(&dispatcher),
    );
    let wire_open = opened.fixture.inputs().remove(0);
    assert_eq!(wire_open["params"]["expectedSdkVersion"], SDK_VERSION);
    assert_eq!(wire_open["params"]["tools"], json!([WRITE_TOOL, READ_TOOL]));

    let mut turn = Turn::opened(&mut opened, "turn-1");
    turn.tool_started("write", WRITE_TOOL);
    assert!(
        dispatcher.reached().is_empty(),
        "a started activity is not a dispatched call"
    );
    turn.admit("cb-write", WRITE_TOOL, "allow");
    turn.tool_started("read", READ_TOOL);
    turn.admit("cb-read", READ_TOOL, "allow");
    let read_failed = call_courier(&opened.courier, 11, READ_NOTE);
    turn.tool_ended("read", read_failed);
    let write_failed = call_courier(&opened.courier, 12, RECONCILE);
    turn.tool_ended("write", write_failed);

    turn.tool_started("denied", WRITE_TOOL);
    turn.admit("cb-denied", WRITE_TOOL, "deny");
    turn.tool_ended("denied", true);
    let (status, seen) = turn.end(1, false, &activity);

    assert_eq!(status, TerminalStatus::Completed);
    assert_eq!(
        seen,
        [
            started("write", WRITE_TOOL, ConsumerOwnedTool),
            started("read", READ_TOOL, ConsumerOwnedTool),
            completed(
                "read",
                READ_TOOL,
                ConsumerOwnedTool,
                ActivityStatus::Completed
            ),
            completed(
                "write",
                WRITE_TOOL,
                ConsumerOwnedTool,
                ActivityStatus::Completed
            ),
            started("denied", WRITE_TOOL, ConsumerOwnedTool),
            completed(
                "denied",
                WRITE_TOOL,
                ConsumerOwnedTool,
                ActivityStatus::Failed
            ),
        ]
    );
    assert_eq!(
        dispatcher.reached(),
        ["desktop/read-note", "desktop/reconcile"],
        "the denied call had no effect"
    );
    close_route(opened);
}

#[test]
fn native_foreign_and_lookalike_tools_stay_provider_owned_beside_a_registered_tool() {
    use ActivityKind::{ConsumerOwnedTool, ProviderOwnedTool};
    let (mut opened, activity) = open(
        "claude-agent-sdk.fixture.registered-activity-additive",
        &[RECONCILE],
        Shape::Additive(ClaudeAgentSdkSessionProfile::read_only()),
        Arc::default(),
    );
    let turn = Turn::opened(&mut opened, "turn-1");
    let calls = [
        ("registered", WRITE_TOOL, ConsumerOwnedTool),
        ("native", "Read", ProviderOwnedTool),
        ("foreign", "mcp__fixture__search", ProviderOwnedTool),
        // Declared in the same snapshot, but this session did not select it.
        ("unselected", READ_TOOL, ProviderOwnedTool),
        (
            "same-tool-other-server",
            "mcp__fixture__desktop_reconcile",
            ProviderOwnedTool,
        ),
        (
            "longer",
            "mcp__swallowtail-registered-tools__desktop_reconcile-all",
            ProviderOwnedTool,
        ),
        (
            "slash",
            "mcp__swallowtail-registered-tools__desktop/reconcile",
            ProviderOwnedTool,
        ),
        ("bare", "desktop/reconcile", ProviderOwnedTool),
    ];
    for (call, name, _) in &calls {
        turn.tool_started(call, name);
    }
    for (call, _, _) in &calls {
        turn.tool_ended(call, *call == "registered");
    }
    let (_, seen) = turn.end(1, false, &activity);
    let expected = calls
        .iter()
        .map(|(call, name, kind)| started(call, name, kind.clone()))
        .chain(calls.iter().map(|(call, name, kind)| {
            let status = if *call == "registered" {
                ActivityStatus::Failed
            } else {
                ActivityStatus::Completed
            };
            completed(call, name, kind.clone(), status)
        }))
        .collect::<Vec<_>>();
    assert_eq!(seen, expected);
    close_route(opened);
}

#[test]
fn a_session_without_registered_tools_never_reports_consumer_owned_activity() {
    use ActivityKind::ProviderOwnedTool;
    let host = host_id("claude-agent-sdk.fixture.unregistered-activity");
    // This scenario leaves the turn open for the emitted records.
    let fixture = SdkFixtureHost::new(SdkScenario::InterruptRejected);
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .with_registered_tool_clock(Arc::new(fixture.clone()))
        .build_services(host.clone());
    let services = fixture_services(&local, &fixture);
    let prepared = prepared_session(host);
    assert!(prepared.registered_tools().is_none());
    let activity = prepared.evidence().observable_activity();
    assert!(
        activity
            .kind(ActivityKindClass::ConsumerOwnedTool)
            .is_none()
    );
    let mut session = block_on(prepared.open_route_session(services.clone())).unwrap();
    let turn = Turn::start(&mut session, &services, &fixture, "turn-1");
    turn.tool_started("lookalike", WRITE_TOOL);
    turn.tool_ended("lookalike", false);
    let (_, seen) = turn.end(1, false, activity);
    assert_eq!(
        seen,
        [
            started("lookalike", WRITE_TOOL, ProviderOwnedTool),
            completed(
                "lookalike",
                WRITE_TOOL,
                ProviderOwnedTool,
                ActivityStatus::Completed
            ),
        ]
    );
    let _ = block_on(Box::new(session).close(cleanup_request(), services));
}

#[test]
fn concurrent_sessions_classify_by_their_own_selection() {
    use ActivityKind::{ConsumerOwnedTool, ProviderOwnedTool};
    let (mut write, write_profile) = open(
        "claude-agent-sdk.fixture.registered-activity-write",
        &[RECONCILE],
        Shape::RegisteredOnly,
        Arc::default(),
    );
    let (mut read, read_profile) = open(
        "claude-agent-sdk.fixture.registered-activity-read",
        &[READ_NOTE],
        Shape::RegisteredOnly,
        Arc::default(),
    );
    let turns = [
        Turn::opened(&mut write, "turn-1"),
        Turn::opened(&mut read, "turn-1"),
    ];
    for turn in &turns {
        turn.tool_started("w", WRITE_TOOL);
        turn.tool_started("r", READ_TOOL);
    }
    let [write_turn, read_turn] = turns;
    let (_, write_seen) = write_turn.end(1, false, &write_profile);
    let (_, read_seen) = read_turn.end(1, false, &read_profile);
    assert_eq!(
        write_seen[..2],
        [
            started("w", WRITE_TOOL, ConsumerOwnedTool),
            started("r", READ_TOOL, ProviderOwnedTool),
        ]
    );
    assert_eq!(
        read_seen[..2],
        [
            started("w", WRITE_TOOL, ProviderOwnedTool),
            started("r", READ_TOOL, ConsumerOwnedTool),
        ]
    );
    close_route(write);
    close_route(read);
}

#[test]
fn an_interrupted_registered_call_settles_cancelled_and_the_next_turn_starts_clean() {
    use ActivityKind::ConsumerOwnedTool;
    let (mut opened, activity) = open(
        "claude-agent-sdk.fixture.registered-activity-interrupt",
        &[RECONCILE],
        Shape::RegisteredOnly,
        Arc::default(),
    );
    let turn = Turn::opened(&mut opened, "turn-1");
    turn.tool_started("shared-id", WRITE_TOOL);
    block_on(turn.handle.cancellation().request()).unwrap();
    let (status, seen) = turn.end(1, true, &activity);
    assert_eq!(status, TerminalStatus::Cancelled);
    assert_eq!(
        seen,
        [
            started("shared-id", WRITE_TOOL, ConsumerOwnedTool),
            completed(
                "shared-id",
                WRITE_TOOL,
                ConsumerOwnedTool,
                ActivityStatus::Cancelled
            ),
        ]
    );

    let turn = Turn::opened(&mut opened, "turn-2");
    turn.tool_started("shared-id", WRITE_TOOL);
    turn.tool_ended("shared-id", false);
    let (status, seen) = turn.end(2, false, &activity);
    assert_eq!(status, TerminalStatus::Completed);
    assert_eq!(
        seen,
        [
            started("shared-id", WRITE_TOOL, ConsumerOwnedTool),
            completed(
                "shared-id",
                WRITE_TOOL,
                ConsumerOwnedTool,
                ActivityStatus::Completed
            ),
        ]
    );
    close_route(opened);
}

#[test]
fn a_failed_connection_reports_the_turn_and_invents_no_registered_completion() {
    let (mut opened, _) = open(
        "claude-agent-sdk.fixture.registered-activity-failed",
        &[RECONCILE],
        Shape::RegisteredOnly,
        Arc::default(),
    );
    let turn = Turn::opened(&mut opened, "turn-1");
    turn.tool_started("write", WRITE_TOOL);
    opened
        .fixture
        .emit(json!({"type": "event", "event": "usage_report"}));
    let (status, seen) = turn.settle(None);
    assert!(matches!(status, TerminalStatus::RuntimeFailed(_)));
    assert_eq!(
        seen,
        [started(
            "write",
            WRITE_TOOL,
            ActivityKind::ConsumerOwnedTool
        )]
    );
    close_route(opened);
}

#[test]
fn a_resumed_session_classifies_with_its_own_fresh_carrier() {
    use ActivityKind::ConsumerOwnedTool;
    let scratch = ScratchDir::new("claude-registered-activity-resume");
    let host = host_id("claude-agent-sdk.fixture.registered-activity-resume");
    let workspace: Arc<dyn WorkingResourceService> = Arc::new(
        LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_working_resource(
                WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
                scratch.path(),
            )
            .build(),
    );
    let peer = || {
        fixture()
            .attesting_empty_owned_tree()
            .with_session_id("session-activity")
    };
    let seed_fixture = peer();
    let binary = courier_binary();
    let local = courier_host(&host, &seed_fixture, &binary, Arc::default());
    let services = |fixture: &SdkFixtureHost| {
        fixture_services(&local, fixture).with_working_resource(Arc::clone(&workspace))
    };
    let input = || {
        registered_input(
            host.clone(),
            &[RECONCILE],
            Shape::Additive(super::opt_in_resume::opt_in_profile()),
            &local,
        )
    };
    let prepared = prepare_claude_agent_sdk_session(input(), SessionOptions::default()).unwrap();

    let seed_services = services(&seed_fixture);
    let mut seed = block_on(prepared.open_route_session(seed_services.clone())).unwrap();
    let (_, seen) = Turn::start(&mut seed, &seed_services, &seed_fixture, "seed").end(
        1,
        false,
        prepared.evidence().observable_activity(),
    );
    assert!(seen.is_empty());
    let binding = seed.resume_binding().unwrap().clone();
    assert_eq!(
        block_on(Box::new(seed).close(cleanup_request(), seed_services)),
        CleanupOutcome::Clean
    );

    let fixture = peer();
    let resumed_services = services(&fixture);
    let successor = prepare_claude_agent_sdk_session(
        input().with_observable_activity_constraints([
            CapabilityConstraint::ObservableActivityKind(ActivityKindClass::ConsumerOwnedTool),
        ]),
        SessionOptions::default(),
    )
    .unwrap();
    assert_eq!(successor.plan(), prepared.plan());
    let mut resumed = block_on(
        successor
            .resume_session(
                RequestId::new("resumed").unwrap(),
                binding,
                resumed_services.clone(),
            )
            .unwrap(),
    )
    .unwrap();
    let turn = Turn::start(&mut resumed, &resumed_services, &fixture, "resumed-turn");
    turn.tool_started("write", WRITE_TOOL);
    turn.tool_started("native", "Read");
    turn.tool_ended("write", false);
    turn.tool_ended("native", false);
    let (_, seen) = turn.end(1, false, successor.evidence().observable_activity());
    assert_eq!(
        seen.iter()
            .map(|seen| (seen.call.as_str(), &seen.kind))
            .collect::<Vec<_>>(),
        [
            ("write", &ConsumerOwnedTool),
            ("native", &ActivityKind::ProviderOwnedTool),
            ("write", &ConsumerOwnedTool),
            ("native", &ActivityKind::ProviderOwnedTool),
        ]
    );
    assert_eq!(
        block_on(Box::new(resumed).close(cleanup_request(), resumed_services)),
        CleanupOutcome::Clean
    );
}
