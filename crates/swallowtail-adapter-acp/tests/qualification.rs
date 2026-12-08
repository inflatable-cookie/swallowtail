use crate::conformance::start;
use crate::support::{
    FixtureHost, Scenario, close_session, discovery::DiscoveryHost, expected_prompt_output,
    expected_session_id,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use swallowtail_adapter_acp::{
    AcpHarness, AcpPreparationInput, AcpPreparationProbe, AcpSessionProfileInput, CLAUDE_AGENT,
    CLINE, COPILOT_CLI, CURSOR, DEEPAGENTS, GEMINI_CLI, GOOSE, GROK, KIMI, KIRO, OH_MY_PI,
    OPENCODE, prepare_acp,
};
use swallowtail_core::{
    AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialRef, CredentialState,
    EndpointAuthorization, EntitlementState, ExecutionHostId, InstalledExecutableCompatibility,
    InstanceRevision, InterfaceVersionAxis, ResourceAccess, RuntimeReadiness,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef,
    InstalledExecutableTarget, MonotonicInstant, PreparedAccessEvidence, RequestId,
    RuntimeEventKind, ScopeId, TerminalStatus, WorkingResourceRef,
};

struct QualificationCase {
    harness: &'static AcpHarness,
    probe_stdout: &'static str,
    exact_release: &'static str,
    expected_probe_args: &'static [&'static str],
    expected_args: &'static [&'static str],
    credential_ref: Option<&'static str>,
    expect_authenticate_method: Option<&'static str>,
}

#[test]
fn goose_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &GOOSE,
        probe_stdout: "goose 1.59.0",
        exact_release: "1.59.0",
        expected_probe_args: &["--version"],
        expected_args: &["acp"],
        credential_ref: None,
        expect_authenticate_method: None,
    });
}

#[test]
fn kiro_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &KIRO,
        probe_stdout: "kiro-cli 2.21.4",
        exact_release: "2.21.4",
        expected_probe_args: &["--version"],
        expected_args: &["acp"],
        credential_ref: None,
        expect_authenticate_method: None,
    });
}

#[test]
fn cursor_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &CURSOR,
        probe_stdout: "2026.10.01-14929f9",
        exact_release: "2026-10-01",
        expected_probe_args: &["--version"],
        expected_args: &["acp"],
        credential_ref: None,
        expect_authenticate_method: None,
    });
}

#[test]
fn grok_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &GROK,
        probe_stdout: "grok 1.0.46 (2765805b9442) [stable]",
        exact_release: "1.0.46",
        expected_probe_args: &["--no-auto-update", "--version"],
        expected_args: &["--no-auto-update", "agent", "stdio"],
        credential_ref: Some("qualification.grok.oauth"),
        expect_authenticate_method: Some("cached_token"),
    });
}

#[test]
fn kimi_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &KIMI,
        probe_stdout: "0.38.0",
        exact_release: "0.38.0",
        expected_probe_args: &["--version"],
        expected_args: &["acp"],
        credential_ref: Some("qualification.kimi.oauth"),
        expect_authenticate_method: None,
    });
}

#[test]
fn cline_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &CLINE,
        probe_stdout: "3.0.74",
        exact_release: "3.0.74",
        expected_probe_args: &["--version"],
        expected_args: &["--acp"],
        credential_ref: None,
        expect_authenticate_method: None,
    });
}

#[test]
fn deepagents_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &DEEPAGENTS,
        probe_stdout: "deepagents-acp 0.1.34",
        exact_release: "0.1.34",
        expected_probe_args: &["--version"],
        expected_args: &[],
        credential_ref: None,
        expect_authenticate_method: None,
    });
}

#[test]
fn copilot_cli_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &COPILOT_CLI,
        probe_stdout: "copilot 1.0.80",
        exact_release: "1.0.80",
        expected_probe_args: &["--version"],
        expected_args: &["--acp", "--stdio"],
        credential_ref: None,
        expect_authenticate_method: None,
    });
}

#[test]
fn gemini_cli_qualification_scenario_against_fake() {
    qualify_against_fake(&QualificationCase {
        harness: &GEMINI_CLI,
        probe_stdout: "0.63.0",
        exact_release: "0.63.0",
        expected_probe_args: &["--version"],
        expected_args: &["--acp"],
        credential_ref: Some("qualification.gemini.api-key"),
        expect_authenticate_method: None,
    });
}

