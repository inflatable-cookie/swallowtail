#![allow(dead_code)]

#[path = "acp_support/mod.rs"]
mod support;

#[path = "acp_support/discovery.rs"]
mod discovery_support;

#[path = "acp_recovery_design.rs"]
mod recovery_design;

use discovery_support::DiscoveryHost;
use futures_executor::block_on;
use futures_util::StreamExt;
use support::{FixtureHost, Scenario};
use swallowtail_adapter_opencode::{
    OPENCODE_ACP_AXIS, OPENCODE_ACP_EXECUTABLE_NAME, OPENCODE_ACP_HOST_ACCOUNT_AUDIENCE,
    OPENCODE_ACP_HTTP_MCP_PLACEMENT, OPENCODE_ACP_LATEST_QUALIFIED_VERSION,
    OPENCODE_ACP_MCP_SERVER_NAME, OpenCodeAcpPreparationInput, OpenCodeAcpPreparationProbe,
    OpenCodeAcpRemoteMcpPlacement, OpenCodeAcpSessionProfileInput, OpenCodeAcpStdioMcpServer,
    opencode_acp_host_account_access_profile, prepare_opencode_acp,
};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, Capability, CapabilityRequirement,
    ConfiguredInstanceId, CredentialMechanism, CredentialState, EndpointAudience,
    EndpointAuthorization, EntitlementMetering, EntitlementState, ExecutionHostId,
    InstanceRevision, InterfaceVersionAxis, RuntimeReadiness, SupportAuthority,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef,
    InstalledExecutableTarget, MonotonicInstant, OperationContent, PreparedAccessEvidence,
    ProviderObservation, RequestId, RuntimeEventKind, RuntimeTurnId, ScopeId, TerminalStatus,
    TurnRequest, WorkingResourceRef, WorkingStateRestorationOutcome,
};
use swallowtail_testkit::assert_prepared_operation_evidence_matches_plan;

#[test]
fn prepared_session_names_opencode_acp_and_release_then_drains_one_prompt() {
    let host_id = ExecutionHostId::new("fixture.prepared.local").expect("host");
    let discovery = DiscoveryHost::new(OPENCODE_ACP_LATEST_QUALIFIED_VERSION);
    let operation = FixtureHost::new(Scenario::Success);
    let mut services = discovery.services(host_id.clone());
    services = services.with_working_resource(
        operation
            .services(host_id.clone())
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    let prepared = block_on(prepare_opencode_acp(
        preparation_input(host_id.clone()),
        probe(),
        services,
    ))
    .expect("OpenCode ACP prepares");
    assert_eq!(
        discovery
            .observed_process()
            .expect("version probe ran")
            .arguments,
        ["--version"]
    );
    assert_eq!(
        prepared.observation().version().axis().as_str(),
        OPENCODE_ACP_AXIS
    );
    assert_eq!(
        prepared.observation().version().version().as_str(),
        OPENCODE_ACP_LATEST_QUALIFIED_VERSION
    );
    assert_eq!(
        prepared.access_profile().endpoint_audience().as_str(),
        OPENCODE_ACP_HOST_ACCOUNT_AUDIENCE
    );
    assert!(prepared.access_profile().credential_reference().is_none());
    assert_eq!(
        prepared.access_profile().support_authority(),
        SupportAuthority::ProviderSupported
    );
    assert_eq!(
        prepared.instance().driver_id().as_str(),
        "swallowtail.opencode.acp"
    );

    let session = prepared
        .prepare_session(session_input("prompt"))
        .expect("session prepares");
    assert_prepared_operation_evidence_matches_plan(session.evidence(), session.plan());
    assert_eq!(
        session.plan().driver_identity().id().as_str(),
        "swallowtail.opencode.acp"
    );
    let versions: Vec<_> = session
        .plan()
        .interface_versions()
        .map(|binding| {
            (
                binding.axis().as_str().to_owned(),
                binding.version().as_str().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        versions,
        [(
            OPENCODE_ACP_AXIS.to_owned(),
            OPENCODE_ACP_LATEST_QUALIFIED_VERSION.to_owned()
        )]
    );
    assert!(session.plan().credential_reference().is_none());
    assert_eq!(
        session.plan().access_status().support_authority(),
        SupportAuthority::ProviderSupported
    );
    assert!(session.request().deadline().is_none());

    let operation_services = operation.services(host_id);
    let mut handle = block_on(session.open_session(operation_services.clone())).expect("opens");
    let mut turn = block_on(handle.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("opencode-prepared-turn").expect("turn"),
            OperationContent::new("private fixture prompt").expect("prompt"),
        ),
        operation_services.clone(),
    ))
    .expect("turn starts");
    let events = block_on(turn.take_events().expect("events").collect::<Vec<_>>())
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .expect("events parse");
    let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
    assert!(!events.is_empty());
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(
        terminal
            .output()
            .map(swallowtail_runtime::OperationContent::as_str),
        Some("fixture response.")
    );
    assert_eq!(operation.observed_process().arguments, ["acp", "--pure"]);
    assert!(
        !operation
            .observed_process()
            .arguments
            .iter()
            .any(|argument| argument == "--port" || argument == "--yolo")
    );
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(handle.close(operation.cleanup_request(), operation_services)),
        CleanupOutcome::Clean
    );
    assert_eq!(operation.releases(), 1);
}

