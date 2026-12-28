use futures_executor::block_on;
use std::future::ready;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Poll, Waker};
use std::time::Duration;
use swallowtail_core::{ConfiguredInstanceId, ExecutionHostId, WatcherCleanupCause};
use swallowtail_host_local::wire::{
    REGISTERED_TOOL_PROXY_HTTP_PATH, REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES,
    RegisteredToolProxyRendezvousDocument,
};
use swallowtail_host_local::{
    LocalHostServices, LocalProcessHost, LocalProcessLimits, RegisteredToolProxyLaunch,
};
use swallowtail_runtime::{
    BoxFuture, Deadline, EnvironmentRef, ExecutableRef, ProcessHandle, ProcessInputChunk,
    ProcessOutputStream, ProcessService, REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION,
    RegisteredServerId, RegisteredServerRevision, RegisteredToolAttachment, RegisteredToolBounds,
    RegisteredToolBridgeLease, RegisteredToolCall, RegisteredToolCallId, RegisteredToolCallRequest,
    RegisteredToolDeclaration, RegisteredToolDispatchContext, RegisteredToolDispatcher,
    RegisteredToolEffectPosture, RegisteredToolExecutionKind, RegisteredToolId,
    RegisteredToolLocalName, RegisteredToolNamespace, RegisteredToolOutcome, RegisteredToolPayload,
    RegisteredToolPreparation, RegisteredToolProtocolVersion, RegisteredToolProxyRecipe,
    RegisteredToolResult, RegisteredToolRetryPosture, RegisteredToolSchemaDialect,
    RegisteredToolSchemaDigest, RegisteredToolSchemaDocument, RegisteredToolSchemaMediaType,
    RegisteredToolSchemaNamespace, RegisteredToolSelection, RegisteredToolSnapshot,
    RegisteredToolSnapshotInput, RegisteredToolSource, RegisteredToolSourceId,
    RegisteredToolTransport, RegisteredToolTransportSupport, RuntimeFailure, RuntimeTurnId,
    ScopeId, WATCHER_BRIDGE_MAX_BODY_BYTES, WatcherBridgeOpenRequest,
};

const COURIER: Option<&str> = option_env!("CARGO_BIN_EXE_swallowtail-registered-tool-courier");

struct Dispatcher {
    calls: Arc<AtomicUsize>,
}

struct BlockingDispatcher {
    entered: Arc<std::sync::atomic::AtomicBool>,
    release: Arc<std::sync::atomic::AtomicBool>,
    waker: Arc<std::sync::Mutex<Option<Waker>>>,
}

impl RegisteredToolDispatcher for BlockingDispatcher {
    fn dispatch(
        &self,
        _call: RegisteredToolCall,
        _context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        let entered = Arc::clone(&self.entered);
        let release = Arc::clone(&self.release);
        let waker = Arc::clone(&self.waker);
        Box::pin(std::future::poll_fn(move |context| {
            entered.store(true, Ordering::SeqCst);
            if release.load(Ordering::SeqCst) {
                Poll::Ready(Err(RuntimeFailure::new(
                    swallowtail_core::SafeDiagnostic::new(
                        "fixture.blocking_dispatcher.released",
                        "fixture blocking dispatcher released",
                    ),
                )))
            } else {
                *waker.lock().expect("blocking dispatcher waker lock") =
                    Some(context.waker().clone());
                Poll::Pending
            }
        }))
    }
}

impl BlockingDispatcher {
    fn release(&self) {
        self.release.store(true, Ordering::SeqCst);
        if let Some(waker) = self
            .waker
            .lock()
            .expect("blocking dispatcher waker lock")
            .take()
        {
            waker.wake();
        }
    }
}

#[test]
fn mounted_mediated_attachment_rejects_wrong_kind_snapshot_before_listener() {
    let host_id = ExecutionHostId::new("fixture.host.mediated-stdio-wrong-kind").expect("host id");
    let executable = ExecutableRef::new("fixture.registered-tool.courier").expect("executable");
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").expect("env");
    let snapshot = Arc::new(snapshot_with_kind(
        &host_id,
        executable.clone(),
        environment.clone(),
        RegisteredToolExecutionKind::NativeClient,
    ));
    let recipe = RegisteredToolProxyRecipe::new(
        executable.clone(),
        environment.clone(),
        swallowtail_runtime::REGISTERED_TOOL_PROXY_WIRE_TAG,
    )
    .expect("recipe");
    let selection = RegisteredToolSelection::new(
        Arc::clone(&snapshot),
        [tool_id()],
        RegisteredToolTransport::PrivateLoopbackHttp,
        RegisteredToolProtocolVersion::new(REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION)
            .expect("protocol"),
    )
    .expect("selection construction remains provider-neutral")
    .with_attachment(RegisteredToolAttachment::MediatedStdioProxy)
    .with_proxy_recipe(recipe);
    let calls = Arc::new(AtomicUsize::new(0));
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable, COURIER.expect("courier"))
        .approve_environment(environment, [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }))
        .build_services(host_id.clone());
    let preparation = RegisteredToolPreparation::new(
        snapshot,
        selection,
        swallowtail_testkit::fixture_admission(Arc::new(
            swallowtail_testkit::ScriptedAdmissionPort::current(),
        )),
        swallowtail_runtime::RegisteredToolLimits::ceiling(),
    );
    let error = preparation
        .prepare(
            local.services(),
            ConfiguredInstanceId::new("fixture.instance.wrong-kind").expect("instance"),
            ScopeId::new("fixture.scope.wrong-kind").expect("scope"),
            RuntimeTurnId::new("fixture.turn.wrong-kind").expect("turn"),
            Deadline::at(swallowtail_runtime::MonotonicInstant::from_ticks(
                1_000_000_000_000,
            )),
        )
        .expect_err("mediated stdio only accepts MCP declarations");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.registered_tool.unsupported_tool"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(local.registered_tool_lease_count(), 0);
    assert_eq!(local.operation_bridge_listener_count(), 0);
}

impl RegisteredToolDispatcher for Dispatcher {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        _context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let payload = RegisteredToolPayload::new(
            RegisteredToolSchemaMediaType::new("application/json").expect("media type"),
            br#"{"answer":"from-dispatcher"}"#.to_vec(),
            call.binding().effective_bounds().max_result_bytes(),
        )
        .expect("bounded dispatcher result");
        let result = RegisteredToolResult::new(
            payload,
            RegisteredToolSchemaDigest::new("sha256:output").expect("output digest"),
        );
        Box::pin(ready(Ok(RegisteredToolOutcome::completed(&call, result))))
    }
}