#[test]
fn claude_agent_qualification_scenario_against_fake() {
    let session_new: serde_json::Value = serde_json::from_str(include_str!(
        "claude_agent/fixtures/claude-agent-acp-0.100.0/session-new.json"
    ))
    .expect("frozen claude session/new");
    let session_prompt: serde_json::Value = serde_json::from_str(include_str!(
        "claude_agent/fixtures/claude-agent-acp-0.100.0/session-prompt.json"
    ))
    .expect("frozen claude session/prompt");
    let session_cancel: serde_json::Value = serde_json::from_str(include_str!(
        "claude_agent/fixtures/claude-agent-acp-0.100.0/session-cancel.json"
    ))
    .expect("frozen claude session/cancel");
    assert_eq!(session_new["live_acp_initialize"], false);
    assert_eq!(
        session_new["result"]["sessionId"],
        "claude-acp-0-100-0-session"
    );
    assert_eq!(
        session_new["permission_options"].as_array().map(Vec::len),
        Some(3)
    );
    assert_eq!(session_prompt["expected_output"], "Claude display text.");
    assert_eq!(session_prompt["result"]["stopReason"], "end_turn");
    assert_eq!(session_cancel["result"]["stopReason"], "cancelled");

    qualify_against_fake(&QualificationCase {
        harness: &CLAUDE_AGENT,
        probe_stdout: "0.100.0",
        exact_release: "0.100.0",
        expected_probe_args: &["--version"],
        expected_args: &[],
        credential_ref: None,
        expect_authenticate_method: None,
    });
    for preserved in ["0.53.0", "0.81.2"] {
        assert_prepare_qualified(&CLAUDE_AGENT, preserved, preserved);
    }
}

#[test]
fn claude_agent_guarded_and_excluded_releases_fail_closed() {
    for rejected in [
        "0.58.0", "0.101.0", "0.106.0", "0.111.0", "0.113.0", "0.114.0",
    ] {
        assert_prepare_fails_closed(&CLAUDE_AGENT, rejected);
    }
}

#[test]
fn opencode_qualification_scenario_against_fake() {
    let identity: serde_json::Value = serde_json::from_str(include_str!(
        "opencode/fixtures/opencode-acp-2.4.5/identity.json"
    ))
    .expect("frozen opencode identity");
    let initialize: serde_json::Value = serde_json::from_str(include_str!(
        "opencode/fixtures/opencode-acp-2.4.5/initialize.json"
    ))
    .expect("frozen opencode initialize");
    let session_new: serde_json::Value = serde_json::from_str(include_str!(
        "opencode/fixtures/opencode-acp-2.4.5/session-new.json"
    ))
    .expect("frozen opencode session/new");
    let session_prompt: serde_json::Value = serde_json::from_str(include_str!(
        "opencode/fixtures/opencode-acp-2.4.5/session-prompt.json"
    ))
    .expect("frozen opencode session/prompt");
    let session_cancel: serde_json::Value = serde_json::from_str(include_str!(
        "opencode/fixtures/opencode-acp-2.4.5/session-cancel.json"
    ))
    .expect("frozen opencode session/cancel");
    let protocol: serde_json::Value = serde_json::from_str(include_str!(
        "opencode/fixtures/opencode-acp-2.4.5/protocol.json"
    ))
    .expect("frozen opencode protocol");
    assert_eq!(
        identity["executable_sha256"],
        "946d56e33f6887931a8b4a77169084ac9efe8da5865d3f4f5b71cfb9f38d726d"
    );
    assert_eq!(initialize["agentInfo"]["name"], "OpenCode");
    assert_eq!(initialize["agentCapabilities"]["loadSession"], true);
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["list"].is_object());
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["resume"].is_object());
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["fork"].is_object());
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["close"].is_object());
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["delete"].is_object());
    assert!(session_new["result"].get("modes").is_none());
    assert_eq!(
        session_new["result"]["configOptions"][1]["currentValue"],
        "build"
    );
    assert_eq!(session_prompt["expected_output"], "Hello from fake.");
    assert_eq!(session_prompt["result"]["stopReason"], "end_turn");
    assert_eq!(session_cancel["result"]["stopReason"], "cancelled");
    assert!(
        session_cancel["result"]["_meta"]
            .get("opencode/retry")
            .is_some()
    );
    assert_eq!(
        protocol["research_500_recovery_constraints"]["newer_version_posture"],
        "QualifiedOnly"
    );
    assert_eq!(
        protocol["research_500_recovery_constraints"]["fails_closed_on_2_4_5_under_contract_042"],
        true
    );
    assert_eq!(
        protocol["research_500_recovery_constraints"]["adaptation_owner"],
        "lane:reframe-0-8"
    );
    for method in [
        "session/set_mode",
        "session/set_config_option",
        "session/list",
        "session/fork",
        "session/resume",
        "session/load",
        "session/close",
        "session/delete",
    ] {
        assert!(protocol["observed_v2_surface"].get(method).is_some());
    }

    for rejected in ["1.19.4", "2.4.4", "2.4.5", "2.4.6"] {
        assert_prepare_fails_closed(&OPENCODE, &format!("opencode v{rejected}"));
    }
}

