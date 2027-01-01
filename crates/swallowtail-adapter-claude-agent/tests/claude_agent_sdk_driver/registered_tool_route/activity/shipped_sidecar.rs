//! Tool ownership through the shipped sidecar, its fake SDK peer and the
//! real courier, on a prepared registered-only session.

use super::super::super::local_sidecar::with_sidecar;
use super::*;
use std::fs;
use std::time::Duration;
use swallowtail_runtime::SessionCleanupRequest;

const BOUND: Duration = Duration::from_secs(10);
const LOOKALIKE: &str = "mcp__swallowtail-registered-tools__desktop_reconcile_all";

#[test]
fn shipped_sidecar_reports_approved_and_denied_registered_calls_as_consumer_owned() {
    let scratch = ScratchDir::new("claude-registered-activity-sidecar");
    let root = scratch.path().canonicalize().unwrap();
    let workspace = root.join("workspace");
    fs::create_dir(&workspace).unwrap();
    let host = host_id("claude-agent-sdk.fixture.registered-activity-sidecar");
    let courier = courier_binary();
    let dispatcher = Arc::new(EffectDispatcher::default());
    let credentials = SdkFixtureHost::new(SdkScenario::Complete);
    let builder = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(
            WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
            &workspace,
        )
        .approve_executable(
            ExecutableRef::new("fixture.registered-tool.courier").unwrap(),
            courier.path(),
        )
        .approve_environment(
            EnvironmentRef::new("fixture.registered-tool.environment").unwrap(),
            [("PATH".into(), "/usr/bin".into())],
        )
        .with_registered_tool_dispatcher(Arc::clone(&dispatcher) as _);
    let local = with_sidecar(builder, &root, SDK_VERSION, "registered-activity")
        .build_services(host.clone());
    let services = local
        .services()
        .clone()
        .with_credential(Arc::new(credentials.clone()));
    let deadline = || {
        let now = services.time().unwrap().now();
        Deadline::at(now.saturating_add_duration(BOUND))
    };
    let prepared = prepare_claude_agent_sdk_session(
        preparation_with_deadline(host.clone(), deadline())
            .with_package_native_pair(
                ClaudeAgentSdkPackageNativePair::from_package_version(SDK_VERSION).unwrap(),
            )
            .with_registered_only(
                registered_preparation(&host, &[RECONCILE]),
                local.clone(),
                ResourceAccess::ReadWrite,
            )
            .unwrap(),
        SessionOptions::default(),
    )
    .unwrap();
    let mut session = block_on(prepared.open_route_session(services.clone())).unwrap();

    for (turn, decision, status) in [
        (1, "allow", ActivityStatus::Completed),
        (2, "deny", ActivityStatus::Failed),
    ] {
        let mut running = Turn::start_by(
            &mut session,
            &services,
            &credentials,
            &format!("turn-{turn}"),
            deadline(),
        );
        running.answer(WRITE_TOOL, decision);
        let (terminal, seen) = running.settle(Some(prepared.evidence().observable_activity()));
        assert_eq!(terminal, TerminalStatus::Completed);
        let call = format!("call-{turn}");
        let lookalike = format!("lookalike-{turn}");
        assert_eq!(
            seen,
            [
                started(&lookalike, LOOKALIKE, ActivityKind::ProviderOwnedTool),
                started(&call, WRITE_TOOL, ActivityKind::ConsumerOwnedTool),
                completed(
                    &lookalike,
                    LOOKALIKE,
                    ActivityKind::ProviderOwnedTool,
                    ActivityStatus::Failed
                ),
                completed(&call, WRITE_TOOL, ActivityKind::ConsumerOwnedTool, status),
            ]
        );
        assert_eq!(
            dispatcher.reached(),
            ["desktop/reconcile"],
            "only the approved call reached the host"
        );
    }

    // The local supervisor proves only root exit, so cleanup is degraded.
    let outcome =
        block_on(Box::new(session).close(SessionCleanupRequest::new(deadline()), services.clone()));
    assert!(matches!(outcome, CleanupOutcome::Degraded(_)));
    assert_eq!(local.registered_tool_lease_count(), 0);
    assert_eq!(local.operation_bridge_listener_count(), 0);
    local.shutdown_task_reapers().unwrap();
}
