use crate::support::{FixtureHost, Scenario, close_session, discovery::DiscoveryHost};
use futures_executor::block_on;
use futures_util::StreamExt;
use swallowtail_adapter_acp::{
    AcpHarness, AcpMcpPlacement, AcpPreparationInput, AcpPreparationProbe, AcpPreparedIntegration,
    AcpSessionProfileInput, CLINE, COPILOT_CLI, DEEPAGENTS, GEMINI_CLI, GOOSE, KIRO, prepare_acp,
};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialRef, CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, HarnessMode, InstanceRevision, InterfaceVersionAxis,
    RuntimeReadiness, SupportAuthority,
};

const ALL_HARNESSES: [&AcpHarness; 6] = [
    &GOOSE,
    &KIRO,
    &CLINE,
    &DEEPAGENTS,
    &COPILOT_CLI,
    &GEMINI_CLI,
];
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef,
    InstalledExecutableTarget, MonotonicInstant, OperationContent, PreparedAccessEvidence,
    RequestId, RuntimeEventKind, RuntimeTurnId, ScopeId, TerminalStatus, TurnRequest,
    WorkingResourceRef, WorkingStateRestorationOutcome,
};
use swallowtail_testkit::{
    assert_prepared_operation_evidence_matches_plan, assert_semantic_event_overflow_conformance,
};

#[test]
fn prepared_session_names_route_and_release_then_drains_one_prompt() {
    for harness in ALL_HARNESSES {
        prepared_session_names_route_and_release_then_drains_one_prompt_for(harness);
    }
}

#[test]
fn prepared_turn_preserves_accepted_events_on_semantic_overflow() {
    const CAPACITY: usize = 128;
    let host_id = ExecutionHostId::new("fixture.prepared.overflow").expect("host");
    let prepared = prepare(&GOOSE, host_id.clone());

    // Started and 63 two-event chunks leave one slot. Either the last chunk's
    // delta or the terminal activity completion fills it before overflow.
    // The fixture withholds session-new metadata for this scenario so no
    // prompt-turn `Progress` event can race turn registration and shift the
    // boundary.
    for message_chunks in [64, 63] {
        let session = prepared
            .prepare_session(session_input("overflow"))
            .expect("session prepares");
        let operation = FixtureHost::new(&GOOSE, Scenario::SemanticOverflow { message_chunks });
        let services = operation.services(host_id.clone());
        let mut handle = block_on(session.open_session(services.clone())).expect("session opens");
        let mut turn = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("acp-overflow").expect("turn"),
                OperationContent::new("fixture prompt").expect("prompt"),
            ),
            services.clone(),
        ))
        .expect("turn starts");
        let events = turn.take_events().expect("events");
        let terminal = turn.take_terminal_outcome().expect("terminal");
        let cleanup = Box::pin(async move {
            let turn_cleanup = turn.close().await;
            turn_cleanup.merge(close_session(handle, services).await)
        });

        let observed = block_on(assert_semantic_event_overflow_conformance(
            events, terminal, cleanup, CAPACITY,
        ));
        assert_eq!(
            observed.terminal().status(),
            &TerminalStatus::RuntimeFailed(observed.stream_error().diagnostic().clone())
        );
        let last = observed.delivered().last().expect("full buffer").kind();
        if message_chunks == 64 {
            assert_eq!(last, &RuntimeEventKind::OutputDelta);
        } else {
            assert!(matches!(last, RuntimeEventKind::Activity(_)));
        }
        assert_eq!(observed.close_cleanup(), &CleanupOutcome::Clean);
        assert_eq!(operation.process_waits(), 1);
        assert_eq!(operation.releases(), 1);
    }
}