#[test]
fn mounted_proxy_filters_native_declaration_before_host_work() {
    let courier = COURIER.expect("feature-gated courier binary is built");
    let host_id = ExecutionHostId::new("fixture.host.mediated-stdio-mixed-kinds").expect("host id");
    let executable = ExecutableRef::new("fixture.registered-tool.courier").expect("executable");
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").expect("env");
    let snapshot = Arc::new(snapshot_with_declarations(
        &host_id,
        executable.clone(),
        environment.clone(),
        [
            (tool_id(), RegisteredToolExecutionKind::Mcp),
            (native_tool_id(), RegisteredToolExecutionKind::NativeClient),
        ],
    ));
    let recipe = RegisteredToolProxyRecipe::new(
        executable.clone(),
        environment.clone(),
        swallowtail_runtime::REGISTERED_TOOL_PROXY_WIRE_TAG,
    )
    .expect("recipe");
    let selection = RegisteredToolSelection::new(
        Arc::clone(&snapshot),
        [tool_id(), native_tool_id()],
        RegisteredToolTransport::PrivateLoopbackHttp,
        RegisteredToolProtocolVersion::new(REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION)
            .expect("protocol"),
    )
    .expect("mixed selection is constructed")
    .with_attachment(RegisteredToolAttachment::MediatedStdioProxy)
    .with_proxy_recipe(recipe);
    let calls = Arc::new(AtomicUsize::new(0));
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable, courier)
        .approve_environment(environment, [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }))
        .build_services(host_id);
    let preparation = RegisteredToolPreparation::new(
        Arc::clone(&snapshot),
        selection,
        swallowtail_testkit::fixture_admission(Arc::new(
            swallowtail_testkit::ScriptedAdmissionPort::current(),
        )),
        swallowtail_runtime::RegisteredToolLimits::ceiling(),
    );
    let prepared = preparation
        .prepare(
            local.services(),
            ConfiguredInstanceId::new("fixture.instance.mixed-kinds").expect("instance"),
            ScopeId::new("fixture.scope.mixed-kinds").expect("scope"),
            RuntimeTurnId::new("fixture.turn.mixed-kinds").expect("turn"),
            local.deadline_after(Duration::from_secs(10)),
        )
        .expect("mixed selection is ready through the mounted gate");
    let lease = block_on(prepared.open()).expect("open mounts the real listener");
    let direct_native_payload = RegisteredToolPayload::new(
        RegisteredToolSchemaMediaType::new("application/json").expect("media type"),
        br#"{}"#.to_vec(),
        lease.selection().effective_bounds().max_argument_bytes(),
    )
    .expect("bounded direct native arguments");
    let direct_native = block_on(lease.call(RegisteredToolCallRequest::new(
        RegisteredToolCallId::new("direct-native").expect("call id"),
        native_tool_id(),
        direct_native_payload,
        lease.deadline(),
    )))
    .expect_err("mediated lease.call rejects NativeClient before dispatch");
    assert_eq!(
        direct_native.diagnostic().code(),
        "swallowtail.registered_tool.unsupported_tool"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let mut launch = local
        .registered_tool_proxy_launch(&lease)
        .expect("host materializes the real courier launch");
    let mut sdk = FakeSdk::spawn(&local, &launch, Arc::clone(&calls));
    launch
        .wait_until_ready()
        .expect("real courier reaches the ready barrier");
    let initialized = sdk.request(
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert!(initialized.contains("2025-11-25"));
    sdk.notify(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);

    let listed = sdk.request(br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    assert!(listed.contains("swallowtail.conformance/reconcile"));
    assert!(!listed.contains("swallowtail.conformance/native-client"));
    assert_eq!(sdk.dispatch_count(), 0);

    let native_call = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{{\"name\":{:?},\"arguments\":{{}}}}}}",
        native_tool_id().to_string()
    );
    let rejected = sdk.request(native_call.as_bytes());
    assert!(rejected.contains("Unknown registered tool"));
    assert_eq!(sdk.dispatch_count(), 0);

    let called = sdk
        .call_tool(
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/file"}"#,
        )
        .expect("MCP declaration remains callable");
    assert!(called.contains("from-dispatcher"));
    assert_eq!(sdk.dispatch_count(), 1);
    sdk.close();
    block_on(
        local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Completion,
            ),
    )
    .expect("close joins listener and kernel");
}

#[test]
fn real_courier_and_sdk_shaped_process_reach_the_kernel_dispatcher() {
    let courier = COURIER.expect("feature-gated courier binary is built");
    let host_id = ExecutionHostId::new("fixture.host.mediated-stdio").expect("host id");
    let executable = ExecutableRef::new("fixture.registered-tool.courier").expect("executable");
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").expect("env");
    let snapshot = Arc::new(snapshot(&host_id, executable.clone(), environment.clone()));
    let recipe = RegisteredToolProxyRecipe::new(
        executable.clone(),
        environment.clone(),
        swallowtail_runtime::REGISTERED_TOOL_PROXY_WIRE_TAG,
    )
    .expect("fixed recipe wire");
    let selection = RegisteredToolSelection::new(
        Arc::clone(&snapshot),
        [tool_id()],
        RegisteredToolTransport::PrivateLoopbackHttp,
        RegisteredToolProtocolVersion::new(REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION)
            .expect("protocol"),
    )
    .expect("selection")
    .with_attachment(RegisteredToolAttachment::MediatedStdioProxy)
    .with_proxy_recipe(recipe);
    let calls = Arc::new(AtomicUsize::new(0));
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable, courier)
        .approve_environment(environment, [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }))
        .build_services(host_id.clone());
    let admission = swallowtail_testkit::fixture_admission(Arc::new(
        swallowtail_testkit::ScriptedAdmissionPort::current(),
    ));
    let preparation = RegisteredToolPreparation::new(
        Arc::clone(&snapshot),
        selection,
        admission,
        swallowtail_runtime::RegisteredToolLimits::ceiling(),
    );
    let prepared = preparation
        .prepare(
            local.services(),
            ConfiguredInstanceId::new("fixture.instance").expect("instance"),
            ScopeId::new("fixture.scope").expect("scope"),
            RuntimeTurnId::new("fixture.turn").expect("turn"),
            Deadline::at(swallowtail_runtime::MonotonicInstant::from_ticks(
                1_000_000_000_000,
            )),
        )
        .expect("mediated selection is ready");
    let lease = block_on(prepared.open()).expect("open binds the real listener and kernel");
    let pre_ready_payload = RegisteredToolPayload::new(
        RegisteredToolSchemaMediaType::new("application/json").expect("media type"),
        br#"{}"#.to_vec(),
        lease.selection().effective_bounds().max_argument_bytes(),
    )
    .expect("bounded pre-ready arguments");
    let pre_ready = block_on(lease.call(RegisteredToolCallRequest::new(
        RegisteredToolCallId::new("pre-ready").expect("call id"),
        tool_id(),
        pre_ready_payload,
        lease.deadline(),
    )));
    assert!(pre_ready.is_err(), "calls must wait for courier readiness");
    let mut launch = local
        .registered_tool_proxy_launch(&lease)
        .expect("host materializes one proxy launch");
    assert!(local.registered_tool_proxy_launch(&lease).is_err());
    let rendezvous_path = launch.rendezvous_path().to_path_buf();
    let rendezvous = RegisteredToolProxyRendezvousDocument::decode(
        &std::fs::read(&rendezvous_path).expect("rendezvous is materialized before spawn"),
    )
    .expect("rendezvous uses the frozen wire shape");
    assert!(rendezvous_path.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&rendezvous_path)
                .expect("rendezvous metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    assert_eq!(launch.process_request().arguments().count(), 2);
    assert!(
        launch
            .process_request()
            .arguments()
            .all(|argument| !argument.contains("bearer") && !argument.contains("generation"))
    );
    let launch_debug = format!("{:?}", launch.process_request());
    assert!(!launch_debug.contains(&rendezvous.endpoint));
    assert!(!launch_debug.contains(&rendezvous.bearer));
    let rendezvous_debug = format!("{rendezvous:?}");
    assert!(!rendezvous_debug.contains(&rendezvous.endpoint));
    assert!(!rendezvous_debug.contains(&rendezvous.bearer));
    let mut sdk = FakeSdk::spawn(&local, &launch, calls);
    launch
        .wait_until_ready()
        .expect("courier authenticates and completes the ready barrier");
    assert!(!rendezvous_path.exists());
    let initialized = sdk.request(
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert!(initialized.contains("2025-11-25"));
    sdk.notify(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let listed = sdk.request(br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    assert!(listed.contains("swallowtail.conformance/reconcile"));
    assert!(
        sdk.call_tool("swallowtail.conformance/denied", "{}")
            .is_none()
    );
    assert_eq!(sdk.dispatch_count(), 0);
    let called = sdk
        .call_tool(
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/file"}"#,
        )
        .expect("fake SDK canUseTool allows the declared tool");
    assert!(called.contains("from-dispatcher"));
    assert!(called.contains("\"id\":3"));
    assert_eq!(sdk.dispatch_count(), 1);
    assert!(!called.contains("fixture-local-tool-response"));
    sdk.close();
    block_on(
        local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Completion,
            ),
    )
    .expect("close joins listener and kernel");
}

/// The exact frame Claude SDK 0.3.337 / native 2.1.337 sends before `initialize`.
const DISCOVER_PROBE: &[u8] = br#"{"jsonrpc":"2.0","id":"server-discover-probe-1","method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#;

fn assert_method_not_found(response: &[u8], id: &serde_json::Value) {
    let response: serde_json::Value =
        serde_json::from_slice(response).expect("probe answer is JSON");
    assert_eq!(response["jsonrpc"], "2.0", "{response}");
    assert_eq!(&response["id"], id, "{response}");
    assert_eq!(response["error"]["code"], -32601, "{response}");
    assert!(response.get("result").is_none(), "{response}");
}

fn sized_registered_call(id: usize, length: usize) -> Vec<u8> {
    let prefix = format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"swallowtail.conformance/reconcile","arguments":{{"path":""#,
    );
    let suffix = b"\"}}}";
    let mut body = prefix.into_bytes();
    body.resize(length - suffix.len(), b'x');
    body.extend_from_slice(suffix);
    body
}

#[test]
fn real_courier_dispatches_registered_records_through_the_wire_limit() {
    let mut fixture = mount_raw_proxy();
    let local = fixture.local.clone();
    let mut sdk = FakeSdk::spawn(&local, &fixture.launch, Arc::clone(&fixture.calls));
    fixture
        .launch
        .wait_until_ready()
        .expect("courier reaches ready");

    for (id, length) in [
        (1, WATCHER_BRIDGE_MAX_BODY_BYTES + 1),
        (2, REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES),
        (3, WATCHER_BRIDGE_MAX_BODY_BYTES + 1),
    ] {
        let response = sdk.request(&sized_registered_call(id, length));
        let response: serde_json::Value = serde_json::from_str(&response).expect("JSON-RPC reply");
        assert_eq!(response["id"], id);
        assert!(
            response["result"].to_string().contains("from-dispatcher"),
            "{response}"
        );
        assert_eq!(sdk.dispatch_count(), id);
    }

    sdk.notify(&sized_registered_call(
        4,
        REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES + 1,
    ));
    block_on(sdk.process.close_stdin()).expect("peer closes input after oversized record");
    assert!(
        !block_on(sdk.process.wait())
            .expect("courier exits")
            .success()
    );
    assert_eq!(sdk.dispatch_count(), 3);
    fixture.close();
    assert_eq!(local.operation_bridge_listener_count(), 0);
}

#[test]
fn real_courier_keeps_its_session_across_a_pre_initialize_discover_probe() {
    let fixture = mount_raw_proxy();
    let calls = Arc::clone(&fixture.calls);
    let mut sdk = FakeSdk::spawn(&fixture.local, &fixture.launch, Arc::clone(&calls));
    let mut launch = fixture.launch;
    launch
        .wait_until_ready()
        .expect("courier authenticates and completes the ready barrier");

    let probed = sdk.request(DISCOVER_PROBE);
    assert_method_not_found(
        probed.as_bytes(),
        &serde_json::json!("server-discover-probe-1"),
    );
    // A numeric id keeps its type, and params may be absent.
    let numeric = sdk.request(br#"{"jsonrpc":"2.0","id":3,"method":"server/discover"}"#);
    assert_method_not_found(numeric.as_bytes(), &serde_json::json!(3));
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    // The same courier process and connection complete the ordinary session.
    let initialized = sdk.request(
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert!(initialized.contains("2025-11-25"), "{initialized}");
    sdk.notify(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let listed = sdk.request(br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    assert!(
        listed.contains("swallowtail.conformance/reconcile"),
        "{listed}"
    );
    let probed_again = sdk.request(DISCOVER_PROBE);
    assert_method_not_found(
        probed_again.as_bytes(),
        &serde_json::json!("server-discover-probe-1"),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    // Id 3 was used by a probe. The kernel never saw it, so the call dispatches.
    let called = sdk
        .call_tool_with_id(
            3,
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/file"}"#,
        )
        .expect("declared tool is admitted");
    assert!(called.contains("from-dispatcher"), "{called}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    sdk.close();
    block_on(
        fixture
            .local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                fixture.lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Completion,
            ),
    )
    .expect("close joins listener and kernel");
}

#[test]
fn real_courier_still_fails_closed_on_uncorrelatable_unsupported_frames() {
    for frame in [
        br#"{"jsonrpc":"2.0","method":"server/discover"}"#.as_slice(),
        br#"{"jsonrpc":"2.0","id":"","method":"server/discover"}"#,
        br#"{"jsonrpc":"2.0","id":{},"method":"server/discover"}"#,
        br#"{"jsonrpc":"2.0","id":7,"method":"server/discover","extra":true}"#,
    ] {
        let fixture = mount_raw_proxy();
        let sdk = FakeSdk::spawn(&fixture.local, &fixture.launch, Arc::clone(&fixture.calls));
        let mut launch = fixture.launch;
        launch.wait_until_ready().expect("courier reaches ready");
        let mut record = frame.to_vec();
        record.push(b'\n');
        block_on(sdk.process.write_stdin(ProcessInputChunk::new(record)))
            .expect("peer writes one frame");
        assert!(
            !block_on(sdk.process.wait())
                .expect("courier exits")
                .success(),
            "{}",
            String::from_utf8_lossy(frame)
        );
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
        block_on(
            fixture
                .local
                .services()
                .registered_tool_bridge()
                .expect("registered bridge")
                .close(
                    fixture.lease,
                    swallowtail_runtime::RegisteredToolCleanupCause::Completion,
                ),
        )
        .expect("close joins after the courier failed closed");
    }
}

#[test]
fn mounted_proxy_correlates_only_well_formed_unsupported_requests() {
    let fixture = mount_raw_proxy();
    let bearer = fixture.document.bearer.clone();
    let mut stream = connect_raw(&fixture.document);

    let stale = raw_post_with_identity(&mut stream, &bearer, 99, 1, DISCOVER_PROBE);
    assert_eq!(stale.0, 409);
    assert!(!String::from_utf8_lossy(&stale.1).contains("-32601"));

    for (frame, id) in [
        (DISCOVER_PROBE, serde_json::json!("server-discover-probe-1")),
        (
            br#"{"jsonrpc":"2.0","id":0,"method":"server/discover"}"#,
            serde_json::json!(0),
        ),
        (
            br#"{"jsonrpc":"2.0","id":-7,"method":"resources/list","params":{}}"#,
            serde_json::json!(-7),
        ),
        (
            br#"{"jsonrpc":"2.0","id":"7","method":"ping"}"#,
            serde_json::json!("7"),
        ),
    ] {
        let answer = raw_post(&mut stream, &bearer, frame);
        assert_eq!(answer.0, 200);
        assert_method_not_found(&answer.1, &id);
        assert_eq!(
            swallowtail_host_local::wire::decode_request(frame),
            Err(swallowtail_host_local::wire::RegisteredToolProxyWireError::Unsupported),
            "the public decoder still refuses the method"
        );
    }

    for frame in [
        // Unsupported methods without a usable id, including notifications.
        r#"{"jsonrpc":"2.0","method":"server/discover"}"#,
        r#"{"jsonrpc":"2.0","id":null,"method":"server/discover"}"#,
        r#"{"jsonrpc":"2.0","id":"","method":"server/discover"}"#,
        r#"{"jsonrpc":"2.0","id":true,"method":"server/discover"}"#,
        r#"{"jsonrpc":"2.0","id":[1],"method":"server/discover"}"#,
        r#"{"jsonrpc":"2.0","id":{},"method":"server/discover"}"#,
        // Malformed envelopes with a usable id.
        r#"{"jsonrpc":"2.0","id":7,"method":"server/discover""#,
        r#"[{"jsonrpc":"2.0","id":7,"method":"server/discover"}]"#,
        r#"{"id":7,"method":"server/discover"}"#,
        r#"{"jsonrpc":"1.0","id":7,"method":"server/discover"}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"server/discover","extra":true}"#,
        r#"{"jsonrpc":"2.0","id":7}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":9}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":""}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"server/discover","params":"text"}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"server/discover","params":[]}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"server/discover","params":null}"#,
        // Known methods keep their own validation.
        r#"{"jsonrpc":"2.0","id":7,"method":"initialize"}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{}}"#,
    ] {
        let answer = raw_post(&mut stream, &bearer, frame.as_bytes());
        assert_eq!(answer.0, 400, "{frame}");
        let body: serde_json::Value = serde_json::from_slice(&answer.1).expect("error body");
        assert_eq!(body["error"]["code"], -32600, "{frame}: {body}");
        assert!(body["id"].is_null(), "{frame}: {body}");
    }

    // No probe made the proxy ready or consumed the rendezvous.
    assert!(fixture.launch.rendezvous_path().exists());
    let not_ready = raw_post(
        &mut stream,
        &bearer,
        br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    );
    assert!(String::from_utf8_lossy(&not_ready.1).contains("-32006"));
    let initialized = raw_post(
        &mut stream,
        &bearer,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(initialized.0, 200);

    let mut second = connect_raw(&fixture.document);
    let foreign_connection = raw_post(&mut second, &bearer, DISCOVER_PROBE);
    assert_eq!(foreign_connection.0, 409);
    assert!(!String::from_utf8_lossy(&foreign_connection.1).contains("-32601"));
    drop(second);

    let unauthorized = raw_post(&mut stream, "foreign-bearer", DISCOVER_PROBE);
    assert_eq!(unauthorized.0, 401);
    assert!(!String::from_utf8_lossy(&unauthorized.1).contains("-32601"));

    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    drop(stream);
    fixture.close();
}

/// Longer than the listener's 5s transport IO timeout. The SDK holds a
/// permission decision here, with no frame in flight on the courier stream.
const SDK_PERMISSION_IDLE_GAP: Duration = Duration::from_millis(5_150);

#[test]
fn real_courier_survives_idle_gaps_longer_than_the_io_timeout() {
    // The lease outlives the three idle gaps, so this test measures idle
    // alone rather than the operation deadline.
    let calls = Arc::new(AtomicUsize::new(0));
    let fixture = mount_raw_proxy_with_deadline(
        Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current()),
        Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }),
        Duration::from_secs(10),
        Arc::clone(&calls),
        Duration::from_secs(120),
    );
    let mut sdk = FakeSdk::spawn(&fixture.local, &fixture.launch, Arc::clone(&calls));
    let mut launch = fixture.launch;
    launch
        .wait_until_ready()
        .expect("courier authenticates and completes the ready barrier");
    let initialized = sdk.request(
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert!(initialized.contains("2025-11-25"));
    sdk.notify(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let listed = sdk.request(br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    assert!(listed.contains("swallowtail.conformance/reconcile"));

    let immediate = sdk
        .call_tool_with_id(
            3,
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/file"}"#,
        )
        .expect("immediate call is admitted");
    assert!(immediate.contains("from-dispatcher"), "{immediate}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    std::thread::sleep(SDK_PERMISSION_IDLE_GAP);
    let after_gap = sdk
        .call_tool_with_id(
            4,
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/second-file"}"#,
        )
        .expect("call after an idle gap reaches the same courier");
    assert!(after_gap.contains("from-dispatcher"), "{after_gap}");
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let repeated_gap = sdk
        .call_tool_with_id(
            5,
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/third-file"}"#,
        )
        .expect("a later call still reuses the courier after the idle gap");
    assert!(repeated_gap.contains("from-dispatcher"), "{repeated_gap}");
    assert_eq!(calls.load(Ordering::SeqCst), 3);

    sdk.close();
    block_on(
        fixture
            .local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                fixture.lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Completion,
            ),
    )
    .expect("close joins the idle-tolerant listener and kernel");
}

#[test]
fn an_explicit_lease_deadline_expiring_during_idle_rejects_late_calls_without_dispatch() {
    let calls = Arc::new(AtomicUsize::new(0));
    let fixture = mount_raw_proxy_with_deadline(
        Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current()),
        Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }),
        Duration::from_secs(10),
        Arc::clone(&calls),
        Duration::from_secs(3),
    );
    let mut sdk = FakeSdk::spawn(&fixture.local, &fixture.launch, Arc::clone(&calls));
    let mut launch = fixture.launch;
    launch
        .wait_until_ready()
        .expect("courier authenticates before the lease deadline");
    let initialized = sdk.request(
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert!(initialized.contains("2025-11-25"));
    sdk.notify(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    // The explicit lease deadline and the IO timeout both pass while idle.
    std::thread::sleep(Duration::from_secs(4));
    let late = sdk
        .call_tool_with_id(
            3,
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/late"}"#,
        )
        .expect("the connected courier answers a late call");
    assert!(
        late.contains("\"id\":3") && late.contains("\"error\""),
        "{late}"
    );
    assert!(!late.contains("from-dispatcher"), "{late}");
    // The error was correlated, so the same courier stays usable for the next
    // late call; it still never dispatches.
    let again = sdk
        .call_tool_with_id(
            4,
            "swallowtail.conformance/reconcile",
            r#"{"path":"workspace/later"}"#,
        )
        .expect("the connected courier answers a second late call");
    assert!(
        again.contains("\"id\":4") && again.contains("\"error\""),
        "{again}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    sdk.close();
    let started = std::time::Instant::now();
    block_on(
        fixture
            .local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                fixture.lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Completion,
            ),
    )
    .expect("an expired idle lease still joins its listener");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(fixture.local.operation_bridge_listener_count(), 0);
}

#[test]
fn cancelling_a_registered_lease_during_idle_joins_the_listener_and_refuses_later_frames() {
    let calls = Arc::new(AtomicUsize::new(0));
    let fixture = mount_raw_proxy_with_deadline(
        Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current()),
        Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }),
        Duration::from_secs(10),
        Arc::clone(&calls),
        Duration::from_secs(120),
    );
    let mut sdk = FakeSdk::spawn(&fixture.local, &fixture.launch, Arc::clone(&calls));
    let mut launch = fixture.launch;
    launch
        .wait_until_ready()
        .expect("courier authenticates and completes the ready barrier");
    let initialized = sdk.request(
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert!(initialized.contains("2025-11-25"));
    sdk.notify(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    // Cancellation lands while the courier waits on its idle connection.
    std::thread::sleep(SDK_PERMISSION_IDLE_GAP);
    let local = fixture.local.clone();
    let started = std::time::Instant::now();
    let cleanup = block_on(
        local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                fixture.lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Cancellation,
            ),
    )
    .expect("cancellation joins the idle lease");
    assert_eq!(cleanup, swallowtail_runtime::CleanupOutcome::Clean);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "idle cancellation waited on a timeout: {:?}",
        started.elapsed()
    );
    assert_eq!(local.operation_bridge_listener_count(), 0);
    assert_eq!(local.registered_tool_lease_count(), 0);
    // A frame after cancellation cannot reach the kernel: the courier's post
    // fails on the closed transport and the courier exits without a result.
    let mut late = br#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{}}}"#.to_vec();
    late.push(b'\n');
    let _ = block_on(sdk.process.write_stdin(ProcessInputChunk::new(late)));
    assert!(
        !block_on(sdk.process.wait())
            .expect("courier joins after its transport closed")
            .success()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

/// The raw mounted fixture drives the same listener without a fixture-local
/// response. It covers adverse wire cases that a provider SDK would hide.
struct RawMountedProxy {
    local: LocalHostServices,
    lease: RegisteredToolBridgeLease,
    launch: RegisteredToolProxyLaunch,
    document: RegisteredToolProxyRendezvousDocument,
    calls: Arc<AtomicUsize>,
}

fn mount_raw_proxy() -> RawMountedProxy {
    mount_raw_proxy_with_admission(Arc::new(
        swallowtail_testkit::ScriptedAdmissionPort::current(),
    ))
}

fn mount_raw_proxy_with_admission(
    admission: Arc<swallowtail_testkit::ScriptedAdmissionPort>,
) -> RawMountedProxy {
    let calls = Arc::new(AtomicUsize::new(0));
    mount_raw_proxy_with_dispatcher(
        admission,
        Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }),
        Duration::from_secs(10),
        Arc::clone(&calls),
    )
}

fn mount_raw_proxy_with_dispatcher(
    admission: Arc<swallowtail_testkit::ScriptedAdmissionPort>,
    dispatcher: Arc<dyn RegisteredToolDispatcher>,
    cleanup_budget: Duration,
    calls: Arc<AtomicUsize>,
) -> RawMountedProxy {
    mount_raw_proxy_with_deadline(
        admission,
        dispatcher,
        cleanup_budget,
        calls,
        Duration::from_secs(10),
    )
}

fn mount_raw_proxy_with_deadline(
    admission: Arc<swallowtail_testkit::ScriptedAdmissionPort>,
    dispatcher: Arc<dyn RegisteredToolDispatcher>,
    cleanup_budget: Duration,
    calls: Arc<AtomicUsize>,
    open_duration: Duration,
) -> RawMountedProxy {
    let courier = COURIER.expect("feature-gated courier binary is built");
    let host_id = ExecutionHostId::new("fixture.host.mediated-stdio-raw").expect("host id");
    let executable = ExecutableRef::new("fixture.registered-tool.courier").expect("executable");
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").expect("env");
    let snapshot = Arc::new(snapshot(&host_id, executable.clone(), environment.clone()));
    let recipe = RegisteredToolProxyRecipe::new(
        executable.clone(),
        environment.clone(),
        swallowtail_runtime::REGISTERED_TOOL_PROXY_WIRE_TAG,
    )
    .expect("fixed recipe wire");
    let selection = RegisteredToolSelection::new(
        Arc::clone(&snapshot),
        [tool_id()],
        RegisteredToolTransport::PrivateLoopbackHttp,
        RegisteredToolProtocolVersion::new(REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION)
            .expect("protocol"),
    )
    .expect("selection")
    .with_attachment(RegisteredToolAttachment::MediatedStdioProxy)
    .with_proxy_recipe(recipe);
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable, courier)
        .approve_environment(environment, [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(dispatcher)
        .with_registered_tool_cleanup_budget(cleanup_budget)
        .build_services(host_id.clone());
    let admission_binding = swallowtail_testkit::fixture_admission(Arc::clone(&admission));
    let preparation = RegisteredToolPreparation::new(
        Arc::clone(&snapshot),
        selection,
        admission_binding,
        swallowtail_runtime::RegisteredToolLimits::ceiling(),
    );
    let deadline = local.deadline_after(open_duration);
    let lease = block_on(
        preparation
            .prepare(
                local.services(),
                ConfiguredInstanceId::new("fixture.instance.raw").expect("instance"),
                ScopeId::new("fixture.scope.raw").expect("scope"),
                RuntimeTurnId::new("fixture.turn.raw").expect("turn"),
                deadline,
            )
            .expect("prepared")
            .open(),
    )
    .expect("open binds the mounted listener");
    let launch = local
        .registered_tool_proxy_launch(&lease)
        .expect("host materializes the rendezvous");
    let document = RegisteredToolProxyRendezvousDocument::decode(
        &std::fs::read(launch.rendezvous_path()).expect("rendezvous body"),
    )
    .expect("rendezvous wire");
    RawMountedProxy {
        local,
        lease,
        launch,
        document,
        calls,
    }
}

impl RawMountedProxy {
    fn close(self) {
        block_on(
            self.local
                .services()
                .registered_tool_bridge()
                .expect("registered bridge")
                .close(
                    self.lease,
                    swallowtail_runtime::RegisteredToolCleanupCause::Completion,
                ),
        )
        .expect("mounted proxy closes cleanly");
    }
}

#[test]
fn mounted_proxy_rejects_foreign_auth_and_tool_identity() {
    let fixture = mount_raw_proxy();
    assert!(fixture.launch.rendezvous_path().exists());
    let mut stream = connect_raw(&fixture.document);
    let not_ready = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    );
    assert_eq!(not_ready.0, 200);
    assert!(String::from_utf8_lossy(&not_ready.1).contains("-32006"));
    let initialized = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(initialized.0, 200);
    assert!(String::from_utf8_lossy(&initialized.1).contains("2025-11-25"));
    assert!(!fixture.launch.rendezvous_path().exists());

    let unknown = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"foreign.tool","arguments":{}}}"#,
    );
    assert_eq!(unknown.0, 200);
    assert!(String::from_utf8_lossy(&unknown.1).contains("-32602"));
    let first = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{"path":"workspace/file"}}}"#,
    );
    assert_eq!(first.0, 200);
    assert!(String::from_utf8_lossy(&first.1).contains("from-dispatcher"));
    let duplicate = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{"path":"workspace/file"}}}"#,
    );
    assert_eq!(duplicate.0, 200);
    assert!(String::from_utf8_lossy(&duplicate.1).contains("-32000"));
    let foreign = raw_post(
        &mut stream,
        "foreign-bearer",
        br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    );
    assert_eq!(foreign.0, 401);
    let mut eof = [0_u8; 1];
    assert_eq!(
        stream
            .read(&mut eof)
            .expect("peer observes closed socket after 401"),
        0
    );
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    drop(stream);
    fixture.close();
}