#[test]
fn prepared_session_replays_shipped_terminal_evidence_and_joins_close() {
    for (version, case, deltas, failure_code) in [
        (
            "1.19.5",
            "workflow-answer",
            &["Fixture workflow answer"][..],
            None,
        ),
        (
            "1.19.5",
            "workflow-failed",
            &["Fixture workflow answer"][..],
            Some("swallowtail.opencode.acp.request_rejected"),
        ),
        (
            "1.19.5",
            "refusal",
            &["Fixture answer"][..],
            Some("swallowtail.opencode.acp.stop_reason_unsupported"),
        ),
        (
            "1.19.6",
            "overflow-recovered",
            &["Fixture summary", "Fixture answer"][..],
            None,
        ),
        (
            "1.19.6",
            "overflow-after-summary",
            &["Fixture summary"][..],
            Some("swallowtail.opencode.acp.request_rejected"),
        ),
        (
            "1.19.6",
            "overflow-recovered-twice",
            &[
                "Fixture summary one. ",
                "Fixture summary two. ",
                "Fixture answer.",
            ][..],
            None,
        ),
    ] {
        let host_id = ExecutionHostId::new("fixture.prepared.terminal").expect("host");
        let operation = FixtureHost::with_version(Scenario::ShippedPrompt(case), version);
        let services = operation.services(host_id.clone());
        let session = prepare_version(host_id, version)
            .prepare_session(session_input(case).with_http_mcp_placement(http_placement()))
            .expect("the replay uses the existing unverified session path");
        assert!(
            !session
                .plan()
                .supports_capability_requirement(&CapabilityRequirement::new(
                    Capability::ProviderManagedRecovery,
                    [],
                ))
        );
        let mut handle = block_on(session.open_session(services.clone())).expect("session opens");
        let mut turn = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new(case).expect("turn identity"),
                OperationContent::new("Fixture question").expect("prompt"),
            ),
            services.clone(),
        ))
        .expect("one prompt starts");
        let (events, outcome) = block_on(async {
            futures_util::join!(
                turn.take_events().expect("events").collect::<Vec<_>>(),
                turn.take_terminal_outcome().expect("terminal outcome"),
            )
        });
        let events: Vec<_> = events
            .into_iter()
            .collect::<Result<_, _>>()
            .expect("events decode");
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind() == &RuntimeEventKind::OutputDelta)
                .map(|event| event.content().expect("delta text").as_str())
                .collect::<Vec<_>>(),
            deltas,
            "{case}",
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind() == &RuntimeEventKind::Progress)
                .count(),
            1,
            "{case}: only the available-commands update emits progress",
        );
        assert!(!events.iter().any(|event| matches!(
            event.kind(),
            RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(_))
        )));
        match (outcome.status(), failure_code) {
            (TerminalStatus::Completed, None) => {}
            (TerminalStatus::RuntimeFailed(diagnostic), Some(expected)) => {
                assert_eq!(diagnostic.code(), expected, "{case}");
                assert!(!format!("{diagnostic:?}").contains("private fixture detail"));
            }
            (actual, expected) => {
                panic!("{case}: terminal {actual:?}, expected failure {expected:?}")
            }
        }
        assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
        assert_eq!(
            block_on(handle.close(operation.cleanup_request(), services)),
            CleanupOutcome::Clean,
        );
        let writes = operation.writes();
        assert_eq!(
            writes
                .iter()
                .filter_map(|message| message["method"].as_str())
                .collect::<Vec<_>>(),
            [
                "initialize",
                "session/new",
                "session/prompt",
                "session/close"
            ],
            "{case}",
        );
        let servers = writes[1]["params"]["mcpServers"]
            .as_array()
            .expect("MCP array");
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0]["name"], OPENCODE_ACP_MCP_SERVER_NAME);
        assert_eq!(servers[0]["type"], "http");
        assert_eq!(operation.observed_process().arguments, ["acp", "--pure"]);
        assert_eq!(operation.releases(), 1);
    }
}