fn prepared_session_names_route_and_release_then_drains_one_prompt_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.local").expect("host");
    let discovery = DiscoveryHost::new(
        harness
            .latest_qualified_release()
            .expect("qualified harness"),
    );
    let operation = FixtureHost::new(harness, Scenario::Success);
    let mut services = discovery.services(host_id.clone());
    let op_services = operation.services(host_id.clone());
    services = services.with_working_resource(
        op_services
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    if let Some(credential) = op_services.credential() {
        services = services.with_credential(credential.clone());
    }
    let prepared = block_on(prepare_acp(
        harness,
        preparation_input(harness, host_id.clone()),
        probe(),
        services,
    ))
    .expect("ACP prepares");
    assert_eq!(
        discovery
            .observed_process()
            .expect("version probe ran")
            .arguments,
        ["--version"]
    );
    assert_eq!(
        prepared.observation().version().axis().as_str(),
        harness.release_axis()
    );
    assert_eq!(
        prepared.observation().version().version().as_str(),
        harness
            .latest_qualified_release()
            .expect("qualified harness")
    );
    assert_eq!(
        prepared.access_profile().endpoint_audience().as_str(),
        harness.access_audience()
    );
    let expects_cred = harness
        .access_profile(AccessProfileId::new("acp.fixture.access").expect("access"))
        .credential_mechanism()
        == &CredentialMechanism::ApiKey;
    assert_eq!(
        prepared.access_profile().credential_reference().is_some(),
        expects_cred
    );
    assert_eq!(
        prepared.instance().driver_id().as_str(),
        harness.driver_descriptor().identity().id().as_str()
    );

    let session = prepared
        .prepare_session(session_input("prompt"))
        .expect("session prepares");
    assert_prepared_operation_evidence_matches_plan(session.evidence(), session.plan());
    assert_eq!(
        session.plan().driver_identity().id().as_str(),
        harness.driver_descriptor().identity().id().as_str()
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
            harness.release_axis().to_owned(),
            harness
                .latest_qualified_release()
                .expect("qualified harness")
                .to_owned()
        )]
    );
    assert_eq!(
        session.plan().credential_reference().is_some(),
        expects_cred
    );
    assert!(session.request().deadline().is_none());

    let operation_services = operation.services(host_id);
    let mut handle = block_on(session.open_session(operation_services.clone())).expect("opens");
    let mut turn = block_on(handle.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("acp-prepared-turn").expect("turn"),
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
        terminal.output().map(OperationContent::as_str),
        Some("fixture response.")
    );
    assert_eq!(
        operation.observed_process().arguments,
        crate::conformance::expected_arguments(harness)
    );
    assert!(
        !operation
            .observed_process()
            .arguments
            .iter()
            .any(|argument| argument == "serve" || argument == "--with-builtin")
    );
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/prompt"
            && message["params"].get("prompt").is_some()
            && message["params"].get("content").is_none()
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(close_session(handle, operation_services)),
        CleanupOutcome::Clean
    );
    assert_eq!(operation.releases(), 1);
}

#[test]
fn preparation_rejects_access_axis_and_package_drift_before_acp_work() {
    for harness in ALL_HARNESSES {
        preparation_rejects_access_axis_and_package_drift_before_acp_work_for(harness);
    }
}

fn preparation_rejects_access_axis_and_package_drift_before_acp_work_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.reject").expect("host");
    let prepared = prepare(harness, host_id.clone());
    let wrong_host = ExecutionHostId::new("fixture.prepared.other").expect("host");
    assert!(
        prepared
            .validate_execution_binding(&wrong_host, prepared.target())
            .is_err()
    );

    let discovery = DiscoveryHost::new(
        harness
            .latest_qualified_release()
            .expect("qualified harness"),
    );
    let wrong_access = AccessProfile::new(
        AccessProfileId::new("acp.fixture.access").expect("access"),
        CredentialMechanism::LocalUnauthenticated,
        EntitlementMetering::Unknown,
        EndpointAudience::new("wrong.audience").expect("audience"),
        SupportAuthority::ProviderSupported,
    );
    let error = block_on(prepare_acp(
        harness,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("acp.fixture.instance").expect("instance"),
            InstanceRevision::new("1").expect("revision"),
            host_id.clone(),
            target(harness),
            EnvironmentRef::new("acp.fixture.isolated").expect("environment"),
            wrong_access,
            evidence_for(harness),
        ),
        probe(),
        discovery.services(host_id.clone()),
    ))
    .expect_err("access drift fails");
    assert_eq!(
        error.diagnostic().safe().code(),
        format!(
            "{}.preparation.access_profile_rejected",
            harness.driver_descriptor().identity().id().as_str()
        )
    );
    assert!(discovery.observed_process().is_none());

    let axis_host = DiscoveryHost::new(
        harness
            .latest_qualified_release()
            .expect("qualified harness"),
    );
    let error = block_on(prepare_acp(
        harness,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("acp.fixture.instance").expect("instance"),
            InstanceRevision::new("1").expect("revision"),
            host_id.clone(),
            InstalledExecutableTarget::new(
                ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
                    .expect("executable"),
                InterfaceVersionAxis::new("other.route.axis").expect("axis"),
            ),
            EnvironmentRef::new("acp.fixture.isolated").expect("environment"),
            access_profile_for(harness),
            evidence_for(harness),
        ),
        probe(),
        axis_host.services(host_id.clone()),
    ))
    .expect_err("different route axis fails");
    assert_eq!(
        error.diagnostic().safe().code(),
        format!(
            "{}.preparation.target_axis_mismatch",
            harness.driver_descriptor().identity().id().as_str()
        )
    );
    assert!(axis_host.observed_process().is_none());

    let newer_host = ExecutionHostId::new("fixture.prepared.newer").expect("host");
    let newer = DiscoveryHost::new(match harness.route_id() {
        "goose.acp" => "1.46.1",
        "kiro.acp" => "2.21.5",
        "copilot-cli.acp" => "1.0.81",
        "cline.acp" => "3.0.59",
        "deepagents.acp" => "0.1.35",
        "gemini-cli.acp" => "0.56.1",
        other => panic!("unexpected route {other}"),
    });
    let error = block_on(prepare_acp(
        harness,
        preparation_input(harness, newer_host.clone()),
        probe(),
        newer.services(newer_host),
    ))
    .expect_err("unqualified package fails");
    assert!(matches!(
        error.stage(),
        swallowtail_runtime::PreparationStage::VersionParse
            | swallowtail_runtime::PreparationStage::CompatibilityClassification
    ));
    assert_eq!(
        newer.observed_process().expect("probe ran").arguments,
        ["--version"]
    );
}