#[test]
fn oh_my_pi_qualification_scenario_against_fake() {
    let identity: serde_json::Value = serde_json::from_str(include_str!(
        "oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/identity.json"
    ))
    .expect("frozen omp identity");
    let initialize: serde_json::Value = serde_json::from_str(include_str!(
        "oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/initialize.json"
    ))
    .expect("frozen omp initialize");
    let session_new: serde_json::Value = serde_json::from_str(include_str!(
        "oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/session-new.json"
    ))
    .expect("frozen omp session/new");
    let session_prompt: serde_json::Value = serde_json::from_str(include_str!(
        "oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/session-prompt.json"
    ))
    .expect("frozen omp session/prompt");
    let session_cancel: serde_json::Value = serde_json::from_str(include_str!(
        "oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/session-cancel.json"
    ))
    .expect("frozen omp session/cancel");
    let protocol: serde_json::Value = serde_json::from_str(include_str!(
        "oh_my_pi/fixtures/oh-my-pi-acp-18.3.4/protocol.json"
    ))
    .expect("frozen omp protocol");
    assert_eq!(
        identity["executable_sha256"],
        "10a79c56fc459245eac41d5b4318cd7fce88a1dea294d00593859346ada7aa8a"
    );
    assert_eq!(initialize["agentInfo"]["name"], "oh-my-pi");
    assert_eq!(initialize["agentCapabilities"]["loadSession"], true);
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["list"].is_object());
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["fork"].is_object());
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["resume"].is_object());
    assert!(initialize["agentCapabilities"]["sessionCapabilities"]["close"].is_object());
    assert_eq!(session_new["result"]["modes"]["currentModeId"], "default");
    assert_eq!(
        session_new["result"]["configOptions"][1]["category"],
        "thought_level"
    );
    assert_eq!(session_prompt["expected_output"], "Hello from omp fake.");
    assert_eq!(session_prompt["result"]["stopReason"], "end_turn");
    assert_eq!(session_cancel["result"]["stopReason"], "cancelled");
    assert_eq!(
        protocol["observed_surface"]["session/delete"]["error_code"],
        -32603
    );

    qualify_against_fake(&QualificationCase {
        harness: &OH_MY_PI,
        probe_stdout: "omp/18.3.4",
        exact_release: "18.3.4",
        expected_probe_args: &["--version"],
        expected_args: &["acp"],
        credential_ref: None,
        expect_authenticate_method: None,
    });
    for rejected in ["18.3.3", "18.3.5"] {
        assert_prepare_fails_closed(&OH_MY_PI, &format!("omp/{rejected}"));
    }
}

fn assert_prepare_qualified(
    harness: &'static AcpHarness,
    exact_release: &str,
    version_stdout: &str,
) {
    let host_id = ExecutionHostId::new("qualification.host").expect("host");
    let executable = ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
        .expect("approved executable");
    let environment =
        EnvironmentRef::new("qualification.delegated-environment").expect("environment");
    let access_id = AccessProfileId::new("qualification.host-owned").expect("profile");
    let access_profile = harness.access_profile(access_id.clone());
    let support_authority = access_profile.support_authority();
    let discovery = DiscoveryHost::new(version_stdout);
    let services = discovery.services(host_id.clone());
    let prepared = block_on(prepare_acp(
        harness,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("qualification.instance").expect("instance"),
            InstanceRevision::new("qualification.revision").expect("revision"),
            host_id,
            InstalledExecutableTarget::new(
                executable,
                InterfaceVersionAxis::new(harness.release_axis()).expect("axis"),
            ),
            environment,
            access_profile,
            PreparedAccessEvidence::caller_asserted(AccessStatus::new(
                access_id,
                CredentialState::NotRequired,
                EntitlementState::Available,
                EndpointAuthorization::Allowed,
                RuntimeReadiness::Ready,
                support_authority,
            )),
        ),
        AcpPreparationProbe::new(
            RequestId::new("qualification-version").expect("request"),
            ScopeId::new("qualification-probe").expect("scope"),
            Deadline::at(MonotonicInstant::from_ticks(1_000)),
            DiscoveryCancellation::new(),
        ),
        services,
    ))
    .expect("preserved release must qualify");
    assert_eq!(
        prepared.observation().version().version().as_str(),
        exact_release
    );
    assert!(matches!(
        prepared.observation().compatibility(),
        InstalledExecutableCompatibility::Qualified(_)
    ));
}