#[test]
fn mounted_proxy_denies_through_kernel_admission_before_dispatch() {
    let admission = Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current());
    let fixture = mount_raw_proxy_with_admission(Arc::clone(&admission));
    let mut stream = connect_raw(&fixture.document);
    let initialized = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(initialized.0, 200);
    admission.revoke_now();
    let denied = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{}}}"#,
    );
    assert_eq!(denied.0, 200);
    assert!(String::from_utf8_lossy(&denied.1).contains("-32000"));
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    drop(stream);
    fixture.close();
}

#[test]
fn mounted_proxy_revocation_between_dispatch_and_delivery_is_reported_without_replay() {
    let admission = Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current());
    admission.revoke_after_validations(1);
    let fixture = mount_raw_proxy_with_admission(Arc::clone(&admission));
    let mut stream = connect_raw(&fixture.document);
    assert_eq!(
        raw_post(
            &mut stream,
            &fixture.document.bearer,
            br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
        )
        .0,
        200
    );
    let result = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{}}}"#,
    );
    assert_eq!(result.0, 200);
    assert!(String::from_utf8_lossy(&result.1).contains("isError"));
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    drop(stream);
    fixture.close();
}

#[test]
fn mounted_proxy_expired_deadline_rejects_the_callable_frame_before_dispatch() {
    let calls = Arc::new(AtomicUsize::new(0));
    let fixture = mount_raw_proxy_with_deadline(
        Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current()),
        Arc::new(Dispatcher {
            calls: Arc::clone(&calls),
        }),
        Duration::from_secs(10),
        Arc::clone(&calls),
        Duration::ZERO,
    );
    let mut stream = connect_raw(&fixture.document);
    assert_eq!(
        raw_post(
            &mut stream,
            &fixture.document.bearer,
            br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
        )
        .0,
        200
    );
    let result = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{}}}"#,
    );
    assert_eq!(result.0, 200);
    assert!(String::from_utf8_lossy(&result.1).contains("-32000"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    drop(stream);
    fixture.close();
}

#[test]
fn mounted_proxy_cancellation_closes_the_shared_listener_before_late_transport() {
    let fixture = mount_raw_proxy();
    let document = fixture.document.clone();
    let local = fixture.local.clone();
    let cleanup = block_on(
        local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                fixture.lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Cancellation,
            ),
    )
    .expect("cancellation joins the operation listener");
    assert_eq!(cleanup, swallowtail_runtime::CleanupOutcome::Clean);
    assert_eq!(local.operation_bridge_listener_count(), 0);
    let close_deadline = std::time::Instant::now() + Duration::from_secs(1);
    let mut listener_closed = false;
    while std::time::Instant::now() < close_deadline {
        // Sibling proxy tests in the same process may reuse the loopback
        // port, so a successful connect alone cannot prove this listener is
        // still alive; see `mounted_listener_is_gone`.
        if mounted_listener_is_gone(&document) {
            listener_closed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(listener_closed);
    drop(fixture.launch);
}

#[test]
fn close_joins_an_idle_keep_alive_connection_without_paying_the_read_timeout() {
    let fixture = mount_raw_proxy();
    let mut stream = connect_raw(&fixture.document);
    let initialized = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(initialized.0, 200);
    // The keep-alive connection now sits idle in the listener's read. Close
    // must join it on an event, not by waiting out the read-timeout backstop
    // that card 139 measured as a flat 5.00s per close.
    let local = fixture.local.clone();
    let started = std::time::Instant::now();
    fixture.close();
    let elapsed = started.elapsed();
    println!("registered idle-connection close: {elapsed:?}");
    assert!(
        elapsed < Duration::from_secs(2),
        "close waited on the read timeout instead of waking the idle read: {elapsed:?}"
    );
    assert_eq!(local.operation_bridge_listener_count(), 0);
    drop(stream);
}

#[test]
fn mounted_proxy_rejects_stale_foreign_and_late_generations_without_reauth() {
    let fixture = mount_raw_proxy();
    assert!((1..=10_000).contains(&fixture.document.connect_timeout_ms));
    let mut stream = connect_raw(&fixture.document);
    let stale = raw_post_with_identity(
        &mut stream,
        &fixture.document.bearer,
        99,
        1,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(stale.0, 409);
    let foreign = raw_post_with_identity(
        &mut stream,
        &fixture.document.bearer,
        1,
        99,
        br#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(foreign.0, 409);
    let initialized = raw_post(
        &mut stream,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(initialized.0, 200);
    drop(stream);

    let mut second_connection = connect_raw(&fixture.document);
    let late = raw_post(
        &mut second_connection,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#,
    );
    assert_eq!(
        late.0, 409,
        "transport loss does not re-authenticate a courier"
    );
    drop(second_connection);
    let document = fixture.document.clone();
    let local = fixture.local.clone();
    fixture.close();
    assert_eq!(local.operation_bridge_listener_count(), 0);
    // The loopback port may already belong to a sibling proxy test in the
    // same process, so a successful connect alone cannot prove this listener
    // survived close; only a frame accepted under this fixture's bearer
    // proves that.
    assert!(
        mounted_listener_is_gone(&document),
        "proxy listener still answers under its own bearer after close"
    );
}

#[test]
fn mounted_proxy_second_real_courier_cannot_claim_one_rendezvous_or_connection() {
    let fixture = mount_raw_proxy();
    let mut first = FakeSdk::spawn(&fixture.local, &fixture.launch, Arc::clone(&fixture.calls));
    let mut launch = fixture.launch;
    launch
        .wait_until_ready()
        .expect("first real courier reaches ready");
    let second = block_on(fixture.local.process_host().start(
        ScopeId::new("fixture.scope.second-courier").expect("scope"),
        launch.process_request().clone(),
    ))
    .expect("second real courier process starts");
    assert!(
        !block_on(second.wait())
            .expect("second courier joins")
            .success()
    );
    first.close();
    let local = fixture.local;
    let lease = fixture.lease;
    block_on(
        local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Completion,
            ),
    )
    .expect("one listener joins after both courier attempts");
}

#[test]
fn mounted_proxy_concurrency_rejects_a_second_connection_while_dispatch_is_in_flight() {
    let blocking = Arc::new(BlockingDispatcher {
        entered: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        release: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        waker: Arc::new(std::sync::Mutex::new(None)),
    });
    let fixture = mount_raw_proxy_with_dispatcher(
        Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current()),
        Arc::clone(&blocking) as Arc<dyn RegisteredToolDispatcher>,
        Duration::from_secs(10),
        Arc::new(AtomicUsize::new(0)),
    );
    let mut first = connect_raw(&fixture.document);
    assert_eq!(
        raw_post(
            &mut first,
            &fixture.document.bearer,
            br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
        )
        .0,
        200
    );
    let call_body = br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{}}}"#;
    let (sender, receiver) = std::sync::mpsc::channel();
    let bearer = fixture.document.bearer.clone();
    std::thread::spawn(move || {
        sender
            .send(raw_post(&mut first, &bearer, call_body))
            .expect("call result")
    });
    let wait_until = std::time::Instant::now() + Duration::from_secs(2);
    while !blocking.entered.load(Ordering::SeqCst) && std::time::Instant::now() < wait_until {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(blocking.entered.load(Ordering::SeqCst));
    let mut second = connect_raw(&fixture.document);
    let second_result = raw_post(
        &mut second,
        &fixture.document.bearer,
        br#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(second_result.0, 409);
    blocking.release();
    assert_eq!(receiver.recv().expect("first call result").0, 200);
    drop(second);
    fixture.close();
}

#[test]
fn mounted_proxy_uncooperative_teardown_reports_failure_and_retains_resources() {
    let blocking = Arc::new(BlockingDispatcher {
        entered: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        release: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        waker: Arc::new(std::sync::Mutex::new(None)),
    });
    let fixture = mount_raw_proxy_with_dispatcher(
        Arc::new(swallowtail_testkit::ScriptedAdmissionPort::current()),
        Arc::clone(&blocking) as Arc<dyn RegisteredToolDispatcher>,
        Duration::from_millis(20),
        Arc::new(AtomicUsize::new(0)),
    );
    let mut stream = connect_raw(&fixture.document);
    assert_eq!(
        raw_post(
            &mut stream,
            &fixture.document.bearer,
            br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
        )
        .0,
        200
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    let bearer = fixture.document.bearer.clone();
    std::thread::spawn(move || {
        sender
            .send(raw_post(
                &mut stream,
                &bearer,
                br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"swallowtail.conformance/reconcile","arguments":{}}}"#,
            ))
            .expect("blocked call result");
    });
    let wait_until = std::time::Instant::now() + Duration::from_secs(2);
    while !blocking.entered.load(Ordering::SeqCst) && std::time::Instant::now() < wait_until {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(blocking.entered.load(Ordering::SeqCst));
    let turn = fixture.lease.turn().clone();
    let cleanup = block_on(
        fixture
            .local
            .services()
            .registered_tool_bridge()
            .expect("registered bridge")
            .close(
                fixture.lease,
                swallowtail_runtime::RegisteredToolCleanupCause::Deadline,
            ),
    )
    .expect("teardown reports its bounded result");
    assert!(matches!(
        cleanup,
        swallowtail_runtime::CleanupOutcome::Failed(_)
    ));
    assert_eq!(fixture.local.registered_tool_lease_count(), 1);
    assert_eq!(fixture.local.operation_bridge_listener_count(), 1);
    assert_eq!(
        fixture.local.operation_bridge_generations(&turn),
        vec![("registered-tool", 1)]
    );
    blocking.release();
    assert_eq!(receiver.recv().expect("released call result").0, 200);
    drop(fixture.launch);
}

#[test]
fn mounted_both_profiles_demux_through_one_listener_and_one_resource_owner() {
    let fixture = mount_raw_proxy();
    let local = fixture.local.clone();
    let turn = fixture.lease.turn().clone();
    let watcher = block_on(
        fixture
            .local
            .services()
            .watcher_bridge()
            .expect("watcher bridge")
            .open(WatcherBridgeOpenRequest::new(
                ScopeId::new("fixture.scope.watcher").expect("scope"),
                turn.clone(),
            )),
    )
    .expect("watcher route registers on the existing operation listener");
    assert_eq!(fixture.local.operation_bridge_listener_count(), 1);
    assert_eq!(fixture.local.operation_bridge_lease_count(), 2);
    assert_eq!(
        fixture.local.operation_bridge_generations(&turn),
        vec![("watcher", 2), ("registered-tool", 1)]
    );
    let watcher_endpoint = watcher.endpoint().expose().to_owned();
    let watcher_bearer = watcher.bearer().expose().to_owned();
    assert!(
        fixture.document.bearer == watcher_bearer,
        "profiles share the operation bearer"
    );
    let mut watcher_stream = connect_endpoint(&watcher_endpoint);
    let mut initialize =
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#
            .to_vec();
    initialize.resize(WATCHER_BRIDGE_MAX_BODY_BYTES, b' ');
    let watcher_initialized = watcher_post(&mut watcher_stream, &watcher_bearer, &initialize);
    assert_eq!(watcher_initialized.0, 200);
    assert!(String::from_utf8_lossy(&watcher_initialized.1).contains("swallowtail-watcher-bridge"));
    drop(watcher_stream);
    initialize.push(b' ');
    let mut oversized = connect_endpoint(&watcher_endpoint);
    oversized
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("bounded test read");
    assert_eq!(
        watcher_post(&mut oversized, &watcher_bearer, &initialize).0,
        413
    );
    assert_eq!(
        oversized
            .read(&mut [0])
            .expect("oversized connection closes"),
        0
    );

    let mut registered = connect_raw(&fixture.document);
    registered
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("bounded test read");
    let bearer = &fixture.document.bearer;
    let initialized = raw_post(
        &mut registered,
        bearer,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(initialized.0, 200);
    let (status, result) = raw_post(
        &mut registered,
        bearer,
        &sized_registered_call(2, REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES),
    );
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&result).contains("from-dispatcher"));
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    drop(registered);
    let watcher_port = fixture
        .local
        .services()
        .watcher_bridge()
        .expect("watcher bridge")
        .clone();
    block_on(watcher_port.close(watcher, WatcherCleanupCause::Stopped))
        .expect("watcher route teardown joins without closing registered route");
    assert_eq!(fixture.local.operation_bridge_listener_count(), 1);
    fixture.close();
    assert_eq!(local.operation_bridge_listener_count(), 0);
}

#[test]
fn watcher_unauthenticated_idle_is_bounded_on_the_shared_listener() {
    let fixture = mount_raw_proxy();
    let turn = fixture.lease.turn().clone();
    let watcher = block_on(
        fixture
            .local
            .services()
            .watcher_bridge()
            .expect("watcher bridge")
            .open(WatcherBridgeOpenRequest::new(
                ScopeId::new("fixture.scope.watcher-idle").expect("scope"),
                turn,
            )),
    )
    .expect("watcher route registers on the shared listener");
    let endpoint = watcher.endpoint().expose().to_owned();
    let watcher_bearer = watcher.bearer().expose().to_owned();
    let mut idle = connect_endpoint(&endpoint);
    // Longer than the shared 5s IO timeout, with no first frame sent.
    std::thread::sleep(SDK_PERMISSION_IDLE_GAP);
    idle.set_read_timeout(Some(Duration::from_secs(2)))
        .expect("bounded test read");
    let mut sink = Vec::new();
    idle.read_to_end(&mut sink)
        .expect("shared listener closes the unauthenticated idle watcher connection");
    assert!(sink.is_empty(), "no response for an idle peer");
    // The registered-tool route on the same listener is unaffected.
    assert_eq!(fixture.local.registered_tool_lease_count(), 1);
    let mut fresh = connect_endpoint(&endpoint);
    let initialized = watcher_post(
        &mut fresh,
        &watcher_bearer,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
    );
    assert_eq!(initialized.0, 200);
    drop(fresh);
    let watcher_port = fixture
        .local
        .services()
        .watcher_bridge()
        .expect("watcher bridge")
        .clone();
    block_on(watcher_port.close(watcher, WatcherCleanupCause::Stopped))
        .expect("watcher route teardown joins on the shared listener");
    fixture.close();
}

#[test]
fn mounted_proxy_drops_oversized_and_partial_transport_without_dispatch() {
    let fixture = mount_raw_proxy();
    let mut partial = connect_raw(&fixture.document);
    partial
        .write_all(
            format!("POST {REGISTERED_TOOL_PROXY_HTTP_PATH} HTTP/1.1\r\nContent-Length: 2\r\n")
                .as_bytes(),
        )
        .expect("partial request");
    partial.flush().expect("partial request flush");
    drop(partial);
    let bearer = &fixture.document.bearer;
    let mut stale = connect_raw(&fixture.document);
    stale
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("bounded test read");
    let above_watcher_limit = sized_registered_call(1, WATCHER_BRIDGE_MAX_BODY_BYTES + 1);
    assert_eq!(
        raw_post_with_identity(&mut stale, bearer, 99, 1, &above_watcher_limit).0,
        413
    );
    assert_eq!(stale.read(&mut [0]).expect("stale connection closes"), 0);

    let mut stream = connect_raw(&fixture.document);
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("bounded test read");
    let oversized = sized_registered_call(1, REGISTERED_TOOL_PROXY_MAX_RECORD_BYTES + 1);
    assert_eq!(raw_post(&mut stream, bearer, &oversized).0, 413);
    assert_eq!(
        stream.read(&mut [0]).expect("oversized connection closes"),
        0
    );
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);

    // Framing rejections leave the lease available to its first valid courier.
    let mut fresh = connect_raw(&fixture.document);
    fresh
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("bounded test read");
    let initialized = raw_post(
        &mut fresh,
        bearer,
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    assert_eq!(initialized.0, 200);
    let (status, result) = raw_post(
        &mut fresh,
        bearer,
        &sized_registered_call(2, above_watcher_limit.len()),
    );
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&result).contains("from-dispatcher"));
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    fixture.close();
}