#[test]
fn session_prepare_fails_closed_without_working_resource_authority() {
    for harness in ALL_HARNESSES {
        session_prepare_fails_closed_without_working_resource_authority_for(harness);
    }
}

fn session_prepare_fails_closed_without_working_resource_authority_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.no-resource").expect("host");
    let discovery = DiscoveryHost::new(
        harness
            .latest_qualified_release()
            .expect("qualified harness"),
    );
    let prepared = block_on(prepare_acp(
        harness,
        preparation_input(harness, host_id.clone()),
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

#[test]
fn prepared_session_binds_the_admitted_http_mcp_placement() {
    for harness in ALL_HARNESSES
        .into_iter()
        .filter(|harness| harness.http_mcp_server_name().is_some())
    {
        prepared_session_binds_the_admitted_http_mcp_placement_for(harness);
    }
}

fn prepared_session_binds_the_admitted_http_mcp_placement_for(harness: &'static AcpHarness) {
    let host_id = ExecutionHostId::new("fixture.prepared.http-mcp").expect("host");
    let prepared = prepare(harness, host_id.clone());
    let session = prepared
        .prepare_session(session_input("http-mcp").with_http_mcp_placement(http_placement(harness)))
        .expect("session prepares");
    assert_http_secrets_redacted(&session);
    assert_http_secrets_redacted(session.plan());
    assert_http_secrets_redacted(session.evidence());
    let contribution = session
        .consumer_route_projection_contribution(
            swallowtail_runtime::ConsumerRouteProjectionSourceId::new(format!(
                "{}.prepared-session",
                harness.route_id()
            ))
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
    assert!(texts.contains(&"consumer-supplied-http"));
    assert!(texts.contains(&harness.http_mcp_server_name().expect("reserved name")));
    assert!(
        !texts
            .iter()
            .any(|value| value.contains("g06-036-redaction-canary"))
    );
    let operation = FixtureHost::new(harness, Scenario::Success);
    let handle =
        block_on(session.open_session(operation.services(host_id.clone()))).expect("opens");
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["type"] == "http"
            && message["params"]["mcpServers"][0]["name"]
                == harness.http_mcp_server_name().expect("reserved name")
            && message["params"]["mcpServers"][0]["url"] == HTTP_CANARY_URL
            && message["params"]["mcpServers"][0]["headers"][0]["value"] == HTTP_CANARY_HEADER
    }));
    assert_eq!(
        block_on(close_session(handle, operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn working_state_restoration_carries_the_prepared_http_mcp_declaration() {
    for harness in ALL_HARNESSES
        .into_iter()
        .filter(|harness| harness.http_mcp_server_name().is_some())
    {
        working_state_restoration_carries_the_prepared_http_mcp_declaration_for(harness);
    }
}

fn working_state_restoration_carries_the_prepared_http_mcp_declaration_for(
    harness: &'static AcpHarness,
) {
    let host_id = ExecutionHostId::new("fixture.prepared.restore-http-mcp").expect("host");
    let prepared = prepare(harness, host_id.clone());
    let session = prepared
        .prepare_session(
            session_input("restore-http-mcp").with_http_mcp_placement(http_placement(harness)),
        )
        .expect("session prepares");
    let operation = FixtureHost::new(harness, Scenario::Success);
    let restoration = session.prepare_working_state_restoration(
        RuntimeTurnId::new("interrupted-http-mcp").expect("turn"),
    );
    let WorkingStateRestorationOutcome::SessionReplaced(replaced) =
        block_on(restoration.restore(operation.services(host_id.clone()))).expect("restores")
    else {
        panic!("ACP restoration is a fresh session replacement");
    };
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/new"
            && message["params"]["mcpServers"][0]["type"] == "http"
            && message["params"]["mcpServers"][0]["url"] == HTTP_CANARY_URL
    }));
    let (_, handle) = replaced.into_parts();
    assert_eq!(
        block_on(close_session(handle, operation.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn cline_plan_mode_negotiates_via_config_options_projects_and_restores() {
    let host_id = ExecutionHostId::new("fixture.prepared.cline-plan").expect("host");
    let prepared = prepare(&CLINE, host_id.clone());
    let input = session_input("cline-plan").with_harness_mode(HarnessMode::Plan);
    assert_eq!(input.harness_mode(), Some(HarnessMode::Plan));
    let session = prepared.prepare_session(input).expect("plan mode prepares");
    assert_eq!(
        session.request().options().harness_mode(),
        Some(HarnessMode::Plan)
    );

    let contribution = session
        .consumer_route_projection_contribution(
            swallowtail_runtime::ConsumerRouteProjectionSourceId::new("cline.acp.prepared-session")
                .expect("source"),
        )
        .expect("projects");
    let mode_control = contribution
        .session_start_rows()
        .find(|row| {
            row.identity()
                .namespaced_extension()
                .is_some_and(|extension| extension.semantic_id() == "control.harness-mode")
        })
        .expect("plan mode control row is projected");
    assert!(mode_control.state_support().prepared());
    assert!(mode_control.state_support().pending());

    let operation = FixtureHost::new(&CLINE, Scenario::PlanModeConfigOption);
    let handle =
        block_on(session.open_session(operation.services(host_id.clone()))).expect("opens in plan");
    let models = handle
        .negotiated_model_options()
        .expect("configOptions model options parsed");
    assert_eq!(models.current_value(), "claude-sonnet-4");
    assert_eq!(models.options().len(), 2);
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/set_config_option"
            && message["params"]["configId"] == "mode"
            && message["params"]["value"] == "plan"
    }));
    assert_eq!(
        block_on(close_session(handle, operation.services(host_id.clone()))),
        CleanupOutcome::Clean
    );

    let restore_op = FixtureHost::new(&CLINE, Scenario::PlanModeConfigOption);
    let restoration = session
        .prepare_working_state_restoration(RuntimeTurnId::new("interrupted-plan").expect("turn"));
    let WorkingStateRestorationOutcome::SessionReplaced(replaced) =
        block_on(restoration.restore(restore_op.services(host_id.clone()))).expect("restores")
    else {
        panic!("ACP restoration is a fresh session replacement");
    };
    assert!(restore_op.writes().iter().any(|message| {
        message["method"] == "session/set_config_option"
            && message["params"]["configId"] == "mode"
            && message["params"]["value"] == "plan"
    }));
    let (_, replaced_handle) = replaced.into_parts();
    assert_eq!(
        block_on(close_session(replaced_handle, restore_op.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn gemini_plan_mode_negotiates_via_set_mode_parses_models_and_restores() {
    let host_id = ExecutionHostId::new("fixture.prepared.gemini-plan").expect("host");
    let prepared = prepare(&GEMINI_CLI, host_id.clone());
    let session = prepared
        .prepare_session(session_input("gemini-plan").with_harness_mode(HarnessMode::Plan))
        .expect("gemini plan mode prepares");

    let operation = FixtureHost::new(&GEMINI_CLI, Scenario::PlanModeSetMode);
    let handle =
        block_on(session.open_session(operation.services(host_id.clone()))).expect("opens in plan");
    let models = handle
        .negotiated_model_options()
        .expect("models.availableModels parsed");
    assert_eq!(models.current_value(), "gemini-2.5-pro");
    assert_eq!(models.options().len(), 2);
    assert!(operation.writes().iter().any(|message| {
        message["method"] == "session/set_mode" && message["params"]["modeId"] == "plan"
    }));
    assert_eq!(
        block_on(close_session(handle, operation.services(host_id.clone()))),
        CleanupOutcome::Clean
    );

    // When session/new already reports currentModeId == "plan", no session/set_mode is sent.
    let active_op = FixtureHost::new(&GEMINI_CLI, Scenario::PlanModeAlreadyActive);
    let active_handle =
        block_on(session.open_session(active_op.services(host_id.clone()))).expect("already plan");
    assert!(
        !active_op
            .writes()
            .iter()
            .any(|message| message["method"] == "session/set_mode")
    );
    assert_eq!(
        block_on(close_session(
            active_handle,
            active_op.services(host_id.clone())
        )),
        CleanupOutcome::Clean
    );

    // Working-state restoration preserves HarnessMode::Plan across replacement.
    let restore_op = FixtureHost::new(&GEMINI_CLI, Scenario::PlanModeSetMode);
    let restoration = session.prepare_working_state_restoration(
        RuntimeTurnId::new("interrupted-gemini-plan").expect("turn"),
    );
    let WorkingStateRestorationOutcome::SessionReplaced(replaced) =
        block_on(restoration.restore(restore_op.services(host_id.clone()))).expect("restores")
    else {
        panic!("ACP restoration is a fresh session replacement");
    };
    assert!(restore_op.writes().iter().any(|message| {
        message["method"] == "session/set_mode" && message["params"]["modeId"] == "plan"
    }));
    let (_, replaced_handle) = replaced.into_parts();
    assert_eq!(
        block_on(close_session(replaced_handle, restore_op.services(host_id))),
        CleanupOutcome::Clean
    );
}

#[test]
fn plan_mode_fails_closed_on_missing_malformed_ambiguous_or_unconfirmed_negotiation() {
    let host_id = ExecutionHostId::new("fixture.prepared.plan-failures").expect("host");
    let prepared = prepare(&CLINE, host_id.clone());
    let session = prepared
        .prepare_session(session_input("cline-plan-fail").with_harness_mode(HarnessMode::Plan))
        .expect("prepares");

    for (scenario, expected_code) in [
        (
            Scenario::PlanModeOptionMissing,
            "swallowtail.cline.acp.harness_mode_option_missing",
        ),
        (
            Scenario::PlanModeOptionMalformed,
            "swallowtail.cline.acp.harness_mode_option_malformed",
        ),
        (
            Scenario::PlanModeOptionAmbiguous,
            "swallowtail.cline.acp.harness_mode_option_ambiguous",
        ),
        (
            Scenario::PlanModeConfirmationRejected,
            "swallowtail.cline.acp.harness_mode_mismatch",
        ),
        (
            Scenario::PlanModeConfirmationMissing,
            "swallowtail.cline.acp.harness_mode_confirmation_missing",
        ),
    ] {
        let operation = FixtureHost::new(&CLINE, scenario);
        let error = block_on(session.open_session(operation.services(host_id.clone())))
            .err()
            .expect("mode negotiation failure must reject open");
        assert_eq!(
            error.diagnostic().code(),
            expected_code,
            "scenario={scenario:?}"
        );
        // Failure cleanup on the prepared path: the working-resource lease is
        // released exactly once, the spawned process is reaped, and the pump
        // task is joined before open reports failure. Cline is local-only, so
        // no credential lease is ever acquired here.
        assert_eq!(operation.releases(), 1, "scenario={scenario:?}");
        assert_eq!(operation.process_waits(), 1, "scenario={scenario:?}");
        assert_eq!(operation.joins(), 1, "scenario={scenario:?}");
        assert_eq!(operation.credential_acquires(), 0, "scenario={scenario:?}");
        assert_eq!(operation.credential_releases(), 0, "scenario={scenario:?}");
    }

    let model_err_op = FixtureHost::new(&GEMINI_CLI, Scenario::NegotiatedModelOptionsMalformed);
    let gemini_prepared = prepare(&GEMINI_CLI, host_id.clone());
    let gemini_session = gemini_prepared
        .prepare_session(session_input("gemini-bad-models"))
        .expect("prepares");
    let model_err = block_on(gemini_session.open_session(model_err_op.services(host_id)))
        .err()
        .expect("malformed model options must fail closed");
    assert_eq!(
        model_err.diagnostic().code(),
        "swallowtail.negotiated_model_options.invalid"
    );
    // Gemini holds a delegated credential lease acquired before the resource:
    // a failed open must release both leases, reap the process, and join the
    // pump task exactly once each.
    assert_eq!(model_err_op.releases(), 1);
    assert_eq!(model_err_op.process_waits(), 1);
    assert_eq!(model_err_op.joins(), 1);
    assert_eq!(model_err_op.credential_acquires(), 1);
    assert_eq!(model_err_op.credential_releases(), 1);
}

#[test]
fn prepared_open_rejects_resource_lease_minted_for_another_scope() {
    let host_id = ExecutionHostId::new("fixture.prepared.lease-scope").expect("host");
    let prepared = prepare(&GEMINI_CLI, host_id.clone());
    let session = prepared
        .prepare_session(session_input("lease-scope"))
        .expect("prepares");
    let operation = FixtureHost::new(&GEMINI_CLI, Scenario::Success);
    operation.override_resource_lease_scope(
        ScopeId::new("fixture.other-operation-scope").expect("scope is valid"),
    );
    let error = block_on(session.open_session(operation.services(host_id)))
        .err()
        .expect("a lease minted for another operation scope must reject open");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.session_access.resource_scope_mismatch"
    );
    // The rejected lease and the already-acquired credential lease are both
    // released, and no provider process is ever started for a bad lease.
    assert_eq!(operation.releases(), 1);
    assert_eq!(operation.credential_acquires(), 1);
    assert_eq!(operation.credential_releases(), 1);
    assert!(!operation.process_started());
    assert_eq!(operation.process_waits(), 0);
    assert_eq!(operation.joins(), 0);
}

#[test]
fn plan_mode_is_rejected_for_harnesses_without_plan_mode_support() {
    let host_id = ExecutionHostId::new("fixture.prepared.no-plan").expect("host");
    for harness in [&GOOSE, &KIRO, &DEEPAGENTS, &COPILOT_CLI] {
        let prepared = prepare(harness, host_id.clone());
        let error = prepared
            .prepare_session(session_input("unsupported-plan").with_harness_mode(HarnessMode::Plan))
            .expect_err("harness without plan mode must reject HarnessMode::Plan");
        assert_eq!(
            error.diagnostic().safe().code(),
            format!(
                "{}.preparation.harness_mode_unsupported",
                harness.driver_descriptor().identity().id().as_str()
            )
        );
    }
}

#[test]
fn plan_mode_widening_during_a_turn_fails_closed_for_cline_and_gemini() {
    for harness in [&CLINE, &GEMINI_CLI] {
        let host_id = ExecutionHostId::new("fixture.prepared.plan-widen-turn").expect("host");
        let prepared = prepare(harness, host_id.clone());
        let session = prepared
            .prepare_session(session_input("widen-turn").with_harness_mode(HarnessMode::Plan))
            .expect("plan mode prepares");
        let operation = FixtureHost::new(harness, Scenario::PlanModeWidenedDuringTurn);
        let services = operation.services(host_id);
        let mut handle = block_on(session.open_session(services.clone())).expect("opens in plan");
        let mut turn = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("widen-during-turn").expect("turn"),
                OperationContent::new("trigger mode drift").expect("prompt"),
            ),
            services.clone(),
        ))
        .expect("turn starts");
        let _ = block_on(turn.take_events().expect("events").collect::<Vec<_>>());
        let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
        let expected_code = format!(
            "{}.mode_widened",
            harness.driver_descriptor().identity().id().as_str()
        );
        match terminal.status() {
            TerminalStatus::RuntimeFailed(diagnostic) => {
                assert_eq!(diagnostic.code(), expected_code);
            }
            other => panic!("expected RuntimeFailed({expected_code}), got {other:?}"),
        }
        assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
        assert_eq!(
            block_on(close_session(handle, services)),
            CleanupOutcome::Clean
        );
        assert_eq!(operation.releases(), 1);
    }
}

#[test]
fn plan_mode_widening_between_turns_fails_closed_before_next_prompt() {
    for harness in [&CLINE, &GEMINI_CLI] {
        let host_id = ExecutionHostId::new("fixture.prepared.plan-widen-between").expect("host");
        let prepared = prepare(harness, host_id.clone());
        let session = prepared
            .prepare_session(session_input("widen-between").with_harness_mode(HarnessMode::Plan))
            .expect("plan mode prepares");
        let operation = FixtureHost::new(harness, Scenario::PlanModeWidenedBetweenTurns);
        let services = operation.services(host_id);
        let mut handle = block_on(session.open_session(services.clone())).expect("opens in plan");
        let mut turn1 = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("widen-between-1").expect("turn"),
                OperationContent::new("first turn").expect("prompt"),
            ),
            services.clone(),
        ))
        .expect("turn 1 starts");
        let _ = block_on(turn1.take_events().expect("events").collect::<Vec<_>>());
        let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal"));
        assert_eq!(terminal1.status(), &TerminalStatus::Completed);
        assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

        // Inject the mode-widening update strictly between turns (no active turn).
        let drift = if harness.route_id() == "cline.acp" {
            serde_json::json!({
                "sessionUpdate": "config_option_update",
                "configOptions": [{
                    "id": "mode",
                    "type": "select",
                    "category": "mode",
                    "currentValue": "act",
                    "options": [
                        {"value": "plan", "name": "Plan"},
                        {"value": "act", "name": "Act"}
                    ]
                }]
            })
        } else {
            serde_json::json!({
                "sessionUpdate": "current_mode_update",
                "currentModeId": "yolo"
            })
        };
        operation.inject_session_update(drift);

        // Wait for the pump to process the between-turns drift notification and tear down.
        let expected_code = format!(
            "{}.mode_widened",
            harness.driver_descriptor().identity().id().as_str()
        );
        let mut waited = 0;
        while operation.process_waits() == 0 && waited < 200 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            waited += 1;
        }
        let error = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("widen-between-2").expect("turn"),
                OperationContent::new("second turn must fail").expect("prompt"),
            ),
            services.clone(),
        ))
        .err()
        .expect("second turn after between-turns mode widening must fail closed");
        assert_eq!(error.diagnostic().code(), expected_code);
        let prompt_count = operation
            .writes()
            .iter()
            .filter(|message| message["method"] == "session/prompt")
            .count();
        assert_eq!(
            prompt_count, 1,
            "second session/prompt must never be sent after between-turns mode widening"
        );
        assert_eq!(
            block_on(close_session(handle, services)),
            CleanupOutcome::Clean
        );
        assert_eq!(operation.releases(), 1);
    }
}