fn assert_prepare_fails_closed(harness: &'static AcpHarness, version_stdout: &str) {
    let host_id = ExecutionHostId::new("qualification.host").expect("host");
    let executable = ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
        .expect("approved executable");
    let environment =
        EnvironmentRef::new("qualification.delegated-environment").expect("environment");
    let access_id = AccessProfileId::new("qualification.host-owned").expect("profile");
    let access_profile = harness.access_profile(access_id.clone());
    let support_authority = access_profile.support_authority();
    let discovery = DiscoveryHost::new(version_stdout);
    let services = discovery.services(host_id.clone());
    let err = block_on(prepare_acp(
        harness,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("qualification.instance").expect("instance"),
            InstanceRevision::new("qualification.revision").expect("revision"),
            host_id,
            InstalledExecutableTarget::new(
                executable,
                InterfaceVersionAxis::new(harness.release_axis()).expect("axis"),
            ),
            environment,
            access_profile,
            PreparedAccessEvidence::caller_asserted(AccessStatus::new(
                access_id,
                CredentialState::NotRequired,
                EntitlementState::Available,
                EndpointAuthorization::Allowed,
                RuntimeReadiness::Ready,
                support_authority,
            )),
        ),
        AcpPreparationProbe::new(
            RequestId::new("qualification-version").expect("request"),
            ScopeId::new("qualification-probe").expect("scope"),
            Deadline::at(MonotonicInstant::from_ticks(1_000)),
            DiscoveryCancellation::new(),
        ),
        services,
    ))
    .expect_err("unqualified or guarded release must fail closed");
    assert_eq!(
        err.stage(),
        swallowtail_runtime::PreparationStage::CompatibilityClassification
    );
}