fn connect_raw(document: &RegisteredToolProxyRendezvousDocument) -> TcpStream {
    TcpStream::connect_timeout(&socket_addr(document), Duration::from_secs(1))
        .expect("mounted listener accepts")
}

fn connect_endpoint(endpoint: &str) -> TcpStream {
    let authority = endpoint
        .strip_prefix("http://127.0.0.1:")
        .expect("loopback endpoint");
    let port = authority
        .split_once('/')
        .expect("endpoint path")
        .0
        .parse::<u16>()
        .expect("endpoint port");
    TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().expect("socket address"),
        Duration::from_secs(1),
    )
    .expect("mounted listener accepts")
}

fn socket_addr(document: &RegisteredToolProxyRendezvousDocument) -> std::net::SocketAddr {
    let authority = document
        .endpoint
        .strip_prefix("http://127.0.0.1:")
        .expect("loopback endpoint");
    let port = authority
        .split_once('/')
        .expect("endpoint path")
        .0
        .parse::<u16>()
        .expect("endpoint port");
    format!("127.0.0.1:{port}").parse().expect("socket address")
}

/// Reports whether the fixture's listener no longer owns its loopback port.
///
/// Under in-process `cargo test`, sibling proxy tests in the same process
/// may reuse the loopback ephemeral port as soon as this fixture closes, so
/// a successful connect proves nothing on its own. Only a frame accepted
/// under this fixture's bearer proves the listener survived: the bearer
/// check runs before routing, so a sibling listener answers our bearer with
/// 401 and closes the connection, while our own live listener would keep
/// the connection alive (409 for the stale transport, or a 200 dispatch).
fn mounted_listener_is_gone(document: &RegisteredToolProxyRendezvousDocument) -> bool {
    let Ok(mut stream) =
        TcpStream::connect_timeout(&socket_addr(document), Duration::from_millis(50))
    else {
        return true;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    match probe_bearer_status(&mut stream, document) {
        // A different listener owns the port now, or the peer vanished
        // between connect and probe. Either way this fixture's listener is
        // gone; the listener-count assertion beside each call site already
        // proves the join.
        Some(401) | None => true,
        // Our bearer was accepted, so this listener is still alive.
        Some(_) => false,
    }
}

fn probe_bearer_status(
    stream: &mut TcpStream,
    document: &RegisteredToolProxyRendezvousDocument,
) -> Option<u16> {
    let body = br#"{"jsonrpc":"2.0","id":9,"method":"tools/list"}"#;
    let header = format!(
        "POST {REGISTERED_TOOL_PROXY_HTTP_PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nX-Swallowtail-Lease-Generation: 1\r\nX-Swallowtail-Transport-Generation: 1\r\nX-Swallowtail-Server-Name: swallowtail-registered-tools\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
        document.bearer,
        body.len(),
    );
    stream.write_all(header.as_bytes()).ok()?;
    stream.write_all(body).ok()?;
    stream.flush().ok()?;
    let mut header = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        stream.read_exact(&mut byte).ok()?;
        header.push(byte[0]);
        if header.len() > 8192 {
            return None;
        }
        if header.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = std::str::from_utf8(&header[..header.len() - 4]).ok()?;
    let status = text
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .parse::<u16>()
        .ok()?;
    let length = text
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))?
        .1
        .trim()
        .parse::<usize>()
        .ok()?;
    let mut remaining = length;
    let mut chunk = [0_u8; 1024];
    while remaining > 0 {
        let want = remaining.min(chunk.len());
        stream.read_exact(&mut chunk[..want]).ok()?;
        remaining -= want;
    }
    Some(status)
}