#[test]
fn plan_mode_coalesced_confirmation_and_drift_fails_open_for_cline_and_gemini() {
    for harness in [&CLINE, &GEMINI_CLI] {
        let host_id = ExecutionHostId::new("fixture.prepared.plan-coalesced").expect("host");
        let prepared = prepare(harness, host_id.clone());
        let session = prepared
            .prepare_session(session_input("coalesced-drift").with_harness_mode(HarnessMode::Plan))
            .expect("plan mode prepares");
        let operation = FixtureHost::new(harness, Scenario::PlanModeCoalescedConfirmationAndDrift);
        let error = block_on(session.open_session(operation.services(host_id)))
            .err()
            .expect("coalesced mode confirmation and widening drift must fail open");
        let expected_code = format!(
            "{}.mode_widened",
            harness.driver_descriptor().identity().id().as_str()
        );
        assert_eq!(error.diagnostic().code(), expected_code);
        assert!(
            !operation
                .writes()
                .iter()
                .any(|message| message["method"] == "session/prompt")
        );
        assert_eq!(operation.releases(), 1);
        assert_eq!(operation.process_waits(), 1);
    }
}

#[test]
fn plan_mode_widening_between_turns_rejects_next_turn_before_cleanup_finishes() {
    for harness in [&CLINE, &GEMINI_CLI] {
        let host_id = ExecutionHostId::new("fixture.prepared.plan-delayed-cleanup").expect("host");
        let prepared = prepare(harness, host_id.clone());
        let session = prepared
            .prepare_session(session_input("delayed-cleanup").with_harness_mode(HarnessMode::Plan))
            .expect("plan mode prepares");
        let operation = FixtureHost::new(harness, Scenario::PlanModeWidenedBetweenTurns);
        operation.hold_process_wait();
        let services = operation.services(host_id);
        let mut handle = block_on(session.open_session(services.clone())).expect("opens in plan");
        let mut turn1 = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("delayed-cleanup-1").expect("turn"),
                OperationContent::new("first turn").expect("prompt"),
            ),
            services.clone(),
        ))
        .expect("turn 1 starts");
        let _ = block_on(turn1.take_events().expect("events").collect::<Vec<_>>());
        let terminal1 = block_on(turn1.take_terminal_outcome().expect("terminal"));
        assert_eq!(terminal1.status(), &TerminalStatus::Completed);
        assert_eq!(block_on(turn1.close()), CleanupOutcome::NotApplicable);

        let drift = if harness.route_id() == "cline.acp" {
            serde_json::json!({
                "sessionUpdate": "config_option_update",
                "configOptions": [{
                    "id": "mode",
                    "type": "select",
                    "category": "mode",
                    "currentValue": "act",
                    "options": [
                        {"value": "plan", "name": "Plan"},
                        {"value": "act", "name": "Act"}
                    ]
                }]
            })
        } else {
            serde_json::json!({
                "sessionUpdate": "current_mode_update",
                "currentModeId": "yolo"
            })
        };
        operation.inject_session_update(drift);

        // Wait until cleanup has entered wait() while still blocked by hold_process_wait().
        let mut waited = 0;
        while !operation.wait_entered() && waited < 200 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            waited += 1;
        }
        assert!(operation.wait_entered(), "pump should have entered cleanup");
        assert_eq!(
            operation.process_waits(),
            0,
            "cleanup wait must still be blocked while next turn is attempted"
        );

        let expected_code = format!(
            "{}.mode_widened",
            harness.driver_descriptor().identity().id().as_str()
        );
        let error = block_on(handle.start_turn(
            TurnRequest::new(
                RuntimeTurnId::new("delayed-cleanup-2").expect("turn"),
                OperationContent::new("second turn during cleanup must fail").expect("prompt"),
            ),
            services.clone(),
        ))
        .err()
        .expect("turn started while cleanup is still running must fail closed");
        assert_eq!(error.diagnostic().code(), expected_code);
        let prompt_count = operation
            .writes()
            .iter()
            .filter(|message| message["method"] == "session/prompt")
            .count();
        assert_eq!(
            prompt_count, 1,
            "second session/prompt must never be sent while cleanup is in progress"
        );

        operation.release_process_wait();
        assert_eq!(
            block_on(close_session(handle, services)),
            CleanupOutcome::Clean
        );
        assert_eq!(operation.releases(), 1);
        assert_eq!(operation.process_waits(), 1);
    }
}