#[test]
fn prepared_newer_session_observes_mcp_permission_and_cancels_the_same_session() {
    for version in ["1.19.5", "1.19.6"] {
        let host_id = ExecutionHostId::new("fixture.prepared.permission").expect("host");
        let session = prepare_version(host_id.clone(), version)
            .prepare_session(session_input("permission").with_http_mcp_placement(http_placement()))
            .expect("fixture session prepares");
        let operation = FixtureHost::with_version(Scenario::ShippedPrompt("mcp-observe"), version);
        let services = operation.services(host_id);
        let mut handle = block_on(session.open_session(services.clone())).expect("session opens");
        let mut turn = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("permission").expect("turn identity"),
                OperationContent::new("Fixture question").expect("prompt"),
            ),
            services.clone(),
        ))
        .expect("one prompt starts");
        let (events, outcome) = block_on(async {
            futures_util::join!(
                turn.take_events().expect("events").collect::<Vec<_>>(),
                turn.take_terminal_outcome().expect("terminal outcome"),
            )
        });
        let TerminalStatus::ProviderRequestObserved(permission) = outcome.status() else {
            panic!("permission must end the turn, got {:?}", outcome.status());
        };
        let events: Vec<_> = events
            .into_iter()
            .collect::<Result<_, _>>()
            .expect("events decode");
        assert!(events.iter().any(|event| matches!(
            event.kind(),
            RuntimeEventKind::Activity(activity)
                if activity.kind() == &swallowtail_runtime::ActivityKind::ProviderOwnedTool
        )));
        assert!(events.iter().any(|event| matches!(
            event.kind(),
            RuntimeEventKind::ProviderObservation(ProviderObservation::RequestCorrelation(reference))
                if reference == permission.provider_request_ref()
        )));
        assert!(turn.take_callbacks().is_none());
        assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
        assert_eq!(
            block_on(handle.close(operation.cleanup_request(), services)),
            CleanupOutcome::Clean,
        );
        let writes = operation.writes();
        let cancel = writes
            .iter()
            .find(|message| message["method"] == "session/cancel")
            .expect("same session cancel");
        assert_eq!(
            cancel["params"]["sessionId"],
            writes[2]["params"]["sessionId"]
        );
        let response = writes
            .iter()
            .find(|message| message["id"] == 900)
            .expect("correlated permission response");
        assert_eq!(
            response["result"]["outcome"],
            serde_json::json!({"outcome":"cancelled"})
        );
        assert_eq!(operation.releases(), 1);
    }
}

