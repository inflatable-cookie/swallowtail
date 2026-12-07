use crate::conformance::start;
use crate::support::{FixtureHost, Scenario, close_session, discovery::DiscoveryHost};
use futures_executor::block_on;
use futures_util::StreamExt;
use swallowtail_adapter_acp::{
    AcpHarness, AcpPreparationInput, AcpPreparationProbe, AcpSessionProfileInput, GOOSE, KIRO,
    prepare_acp,
};
use swallowtail_core::{
    AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialState, EndpointAuthorization,
    EntitlementState, ExecutionHostId, InstalledExecutableCompatibility, InstanceRevision,
    InterfaceVersionAxis, ResourceAccess, RuntimeReadiness, SupportAuthority,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, EnvironmentRef, ExecutableRef,
    InstalledExecutableTarget, MonotonicInstant, PreparedAccessEvidence, RequestId,
    RuntimeEventKind, ScopeId, TerminalStatus, WorkingResourceRef,
};

#[test]
fn goose_qualification_scenario_against_fake() {
    qualify_against_fake(&GOOSE, "1.59.0");
}

#[test]
fn kiro_qualification_scenario_against_fake() {
    qualify_against_fake(&KIRO, "2.21.4");
}

fn qualify_against_fake(harness: &'static AcpHarness, exact_release: &str) {
    let host_id = ExecutionHostId::new("qualification.host").expect("host");
    let executable = ExecutableRef::new(format!("/fixture/bin/{}", harness.executable_name()))
        .expect("approved executable");
    let environment =
        EnvironmentRef::new("qualification.delegated-environment").expect("environment");
    let resource = WorkingResourceRef::new("qualification.workspace").expect("resource");
    let access_id = AccessProfileId::new("qualification.host-owned").expect("profile");
    let discovery = DiscoveryHost::new(&format!("{} {exact_release}", harness.executable_name()));

    // The probe and the operation use the same approved host and executable.
    let operation = FixtureHost::with_version(harness, Scenario::Success, exact_release);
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
            harness.access_profile(access_id.clone()),
            PreparedAccessEvidence::caller_asserted(AccessStatus::new(
                access_id,
                CredentialState::NotRequired,
                EntitlementState::Available,
                EndpointAuthorization::Allowed,
                RuntimeReadiness::Ready,
                SupportAuthority::ProviderSupported,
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
        ["--version"]
    );
    assert_eq!(operation.joins(), 1, "version probe joined");
    assert_eq!(prepared.harness().route_id(), harness.route_id());
    assert_eq!(
        prepared.observation().version().version().as_str(),
        exact_release
    );
    assert!(matches!(
        prepared.observation().compatibility(),
        InstalledExecutableCompatibility::Qualified(_)
    ));
    assert!(prepared.access_profile().credential_reference().is_none());

    // Use fresh handles so cancellation is observed on a genuinely pending prompt.
    for (host, expected_status, request) in [
        (operation, TerminalStatus::Completed, "completion"),
        (
            FixtureHost::with_version(harness, Scenario::Cancellation, exact_release),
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
        assert_eq!(observed.arguments, ["acp"]);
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
            "opaque-fixture-session"
        );
        assert!(handle.negotiated_model_options().is_none());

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
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event.kind(), RuntimeEventKind::OutputDelta))
            );
        } else {
            assert!(host.writes().iter().any(|message| {
                message["method"] == "session/cancel"
                    && message["params"]["sessionId"] == "opaque-fixture-session"
            }));
        }
        let writes = host.writes();
        assert!(writes.iter().any(|message| {
            message["method"] == "session/new"
                && message["params"]["cwd"] == "/private/fixture"
                && message["params"]["mcpServers"] == serde_json::json!([])
        }));
        assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
        assert_eq!(
            block_on(close_session(handle, services)),
            CleanupOutcome::Clean
        );
        assert_eq!(host.releases(), 1);
        assert_eq!(host.process_waits(), 1);
        assert_eq!(host.joins() - joins_before, 2, "prompt and pump joined");
    }
}