fn qualify_against_fake(case: &QualificationCase) {
    let harness = case.harness;
    let host_id = ExecutionHostId::new("qualification.host").expect("host");
    let executable = ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
        .expect("approved executable");
    let environment =
        EnvironmentRef::new("qualification.delegated-environment").expect("environment");
    let resource = WorkingResourceRef::new("qualification.workspace").expect("resource");
    let access_id = AccessProfileId::new("qualification.host-owned").expect("profile");
    let mut access_profile = harness.access_profile(access_id);
    let credential_state = match case.credential_ref {
        Some(reference) => {
            access_profile = access_profile
                .with_credential_reference(CredentialRef::new(reference).expect("credential"));
            CredentialState::Ready
        }
        None => CredentialState::NotRequired,
    };
    let effective_access_id = access_profile.id().clone();
    let authority = access_profile.support_authority();
    let discovery = DiscoveryHost::new(case.probe_stdout);

    // The probe and the operation use the same approved host and executable.
    let operation = FixtureHost::with_version(harness, Scenario::Success, case.exact_release);
    let services = operation.services(host_id.clone());
    let prepared = block_on(prepare_acp(
        harness,
        AcpPreparationInput::new(
            ConfiguredInstanceId::new("qualification.instance").expect("instance"),
            InstanceRevision::new("qualification.revision").expect("revision"),
            host_id.clone(),
            InstalledExecutableTarget::new(
                executable.clone(),
                InterfaceVersionAxis::new(harness.release_axis()).expect("axis"),
            ),
            environment.clone(),
            access_profile,
            PreparedAccessEvidence::caller_asserted(AccessStatus::new(
                effective_access_id,
                credential_state,
                EntitlementState::Available,
                EndpointAuthorization::Allowed,
                RuntimeReadiness::Ready,
                authority,
            )),
        ),
        AcpPreparationProbe::new(
            RequestId::new("qualification-version").expect("request"),
            ScopeId::new("qualification-probe").expect("scope"),
            Deadline::at(MonotonicInstant::from_ticks(1_000)),
            DiscoveryCancellation::new(),
        ),
        services.with_process(
            discovery
                .services(host_id.clone())
                .process()
                .expect("probe process")
                .clone(),
        ),
    ))
    .expect("prepare exact executable");

    assert_eq!(
        discovery.observed_process().expect("probe").arguments,
        case.expected_probe_args
    );
    assert_eq!(operation.joins(), 1, "version probe joined");
    assert_eq!(prepared.harness().route_id(), harness.route_id());
    assert_eq!(
        prepared.observation().version().version().as_str(),
        case.exact_release
    );
    assert!(matches!(
        prepared.observation().compatibility(),
        InstalledExecutableCompatibility::Qualified(_)
    ));
    assert_eq!(
        prepared.access_profile().credential_reference().is_some(),
        case.credential_ref.is_some()
    );

    // Use fresh handles so cancellation is observed on a genuinely pending prompt.
    for (host, expected_status, request) in [
        (operation, TerminalStatus::Completed, "completion"),
        (
            FixtureHost::with_version(harness, Scenario::Cancellation, case.exact_release),
            TerminalStatus::Cancelled,
            "cancel",
        ),
    ] {
        let joins_before = host.joins();
        let services = host.services(host_id.clone());
        let session = prepared
            .prepare_session(AcpSessionProfileInput::new(
                RequestId::new(request).expect("request"),
                resource.clone(),
            ))
            .expect("prepared session");
        let mut handle = block_on(session.open_session(services.clone())).expect("session");
        let observed = host.observed_process();
        assert_eq!(observed.executable, executable);
        assert_eq!(observed.arguments, case.expected_args);
        assert_eq!(
            observed.environment.as_slice(),
            std::slice::from_ref(&environment)
        );
        assert_eq!(observed.working_resource.as_ref(), Some(&resource));
        assert_eq!(host.resource_access(), Some(ResourceAccess::Read));
        assert_eq!(
            handle
                .provider_session_ref()
                .expect("session ref")
                .as_provider_value(),
            expected_session_id(harness)
        );
        if harness.route_id() == "claude-agent.acp" {
            assert!(handle.negotiated_model_options().is_some());
        } else {
            assert!(handle.negotiated_model_options().is_none());
        }

        let mut turn = start(&mut *handle, services.clone(), request);
        if expected_status == TerminalStatus::Cancelled {
            block_on(turn.cancellation().request()).expect("cancel pending prompt");
        }
        let events = block_on(turn.take_events().expect("events").collect::<Vec<_>>())
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("events are valid");
        let terminal = block_on(turn.take_terminal_outcome().expect("terminal"));
        assert_eq!(terminal.status(), &expected_status);
        if expected_status == TerminalStatus::Completed {
            assert_eq!(
                terminal.output().expect("output exists").as_str(),
                expected_prompt_output(harness)
            );
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event.kind(), RuntimeEventKind::OutputDelta))
            );
        } else {
            assert!(host.writes().iter().any(|message| {
                message["method"] == "session/cancel"
                    && message["params"]["sessionId"] == expected_session_id(harness)
            }));
        }
        let writes = host.writes();
        assert!(writes.iter().any(|message| {
            message["method"] == "initialize"
                && message["params"]["clientCapabilities"]["terminal"] == serde_json::json!(false)
        }));
        if let Some(method_id) = case.expect_authenticate_method {
            assert!(writes.iter().any(|message| {
                message["method"] == "authenticate"
                    && message["params"]["methodId"] == method_id
                    && message["params"]["_meta"]["headless"] == serde_json::json!(true)
            }));
        } else {
            assert!(
                !writes
                    .iter()
                    .any(|message| message["method"] == "authenticate")
            );
        }
        assert!(writes.iter().any(|message| {
            message["method"] == "session/new"
                && message["params"]["cwd"] == "/private/fixture"
                && message["params"]["mcpServers"] == serde_json::json!([])
        }));
        if let Some(reference) = case.credential_ref {
            assert!(!format!("{writes:?}").contains(reference));
        }
        assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
        assert_eq!(
            block_on(close_session(handle, services)),
            CleanupOutcome::Clean
        );
        assert_eq!(host.releases(), 1);
        let expected_credentials = usize::from(case.credential_ref.is_some());
        assert_eq!(host.credential_acquires(), expected_credentials);
        assert_eq!(host.credential_releases(), expected_credentials);
        assert_eq!(host.process_waits(), 1);
        assert_eq!(host.joins() - joins_before, 2, "prompt and pump joined");
    }
}
