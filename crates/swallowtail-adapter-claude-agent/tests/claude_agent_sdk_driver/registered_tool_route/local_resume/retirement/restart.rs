//! Real process boundary for a binding issued by the tree-attested control.

use super::{assert_resume_refused, bounded_exit};
use crate::claude_agent_sdk_driver::registered_tool_route::{
    CountingDispatcher, OPEN_DEADLINE_TICKS, courier_binary, opt_in_resume::opt_in_profile,
    preparation_for,
};
use crate::sdk_support::{
    SdkFixtureHost, SdkScenario, cleanup_request, preparation_with_deadline, turn_request,
};
use futures_executor::block_on;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, atomic::Ordering};
use swallowtail_adapter_claude_agent::sdk::prepare_claude_agent_sdk_session;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, EnvironmentRef, ExecutableRef, InteractiveSessionHandle,
    MonotonicInstant, PersistedSessionResumeBinding, SessionOptions, SessionResumeBinding,
    WorkingResourceRef,
};
use swallowtail_testkit::{ScratchDir, ScriptedAdmissionPort, fixture_admission};

const RESTART_ROOT: &str = "SWALLOWTAIL_TEST_REGISTERED_RESUME_RESTART_ROOT";
const RESTART_COURIER: &str = "SWALLOWTAIL_TEST_REGISTERED_RESUME_RESTART_COURIER";

#[test]
fn account_recheck_and_real_process_restart_preserve_registered_resume_refusals() {
    let scratch = ScratchDir::new("claude-retirement-restart");
    let inherited = std::env::var_os(RESTART_ROOT);
    let root = inherited.as_deref().map_or(scratch.path(), Path::new);
    let host = crate::host_id("claude-agent-sdk.fixture.retirement-restart");
    let workspace = WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap();
    let executable = ExecutableRef::new("fixture.registered-tool.courier").unwrap();
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").unwrap();
    let owned_courier = inherited.is_none().then(courier_binary);
    let inherited_courier = std::env::var_os(RESTART_COURIER);
    let courier = owned_courier.as_ref().map_or_else(
        || {
            Path::new(
                inherited_courier
                    .as_deref()
                    .expect("parent owns the courier"),
            )
        },
        |courier| courier.path(),
    );
    let calls = Arc::default();
    let fixture = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
        .attesting_empty_owned_tree()
        .with_session_id("restart-control-session");
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(workspace.clone(), root)
        .approve_executable(executable.clone(), courier)
        .approve_environment(environment.clone(), [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(Arc::new(CountingDispatcher {
            calls: Arc::clone(&calls),
        }))
        .with_registered_tool_clock(Arc::new(fixture.clone()))
        .build_services(host.clone());
    let services = local
        .services()
        .clone()
        .with_process(Arc::new(fixture.clone()))
        .with_time(Arc::new(fixture.clone()))
        .with_credential(Arc::new(fixture.clone()));
    let prepared = prepare_claude_agent_sdk_session(
        preparation_with_deadline(
            host.clone(),
            Deadline::at(MonotonicInstant::from_ticks(OPEN_DEADLINE_TICKS)),
        )
        .with_session_profile(opt_in_profile())
        .with_registered_tools(
            preparation_for(
                host,
                fixture_admission(Arc::new(ScriptedAdmissionPort::current())),
                executable,
                environment,
            ),
            local.clone(),
        )
        .unwrap(),
        SessionOptions::default(),
    )
    .unwrap();
    let persisted_path = root.join("resume-binding");
    let child_receipt = root.join("restart-refusal-observed");

    if inherited.is_some() {
        let record =
            PersistedSessionResumeBinding::from_bytes(fs::read(persisted_path).unwrap()).unwrap();
        let binding = SessionResumeBinding::restore_persisted(
            &record,
            prepared.plan(),
            &workspace,
            prepared.request().access_policy(),
        )
        .unwrap();
        assert_eq!(
            binding.provider_session_ref().as_provider_value(),
            "restart-control-session"
        );
        assert_resume_refused(
            &prepared,
            &binding,
            &services,
            "swallowtail.claude-agent.sdk.registered_resume_retirement_missing",
        );
        assert!(fixture.inputs().is_empty());
        assert_eq!(fixture.credential_acquisitions(), 0);
        fs::write(&child_receipt, b"retirement_missing").unwrap();
    } else {
        let mut seed = block_on(prepared.open_route_session(services.clone())).unwrap();
        super::start_registered_turn(
            &mut seed,
            turn_request("restart-control-seed", "Seed the process-boundary control")
                .with_deadline(Deadline::at(MonotonicInstant::from_ticks(
                    OPEN_DEADLINE_TICKS,
                ))),
            services.clone(),
        )
        .decide(true);
        let binding = seed.resume_binding().unwrap().clone();
        assert_eq!(
            block_on(Box::new(seed).close(cleanup_request(), services.clone())),
            CleanupOutcome::Clean
        );
        fs::write(
            persisted_path,
            binding
                .export_persisted(prepared.plan())
                .unwrap()
                .as_bytes(),
        )
        .unwrap();

        let test = concat!(
            module_path!(),
            "::account_recheck_and_real_process_restart_preserve_registered_resume_refusals"
        );
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test.split_once("::").unwrap().1, "--nocapture"])
            .env(RESTART_ROOT, root)
            .env(RESTART_COURIER, courier)
            .spawn()
            .unwrap();
        assert!(bounded_exit(child).success());
        assert_eq!(fs::read(child_receipt).unwrap(), b"retirement_missing");

        // The surviving host still has its receipt, so this attempt reaches the
        // independent account check. Failed open consumes that one-use receipt.
        let account =
            SdkFixtureHost::new(SdkScenario::ResumeAccountMismatch).attesting_empty_owned_tree();
        let wrong_account = services
            .clone()
            .with_process(Arc::new(account.clone()))
            .with_credential(Arc::new(account.clone()));
        assert_resume_refused(
            &prepared,
            &binding,
            &wrong_account,
            "swallowtail.claude-agent.sdk.resume_account_mismatch",
        );
        assert_eq!(account.credential_acquisitions(), 1);
        assert!(
            account
                .inputs()
                .iter()
                .all(|input| input["command"] != "query")
        );
        assert_resume_refused(
            &prepared,
            &binding,
            &services,
            "swallowtail.claude-agent.sdk.registered_resume_replayed",
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
    assert_eq!(local.registered_tool_lease_count(), 0);
    assert_eq!(local.operation_bridge_listener_count(), 0);
    local.shutdown_task_reapers().unwrap();
}