#[test]
fn cline_malformed_and_duplicate_config_model_options_fail_closed() {
    let host_id = ExecutionHostId::new("fixture.prepared.cline-bad-models").expect("host");
    let prepared = prepare(&CLINE, host_id.clone());
    let session = prepared
        .prepare_session(session_input("cline-bad-models"))
        .expect("prepares");

    for scenario in [
        Scenario::ClineModelOptionMalformed,
        Scenario::ClineModelOptionDuplicate,
    ] {
        let operation = FixtureHost::new(&CLINE, scenario);
        let error = block_on(session.open_session(operation.services(host_id.clone())))
            .err()
            .expect("malformed or duplicate Cline configOptions model must fail closed");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.negotiated_model_options.invalid",
            "scenario={scenario:?}"
        );
        assert_eq!(operation.releases(), 1);
        assert_eq!(operation.process_waits(), 1);
    }
}

pub(crate) const HTTP_CANARY_URL: &str = "http://127.0.0.1:9/mcp/g06-036-redaction-canary";
pub(crate) const HTTP_CANARY_HEADER: &str = "Bearer g06-036-redaction-canary";

pub(crate) fn prepare(
    harness: &'static AcpHarness,
    host_id: ExecutionHostId,
) -> AcpPreparedIntegration {
    let discovery = DiscoveryHost::new(
        harness
            .latest_qualified_release()
            .expect("qualified harness"),
    );
    let operation = FixtureHost::new(harness, Scenario::Success);
    let mut services = discovery.services(host_id.clone());
    let op_services = operation.services(host_id.clone());
    services = services.with_working_resource(
        op_services
            .working_resource()
            .expect("resource service")
            .clone(),
    );
    if let Some(credential) = op_services.credential() {
        services = services.with_credential(credential.clone());
    }
    block_on(prepare_acp(
        harness,
        preparation_input(harness, host_id),
        probe(),
        services,
    ))
    .expect("ACP prepares")
}