fn raw_post(stream: &mut TcpStream, bearer: &str, body: &[u8]) -> (u16, Vec<u8>) {
    raw_post_with_identity(stream, bearer, 1, 1, body)
}

fn raw_post_with_identity(
    stream: &mut TcpStream,
    bearer: &str,
    lease_generation: u64,
    transport_generation: u64,
    body: &[u8],
) -> (u16, Vec<u8>) {
    let header = format!(
        "POST {REGISTERED_TOOL_PROXY_HTTP_PATH} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nX-Swallowtail-Lease-Generation: {lease_generation}\r\nX-Swallowtail-Transport-Generation: {transport_generation}\r\nX-Swallowtail-Server-Name: swallowtail-registered-tools\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
        body.len(),
    );
    let (header, terminator_end) = header.as_bytes().split_at(header.len() - 2);
    stream.write_all(header).expect("partial request header");
    stream
        .write_all(terminator_end)
        .expect("end of request header");
    for chunk in body.chunks(8192) {
        stream.write_all(chunk).expect("request body chunk");
    }
    stream.flush().expect("request flush");
    read_response(stream)
}

fn watcher_post(stream: &mut TcpStream, bearer: &str, body: &[u8]) -> (u16, Vec<u8>) {
    let header = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {bearer}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len(),
    );
    stream.write_all(header.as_bytes()).expect("request header");
    stream.write_all(body).expect("request body");
    stream.flush().expect("request flush");
    read_response(stream)
}