#[test]
fn shipped_acp_evidence_binds_all_executables_and_the_changed_history_and_retry() {
    let proof: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/opencode-acp-1.19-proof/shipped-observations.json"
    ))
    .expect("valid shipped observations");
    let identity: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/opencode-http-1.19.6/native-inventory.json"
    ))
    .expect("valid native inventory");
    assert_eq!(proof["argv"], serde_json::json!(["acp", "--pure"]));
    assert_eq!(proof["executable_axis"], OPENCODE_ACP_AXIS);
    for (version, replaced) in [("1.19.4", 0), ("1.19.5", 0), ("1.19.6", 11)] {
        let darwin = &identity[version]["opencode-darwin-arm64"];
        assert_eq!(
            proof["darwin_arm64"][version]["executable_sha256"],
            darwin["github_files"]["opencode"],
        );
        assert_eq!(
            proof["darwin_arm64"][version]["npm_tarball_sha256"],
            darwin["npm_tarball_sha256"],
        );
        let image = &proof["image_history"][version];
        assert_eq!(image["stored_images_match"], 34);
        assert_eq!(image["frames"][0]["attachments"], 34);
        assert_eq!(image["model_requests"][1]["replaced"], replaced);
        assert_eq!(
            image["model_requests"][1]["sent"],
            serde_json::json!((replaced..34).collect::<Vec<_>>()),
        );
        let retry = proof["gitlab"]
            .as_array()
            .expect("GitLab cases")
            .iter()
            .find(|case| case["version"] == version && case["scenario"] == "gateway-retry")
            .expect("same-prompt gateway retry evidence");
        let gateway = retry["gateway"].as_array().expect("gateway attempts");
        assert_eq!(gateway.len(), 2);
        assert_eq!(gateway[0]["response"], "unauthorized");
        assert_eq!(gateway[1]["response"], "end_turn");
        assert_eq!(gateway[0]["model"], gateway[1]["model"]);
        assert_ne!(gateway[0]["grant_ordinal"], gateway[1]["grant_ordinal"]);
    }
}

#[test]
fn native_recovery_evidence_preserves_distinct_prompt_counts_and_wire_truth() {
    use serde_json::{Value, json};

    let proof: Value = serde_json::from_str(include_str!(
        "fixtures/opencode-acp-1.19-proof/native-recovery-producer.json"
    ))
    .expect("valid native recovery observations");
    assert_eq!(proof["axis"], OPENCODE_ACP_AXIS);
    assert_eq!(proof["argv"], json!(["acp", "--pure"]));
    for version in ["1.19.4", "1.19.5", "1.19.6"] {
        let gateway = &proof["gateway"][version];
        let retried = &gateway["cases"]["retry-each-step"];
        let control = &gateway["cases"]["mcp-allow"];
        assert_eq!(gateway["same_step_request_repeated"], json!([true, true]));
        assert_eq!(gateway["tool_result_in_second_step"], true);
        assert_eq!(retried["mcp_tool_calls"], 1);
        assert_eq!(
            retried["gateway_responses"],
            json!(["unauthorized", "tool", "unauthorized", "end_turn"]),
        );
        assert_eq!(control["gateway_responses"], json!(["tool", "end_turn"]));
        assert_eq!(retried["prompt_wire"], control["prompt_wire"], "{version}");
    }

    let overflow = proof["overflow"].as_array().expect("overflow cases");
    let case = |mode| {
        overflow
            .iter()
            .find(|row| row["version"] == "1.19.6" && row["mode"] == mode)
            .expect("exact 1.19.6 observation")
    };
    let recovered = case("default");
    assert_eq!(
        recovered["model_steps"],
        json!(["answer", "summary", "answer", "summary", "answer"]),
    );
    assert_eq!(recovered["completed_summaries_in_scratch"], 2);
    let control = case("control-text");
    assert_eq!(control["model_steps"], json!(["answer"]));
    assert_eq!(recovered["assistant_text"], control["assistant_text"]);
    assert_eq!(recovered["terminal"], "end_turn");
    assert_eq!(case("cancel-second-summary")["terminal"], "cancelled");
    for mode in ["config-disabled", "env-disabled"] {
        assert_eq!(case(mode)["model_steps"], json!(["answer"]));
        assert_eq!(case(mode)["terminal"], "ContextOverflowError");
    }
}

