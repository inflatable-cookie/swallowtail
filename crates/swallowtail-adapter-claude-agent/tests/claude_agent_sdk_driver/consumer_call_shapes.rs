//! Consumer call shapes for the consumer proof (`effigy proof:consumers`).
//!
//! Each case repeats Bovine Desktop's exact `claude-agent.sdk` call sequence
//! from `src/agent/route.rs` against the fake sidecar, because Bovine has no
//! provider-free test that prepares and opens these sessions: the
//! registered-only edit session (`attach_claude_registered`) and the native
//! profiles with the required Longhorn agent-control carrier
//! (`attach_claude_sdk` with `agent_control_carrier::with_agent_control_carrier`).
//! Keep a case in step with Bovine; config/consumer-proof.json pins the
//! revision.

use crate::claude_agent_sdk_driver::registered_tool_route::{courier_binary, preparation_for};
use crate::host_id;
use crate::sdk_support::{
    SdkFixtureHost, SdkScenario, cleanup_request, preparation, preparation_with_deadline,
};
use futures_executor::block_on;
use std::sync::Arc;
use swallowtail_adapter_claude_agent::sdk::registered_tool::{
    CLAUDE_AGENT_SDK_REGISTERED_TOOL_SERVER, ClaudeAgentSdkRegisteredOnlyBinding,
};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkEffort, ClaudeAgentSdkEffortOutcome, ClaudeAgentSdkMcpServer,
    ClaudeAgentSdkMcpServerStatusKind, ClaudeAgentSdkPermissionMode, ClaudeAgentSdkSessionProfile,
    ClaudeAgentSdkTool, prepare_claude_agent_sdk_session,
};
use swallowtail_core::ResourceAccess;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    BoxFuture, Deadline, EnvironmentRef, ExecutableRef, InteractiveSessionHandle, MonotonicInstant,
    RegisteredToolCall, RegisteredToolDispatchContext, RegisteredToolDispatcher,
    RegisteredToolOutcome, RegisteredToolPayload, RegisteredToolResult, RegisteredToolSchemaDigest,
    RegisteredToolSchemaMediaType, RuntimeFailure, SessionOptions,
};
use swallowtail_testkit::{ScriptedAdmissionPort, fixture_admission};

/// Bovine's carrier server name and a subset of Longhorn's pinned
/// `CONTROL_TOOL_NAMES`.
const CARRIER_SERVER: &str = "bovine-agent-control";
const CARRIER_TOOLS: [&str; 3] = ["snapshot", "click", "screenshot"];
const BOVINE_REGISTERED_OPEN_DEADLINE_TICKS: u64 = 30_000_000_000;

struct DesktopDispatcher;

impl RegisteredToolDispatcher for DesktopDispatcher {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        _context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        let payload = RegisteredToolPayload::new(
            RegisteredToolSchemaMediaType::new("application/json").expect("media type"),
            br#"{"ok":true}"#.to_vec(),
            call.binding().effective_bounds().max_result_bytes(),
        )
        .expect("bounded result");
        let result = RegisteredToolResult::new(
            payload,
            RegisteredToolSchemaDigest::new("sha256:output").expect("output digest"),
        );
        Box::pin(std::future::ready(Ok(RegisteredToolOutcome::completed(
            &call, result,
        ))))
    }
}