fn read_response(stream: &mut TcpStream) -> (u16, Vec<u8>) {
    let mut header = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        stream.read_exact(&mut byte).expect("response header");
        header.push(byte[0]);
        if header.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = std::str::from_utf8(&header[..header.len() - 4]).expect("response headers");
    let mut lines = text.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .expect("response status");
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .expect("response length");
    let mut response = vec![0_u8; length];
    stream.read_exact(&mut response).expect("response body");
    (status, response)
}

struct FakeSdk {
    process: Box<dyn ProcessHandle>,
    calls: Arc<AtomicUsize>,
}

impl FakeSdk {
    fn spawn(
        local: &LocalHostServices,
        launch: &RegisteredToolProxyLaunch,
        calls: Arc<AtomicUsize>,
    ) -> Self {
        let process = block_on(local.process_host().start(
            ScopeId::new("fixture.scope").expect("scope"),
            launch.process_request().clone(),
        ));
        let process = process.expect("courier process starts through the host launcher");
        Self { process, calls }
    }

    fn request(&mut self, request: &[u8]) -> String {
        let mut bytes = request.to_vec();
        bytes.push(b'\n');
        block_on(self.process.write_stdin(ProcessInputChunk::new(bytes)))
            .expect("SDK writes one JSONL request");
        self.read_stdout_line()
    }