#[test]
fn prepared_session_can_bind_the_admitted_stdio_mcp_name() {
    let host_id = ExecutionHostId::new("fixture.prepared.mcp").expect("host");
    let prepared = prepare(host_id.clone());
    let session = prepared
        .prepare_session(session_input("mcp").with_stdio_mcp_server(
            OpenCodeAcpStdioMcpServer::new(
                OPENCODE_ACP_MCP_SERVER_NAME,
                "/usr/bin/echo-mcp",
                Vec::<String>::new(),
                Vec::<(String, String)>::new(),
            ),
        ))
        .expect("session prepares");
    let operation = FixtureHost::new(Scenario::Success);
    let handle =
        block_on(session.open_session(operation.services(host_id.clone()))).expect("opens");
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["name"] == OPENCODE_ACP_MCP_SERVER_NAME
    }));
    assert_eq!(
        block_on(handle.close(operation.cleanup_request(), operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn working_state_restoration_carries_the_prepared_stdio_mcp_declaration() {
    let host_id = ExecutionHostId::new("fixture.prepared.restore-mcp").expect("host");
    let prepared = prepare(host_id.clone());
    let session = prepared
        .prepare_session(session_input("restore-mcp").with_stdio_mcp_server(
            OpenCodeAcpStdioMcpServer::new(
                OPENCODE_ACP_MCP_SERVER_NAME,
                "/usr/bin/echo-mcp",
                Vec::<String>::new(),
                Vec::<(String, String)>::new(),
            ),
        ))
        .expect("session prepares");
    let operation = FixtureHost::new(Scenario::Success);
    let restoration = session
        .prepare_working_state_restoration(RuntimeTurnId::new("interrupted-mcp").expect("turn"));
    let WorkingStateRestorationOutcome::SessionReplaced(replaced) =
        block_on(restoration.restore(operation.services(host_id.clone()))).expect("restores")
    else {
        panic!("OpenCode ACP restoration is a fresh session replacement");
    };
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["name"] == OPENCODE_ACP_MCP_SERVER_NAME
    }));
    let (_, handle) = replaced.into_parts();
    assert_eq!(
        block_on(handle.close(operation.cleanup_request(), operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

const HTTP_CANARY_URL: &str = "http://127.0.0.1:9/mcp/g06-019-redaction-canary";
const HTTP_CANARY_HEADER: &str = "Bearer g06-019-redaction-canary";

fn http_placement() -> OpenCodeAcpRemoteMcpPlacement {
    OpenCodeAcpRemoteMcpPlacement::new(
        OPENCODE_ACP_MCP_SERVER_NAME,
        HTTP_CANARY_URL,
        vec![("Authorization".to_owned(), HTTP_CANARY_HEADER.to_owned())],
    )
}

fn assert_http_secrets_redacted(value: &impl std::fmt::Debug) {
    let rendered = format!("{value:?}");
    assert!(
        !rendered.contains(HTTP_CANARY_URL),
        "debug leaked the URL: {rendered}"
    );
    assert!(
        !rendered.contains(HTTP_CANARY_HEADER),
        "debug leaked a header value: {rendered}"
    );
}

#[test]
fn prepared_session_can_bind_the_admitted_http_mcp_placement() {
    let host_id = ExecutionHostId::new("fixture.prepared.http-mcp").expect("host");
    let prepared = prepare(host_id.clone());
    let session = prepared
        .prepare_session(session_input("http-mcp").with_http_mcp_placement(http_placement()))
        .expect("session prepares");
    assert_http_secrets_redacted(&session);
    assert_http_secrets_redacted(session.plan());
    assert_http_secrets_redacted(session.evidence());
    let contribution = session
        .consumer_route_projection_contribution(
            swallowtail_runtime::ConsumerRouteProjectionSourceId::new(
                "opencode.acp.prepared-session",
            )
            .expect("source"),
        )
        .expect("projects");
    assert_http_secrets_redacted(&contribution);
    let placement = contribution
        .selection_rows()
        .find(|row| {
            row.identity()
                .namespaced_extension()
                .is_some_and(|extension| extension.semantic_id() == "mcp.placement")
        })
        .expect("HTTP placement is named");
    let values = match placement
        .control_value()
        .expect("placement names values")
        .domain()
    {
        swallowtail_runtime::ConsumerRouteValueDomain::Enumerated(values) => values,
        other => panic!("placement must be enumerated, got {other:?}"),
    };
    let texts: Vec<&str> = values.values().map(|value| value.as_str()).collect();
    assert!(texts.contains(&OPENCODE_ACP_HTTP_MCP_PLACEMENT));
    assert!(texts.contains(&OPENCODE_ACP_MCP_SERVER_NAME));
    assert!(
        !texts
            .iter()
            .any(|value| value.contains("g06-019-redaction-canary"))
    );
    let operation = FixtureHost::new(Scenario::Success);
    let handle =
        block_on(session.open_session(operation.services(host_id.clone()))).expect("opens");
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["type"] == "http"
            && message["params"]["mcpServers"][0]["url"] == HTTP_CANARY_URL
            && message["params"]["mcpServers"][0]["headers"][0]["value"] == HTTP_CANARY_HEADER
    }));
    assert_eq!(
        block_on(handle.close(operation.cleanup_request(), operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn working_state_restoration_carries_the_prepared_http_mcp_declaration() {
    let host_id = ExecutionHostId::new("fixture.prepared.restore-http-mcp").expect("host");
    let prepared = prepare(host_id.clone());
    let session = prepared
        .prepare_session(
            session_input("restore-http-mcp").with_http_mcp_placement(http_placement()),
        )
        .expect("session prepares");
    let operation = FixtureHost::new(Scenario::Success);
    let restoration = session.prepare_working_state_restoration(
        RuntimeTurnId::new("interrupted-http-mcp").expect("turn"),
    );
    let WorkingStateRestorationOutcome::SessionReplaced(replaced) =
        block_on(restoration.restore(operation.services(host_id.clone()))).expect("restores")
    else {
        panic!("OpenCode ACP restoration is a fresh session replacement");
    };
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["type"] == "http"
            && message["params"]["mcpServers"][0]["url"] == HTTP_CANARY_URL
    }));
    let (_, handle) = replaced.into_parts();
    assert_eq!(
        block_on(handle.close(operation.cleanup_request(), operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn prepared_session_refuses_stdio_and_http_mcp_together() {
    let host_id = ExecutionHostId::new("fixture.prepared.mcp-conflict").expect("host");
    let prepared = prepare(host_id.clone());
    let session = prepared
        .prepare_session(
            session_input("mcp-conflict")
                .with_stdio_mcp_server(OpenCodeAcpStdioMcpServer::new(
                    OPENCODE_ACP_MCP_SERVER_NAME,
                    "/usr/bin/echo-mcp",
                    Vec::<String>::new(),
                    Vec::<(String, String)>::new(),
                ))
                .with_http_mcp_placement(http_placement()),
        )
        .expect("input can name both before open");
    let operation = FixtureHost::new(Scenario::Success);
    let error = match block_on(session.open_session(operation.services(host_id))) {
        Err(error) => error,
        Ok(_) => panic!("stdio and HTTP together must refuse"),
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.opencode.acp.mcp_entry_conflict"
    );
    assert_http_secrets_redacted(&error);
    assert!(
        !operation
            .writes()
            .iter()
            .any(|message| message["method"] == "session/new")
    );
}

#[test]
fn accepted_older_v1_executable_prepares() {
    let host_id = ExecutionHostId::new("fixture.prepared.v1").expect("host");
    let discovery = DiscoveryHost::new("1.18.18");
    let operation = FixtureHost::new(Scenario::Success);
    let mut services = discovery.services(host_id.clone());
    services = services.with_working_resource(
        operation
            .services(host_id.clone())
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    let prepared = block_on(prepare_opencode_acp(
        preparation_input(host_id),
        probe(),
        services,
    ))
    .expect("v1 prepares as accepted-but-older");
    assert_eq!(
        prepared.observation().version().version().as_str(),
        "1.18.18"
    );
}

#[test]
fn preparation_rejects_access_axis_and_package_drift_before_acp_work() {
    let host_id = ExecutionHostId::new("fixture.prepared.reject").expect("host");
    let prepared = prepare(host_id.clone());
    let wrong_host = ExecutionHostId::new("fixture.prepared.other").expect("host");
    assert!(
        prepared
            .validate_execution_binding(&wrong_host, prepared.target())
            .is_err()
    );

    let discovery = DiscoveryHost::new(OPENCODE_ACP_LATEST_QUALIFIED_VERSION);
    let wrong_access = AccessProfile::new(
        AccessProfileId::new("opencode.acp.fixture.host-account").expect("access"),
        CredentialMechanism::LocalUnauthenticated,
        EntitlementMetering::Unknown,
        EndpointAudience::new("wrong.audience").expect("audience"),
        SupportAuthority::ProviderSupported,
    );
    let error = block_on(prepare_opencode_acp(
        OpenCodeAcpPreparationInput::new(
            ConfiguredInstanceId::new("opencode.acp.fixture.instance").expect("instance"),
            InstanceRevision::new("1").expect("revision"),
            host_id.clone(),
            target(),
            EnvironmentRef::new("opencode.acp.fixture.isolated").expect("environment"),
            wrong_access,
            evidence(),
        ),
        probe(),
        discovery.services(host_id.clone()),
    ))
    .expect_err("access drift fails");
    assert_eq!(
        error.diagnostic().safe().code(),
        "swallowtail.opencode.acp.preparation.access_profile_rejected"
    );
    assert!(discovery.observed_process().is_none());

    let axis_host = DiscoveryHost::new(OPENCODE_ACP_LATEST_QUALIFIED_VERSION);
    let error = block_on(prepare_opencode_acp(
        OpenCodeAcpPreparationInput::new(
            ConfiguredInstanceId::new("opencode.acp.fixture.instance").expect("instance"),
            InstanceRevision::new("1").expect("revision"),
            host_id.clone(),
            InstalledExecutableTarget::new(
                ExecutableRef::new(format!("/fixture/bin/{OPENCODE_ACP_EXECUTABLE_NAME}"))
                    .expect("executable"),
                InterfaceVersionAxis::new("opencode-acp.tcp-port").expect("axis"),
            ),
            EnvironmentRef::new("opencode.acp.fixture.isolated").expect("environment"),
            opencode_acp_host_account_access_profile(
                AccessProfileId::new("opencode.acp.fixture.host-account").expect("access"),
            ),
            evidence(),
        ),
        probe(),
        axis_host.services(host_id.clone()),
    ))
    .expect_err("tcp-port axis is not this route");
    assert_eq!(
        error.diagnostic().safe().code(),
        "swallowtail.opencode.acp.preparation.target_axis_mismatch"
    );
    assert!(axis_host.observed_process().is_none());

    let newer_host = ExecutionHostId::new("fixture.prepared.newer").expect("host");
    let newer = DiscoveryHost::new("not-a-version");
    let error = block_on(prepare_opencode_acp(
        preparation_input(newer_host.clone()),
        probe(),
        newer.services(newer_host),
    ))
    .expect_err("malformed version fails");
    assert_eq!(
        error.stage(),
        swallowtail_runtime::PreparationStage::VersionParse
    );
    assert_eq!(
        newer.observed_process().expect("probe ran").arguments,
        ["--version"]
    );
}

#[test]
fn session_prepare_fails_closed_without_working_resource_authority() {
    let host_id = ExecutionHostId::new("fixture.prepared.no-resource").expect("host");
    let discovery = DiscoveryHost::new(OPENCODE_ACP_LATEST_QUALIFIED_VERSION);
    let prepared = block_on(prepare_opencode_acp(
        preparation_input(host_id.clone()),
        probe(),
        discovery.services(host_id),
    ))
    .expect("discovery does not require a working resource");
    let error = prepared
        .prepare_session(session_input("missing-resource"))
        .expect_err("session preflight requires working-resource authority");
    assert_eq!(
        error.stage(),
        swallowtail_runtime::PreparationStage::Preflight
    );
}

fn prepare(
    host_id: ExecutionHostId,
) -> swallowtail_adapter_opencode::OpenCodeAcpPreparedIntegration {
    prepare_version(host_id, OPENCODE_ACP_LATEST_QUALIFIED_VERSION)
}

fn prepare_version(
    host_id: ExecutionHostId,
    version: &str,
) -> swallowtail_adapter_opencode::OpenCodeAcpPreparedIntegration {
    let discovery = DiscoveryHost::new(version);
    let operation = FixtureHost::new(Scenario::Success);
    let mut services = discovery.services(host_id.clone());
    services = services.with_working_resource(
        operation
            .services(host_id.clone())
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    block_on(prepare_opencode_acp(
        preparation_input(host_id),
        probe(),
        services,
    ))
    .expect("OpenCode ACP prepares")
}

fn preparation_input(host_id: ExecutionHostId) -> OpenCodeAcpPreparationInput {
    OpenCodeAcpPreparationInput::new(
        ConfiguredInstanceId::new("opencode.acp.fixture.instance").expect("instance"),
        InstanceRevision::new("1").expect("revision"),
        host_id,
        target(),
        EnvironmentRef::new("opencode.acp.fixture.isolated").expect("environment"),
        opencode_acp_host_account_access_profile(
            AccessProfileId::new("opencode.acp.fixture.host-account").expect("access"),
        ),
        evidence(),
    )
}

fn session_input(id: &str) -> OpenCodeAcpSessionProfileInput {
    OpenCodeAcpSessionProfileInput::new(
        RequestId::new(format!("opencode.acp.fixture.session.{id}")).expect("request"),
        WorkingResourceRef::new("opencode.acp.fixture.workspace").expect("resource"),
    )
}

fn probe() -> OpenCodeAcpPreparationProbe {
    OpenCodeAcpPreparationProbe::new(
        RequestId::new("opencode.acp.fixture.probe").expect("request"),
        ScopeId::new("opencode.acp.fixture.probe").expect("scope"),
        Deadline::at(MonotonicInstant::from_ticks(1_000)),
        DiscoveryCancellation::new(),
    )
}

fn target() -> InstalledExecutableTarget {
    InstalledExecutableTarget::new(
        ExecutableRef::new(format!("/fixture/bin/{OPENCODE_ACP_EXECUTABLE_NAME}"))
            .expect("executable"),
        InterfaceVersionAxis::new(OPENCODE_ACP_AXIS).expect("axis"),
    )
}

fn evidence() -> PreparedAccessEvidence {
    PreparedAccessEvidence::caller_asserted(AccessStatus::new(
        AccessProfileId::new("opencode.acp.fixture.host-account").expect("access"),
        CredentialState::NotRequired,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        SupportAuthority::ProviderSupported,
    ))
}