pub(crate) fn preparation_input(
    harness: &'static AcpHarness,
    host_id: ExecutionHostId,
) -> AcpPreparationInput {
    AcpPreparationInput::new(
        ConfiguredInstanceId::new("acp.fixture.instance").expect("instance"),
        InstanceRevision::new("1").expect("revision"),
        host_id,
        target(harness),
        EnvironmentRef::new("acp.fixture.isolated").expect("environment"),
        access_profile_for(harness),
        evidence_for(harness),
    )
}

fn access_profile_for(harness: &AcpHarness) -> AccessProfile {
    let base = harness.access_profile(AccessProfileId::new("acp.fixture.access").expect("access"));
    if base.credential_mechanism() == &CredentialMechanism::ApiKey {
        base.with_credential_reference(CredentialRef::new("acp.fixture.api-key").expect("cred"))
    } else {
        base
    }
}

fn evidence_for(harness: &AcpHarness) -> PreparedAccessEvidence {
    let base = harness.access_profile(AccessProfileId::new("acp.fixture.access").expect("access"));
    let credential_state = if base.credential_mechanism() == &CredentialMechanism::ApiKey {
        CredentialState::Ready
    } else {
        CredentialState::NotRequired
    };
    PreparedAccessEvidence::caller_asserted(AccessStatus::new(
        AccessProfileId::new("acp.fixture.access").expect("access"),
        credential_state,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        base.support_authority(),
    ))
}