    fn can_use_tool(&self, name: &str) -> bool {
        name == "swallowtail.conformance/reconcile"
    }

    fn call_tool(&mut self, name: &str, arguments: &str) -> Option<String> {
        self.call_tool_with_id(3, name, arguments)
    }

    fn call_tool_with_id(&mut self, id: u64, name: &str, arguments: &str) -> Option<String> {
        if !self.can_use_tool(name) {
            return None;
        }
        let request = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"tools/call\",\"params\":{{\"name\":{name:?},\"arguments\":{arguments}}}}}"
        );
        Some(self.request(request.as_bytes()))
    }

    fn dispatch_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn notify(&mut self, request: &[u8]) {
        let mut bytes = request.to_vec();
        bytes.push(b'\n');
        block_on(self.process.write_stdin(ProcessInputChunk::new(bytes)))
            .expect("SDK writes one notification");
    }

    fn read_stdout_line(&mut self) -> String {
        let mut output = Vec::new();
        loop {
            let chunk = block_on(self.process.read_output())
                .expect("SDK reads courier output")
                .expect("courier remains alive");
            if chunk.stream() == ProcessOutputStream::Stdout {
                output.extend_from_slice(chunk.bytes());
                if output.contains(&b'\n') {
                    return String::from_utf8(output).expect("JSON response is UTF-8");
                }
            }
        }
    }

    fn close(&mut self) {
        block_on(self.process.close_stdin()).expect("SDK closes courier input");
        let _ = block_on(self.process.wait());
    }
}