#[test]
fn bovine_registered_edit_session_binds_its_lease_and_effort_and_opens() {
    let host = host_id("claude-agent-sdk.fixture.bovine-registered-edits");
    let fixture = SdkFixtureHost::new(SdkScenario::McpConnected);
    let courier = courier_binary();
    let executable = ExecutableRef::new("fixture.registered-tool.courier").expect("executable");
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").expect("env");
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable.clone(), courier.path())
        .approve_environment(environment.clone(), [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(Arc::new(DesktopDispatcher))
        .with_registered_tool_clock(Arc::new(fixture.clone()))
        .build_services(host.clone());
    let services = local
        .services()
        .clone()
        .with_process(Arc::new(fixture.clone()))
        .with_credential(Arc::new(fixture.clone()))
        .with_working_resource(Arc::new(fixture.clone()))
        .with_time(Arc::new(fixture.clone()));

    // `attach_claude_registered`: mediated stdio proxy selection, explicit
    // ReadWrite lease, Default permission mode, host and effort.
    let registered = preparation_for(
        host.clone(),
        fixture_admission(Arc::new(ScriptedAdmissionPort::current())),
        executable,
        environment,
    );
    let binding = ClaudeAgentSdkRegisteredOnlyBinding::new(
        registered,
        ResourceAccess::ReadWrite,
        ClaudeAgentSdkPermissionMode::Default,
    )
    .expect("registered-only binding qualifies")
    .with_host(local)
    .with_effort(ClaudeAgentSdkEffort::parse("high").expect("effort parses"));
    let prepared = prepare_claude_agent_sdk_session(
        // This path spawns a real courier. The shared fixture's 10,000-tick
        // deadline leaves only 9 microseconds after its clock starts at tick
        // 1,000, so the handshake could succeed only when it raced ahead of
        // the readiness wait.
        preparation_with_deadline(
            host,
            Deadline::at(MonotonicInstant::from_ticks(
                BOVINE_REGISTERED_OPEN_DEADLINE_TICKS,
            )),
        )
        .with_registered_only_binding(binding)
        .expect("registered-only binding attaches"),
        SessionOptions::default(),
    )
    .expect("registered-only session prepares");
    assert!(prepared.session_profile().is_registered_only());
    assert_eq!(
        prepared.session_profile().resource_access(),
        ResourceAccess::ReadWrite
    );

    let cleanup_services = services.clone();
    let session = block_on(prepared.open_route_session(services)).unwrap_or_else(|error| {
        panic!(
            "registered-only open failed: {}: {}\nCourier process evidence:\n{}",
            error.diagnostic().code(),
            error.diagnostic().message(),
            fixture.courier_evidence(),
        )
    });
    assert_eq!(
        session.effort(),
        ClaudeAgentSdkEffortOutcome::RequestedOnly(ClaudeAgentSdkEffort::High)
    );
    let open = fixture
        .inputs()
        .into_iter()
        .find(|input| input["command"] == "open")
        .expect("open is on the wire");
    let servers = open["params"]["mcpServers"]
        .as_array()
        .expect("the courier is declared");
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0]["name"], CLAUDE_AGENT_SDK_REGISTERED_TOOL_SERVER);
    let _ = block_on(Box::new(session).close(cleanup_request(), cleanup_services));
}

fn bovine_native_profile(edits: bool) -> ClaudeAgentSdkSessionProfile {
    let profile = if edits {
        ClaudeAgentSdkSessionProfile::read_write(ClaudeAgentSdkPermissionMode::AcceptEdits)
    } else {
        ClaudeAgentSdkSessionProfile::new(
            [
                ClaudeAgentSdkTool::Read,
                ClaudeAgentSdkTool::Glob,
                ClaudeAgentSdkTool::Grep,
            ],
            ClaudeAgentSdkPermissionMode::Plan,
        )
        .expect("read-only profile qualifies")
    };
    profile.with_effort(ClaudeAgentSdkEffort::parse("medium").expect("effort parses"))
}

/// `declare_carrier`: a required stdio server, exact argv, an allowlisted
/// environment and the pinned control catalogue.
fn bovine_carrier() -> ClaudeAgentSdkMcpServer {
    ClaudeAgentSdkMcpServer::stdio(
        CARRIER_SERVER,
        "/Applications/Bovine Accelerator.app/Contents/MacOS/longhorn-agent-control-client",
        [
            "--app-id",
            "com.acowtancy.bovine-accelerator",
            "--discovery-dir",
            "/private/instance/discovery",
        ],
        ["HOME"],
        CARRIER_TOOLS,
    )
    .expect("carrier declaration qualifies")
}

#[test]
fn bovine_native_profiles_open_with_the_required_longhorn_carrier() {
    for edits in [false, true] {
        let host = host_id("claude-agent-sdk.fixture.bovine-native-carrier");
        let fixture = SdkFixtureHost::new(SdkScenario::McpConnected);
        let binding = bovine_native_profile(edits)
            .with_mcp_servers([bovine_carrier()])
            .expect("carrier binding qualifies");
        let prepared = prepare_claude_agent_sdk_session(
            preparation(host.clone()).with_mcp_binding(binding),
            SessionOptions::default(),
        )
        .expect("native carrier session prepares");
        assert_eq!(prepared.session_profile().admits_writes(), edits);

        let services = fixture.services(host);
        let cleanup_services = services.clone();
        let session = block_on(prepared.open_route_session(services)).expect("carrier opens");
        let status = session.mcp_server_status();
        assert_eq!(status.len(), 1);
        assert_eq!(status[0].name(), CARRIER_SERVER);
        assert_eq!(
            status[0].kind(),
            ClaudeAgentSdkMcpServerStatusKind::Connected
        );
        let open = fixture
            .inputs()
            .into_iter()
            .find(|input| input["command"] == "open")
            .expect("open is on the wire");
        let tools: Vec<String> = open["params"]["tools"]
            .as_array()
            .expect("tools are declared")
            .iter()
            .filter_map(|tool| tool.as_str().map(str::to_owned))
            .collect();
        for tool in CARRIER_TOOLS {
            let spelling = format!("mcp__{CARRIER_SERVER}__{tool}");
            assert!(tools.contains(&spelling), "{spelling} is admitted");
        }
        assert_eq!(open["params"]["effort"], "medium");
        let _ = block_on(Box::new(session).close(cleanup_request(), cleanup_services));
    }
}