pub(crate) fn session_input(id: &str) -> AcpSessionProfileInput {
    AcpSessionProfileInput::new(
        RequestId::new(format!("acp.fixture.session.{id}")).expect("request"),
        WorkingResourceRef::new("acp.fixture.workspace").expect("resource"),
    )
}

pub(crate) fn probe() -> AcpPreparationProbe {
    AcpPreparationProbe::new(
        RequestId::new("acp.fixture.probe").expect("request"),
        ScopeId::new("acp.fixture.probe").expect("scope"),
        Deadline::at(MonotonicInstant::from_ticks(1_000)),
        DiscoveryCancellation::new(),
    )
}

fn target(harness: &AcpHarness) -> InstalledExecutableTarget {
    InstalledExecutableTarget::new(
        ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
            .expect("executable"),
        InterfaceVersionAxis::new(harness.release_axis()).expect("axis"),
    )
}

fn http_placement(harness: &AcpHarness) -> AcpMcpPlacement {
    AcpMcpPlacement::new(
        harness.http_mcp_server_name().expect("reserved name"),
        HTTP_CANARY_URL,
        vec![("Authorization".to_owned(), HTTP_CANARY_HEADER.to_owned())],
    )
}

pub(crate) fn assert_http_secrets_redacted(value: &impl std::fmt::Debug) {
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