fn tool_id() -> RegisteredToolId {
    RegisteredToolId::new(
        RegisteredToolNamespace::new("swallowtail.conformance").expect("namespace"),
        RegisteredToolLocalName::new("reconcile").expect("local name"),
    )
}

fn native_tool_id() -> RegisteredToolId {
    RegisteredToolId::new(
        RegisteredToolNamespace::new("swallowtail.conformance").expect("namespace"),
        RegisteredToolLocalName::new("native-client").expect("local name"),
    )
}

fn snapshot(
    host_id: &ExecutionHostId,
    executable: ExecutableRef,
    environment: EnvironmentRef,
) -> RegisteredToolSnapshot {
    snapshot_with_kind(
        host_id,
        executable,
        environment,
        RegisteredToolExecutionKind::Mcp,
    )
}

fn snapshot_with_kind(
    host_id: &ExecutionHostId,
    executable: ExecutableRef,
    environment: EnvironmentRef,
    kind: RegisteredToolExecutionKind,
) -> RegisteredToolSnapshot {
    snapshot_with_declarations(host_id, executable, environment, [(tool_id(), kind)])
}

fn snapshot_with_declarations(
    host_id: &ExecutionHostId,
    executable: ExecutableRef,
    environment: EnvironmentRef,
    declarations: impl IntoIterator<Item = (RegisteredToolId, RegisteredToolExecutionKind)>,
) -> RegisteredToolSnapshot {
    RegisteredToolSnapshot::new(RegisteredToolSnapshotInput {
        server_id: RegisteredServerId::new("swallowtail-registered-tools").expect("server"),
        revision: RegisteredServerRevision::new("fixture-1").expect("revision"),
        execution_host_id: host_id.clone(),
        declarations: declarations
            .into_iter()
            .enumerate()
            .map(|(index, (id, kind))| {
                RegisteredToolDeclaration::new(
                    id,
                    kind,
                    schema(&format!("input-{index}"), &format!("sha256:input-{index}")),
                    schema(
                        &format!("output-{index}"),
                        &format!("sha256:output-{index}"),
                    ),
                    RegisteredToolEffectPosture::ReadOnly,
                    RegisteredToolRetryPosture::NeverRetry,
                    RegisteredToolBounds::ceiling(),
                )
                .expect("declaration")
            })
            .collect(),
        transports: vec![
            RegisteredToolTransportSupport::new(
                RegisteredToolTransport::PrivateLoopbackHttp,
                [
                    RegisteredToolProtocolVersion::new(
                        REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION,
                    )
                    .expect("protocol"),
                ],
            )
            .expect("transport"),
        ],
        required_services: [].into_iter().collect(),
        credential_references: Vec::new(),
        executable_recipes: vec![executable],
        environment_recipes: vec![environment],
        bounds: RegisteredToolBounds::ceiling(),
        source: RegisteredToolSource::new(
            RegisteredToolSourceId::new("fixture.source").expect("source"),
            swallowtail_runtime::MonotonicInstant::from_ticks(1),
        ),
    })
    .expect("snapshot")
}

fn schema(label: &str, digest: &str) -> swallowtail_runtime::RegisteredToolSchema {
    swallowtail_runtime::RegisteredToolSchema::new(
        RegisteredToolSchemaNamespace::new(format!("fixture.{label}")).expect("schema namespace"),
        RegisteredToolSchemaMediaType::new("application/json").expect("schema media type"),
        RegisteredToolSchemaDialect::new("json-schema-2020-12").expect("schema dialect"),
        RegisteredServerRevision::new("fixture-1").expect("schema revision"),
        RegisteredToolSchemaDigest::new(digest).expect("schema digest"),
        RegisteredToolSchemaDocument::new(r#"{"type":"object"}"#).expect("schema document"),
    )
}
