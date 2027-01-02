//! A settled host effect is separate from the provider's delivery of its result.

use super::{BOUND, assert_resume_refused, wait_for};
use crate::claude_agent_sdk_driver::registered_tool_route::{
    CountingDispatcher, open_route_with_workspace, opt_in_resume::opt_in_profile,
    start_registered_prompt, tool_id,
};
use crate::sdk_support::{SdkFixtureHost, SdkScenario, cleanup_request};
use futures_executor::block_on;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    BoxFuture, InteractiveSessionHandle, RegisteredToolCall, RegisteredToolDispatchContext,
    RegisteredToolDispatcher, RegisteredToolLimits, RegisteredToolOutcome, RuntimeFailure,
    WorkingResourceRef,
};
use swallowtail_testkit::{ScratchDir, ScriptedAdmissionPort};

struct AppliedEffect {
    file: PathBuf,
    applied: AtomicBool,
    reconciled: AtomicBool,
    result: CountingDispatcher,
}

impl RegisteredToolDispatcher for AppliedEffect {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        Box::pin(async move {
            fs::write(&self.file, b"committed before close").unwrap();
            self.applied.store(true, Ordering::SeqCst);
            wait_for(BOUND, || {
                context.cancellation().is_cancelled().then_some(())
            });
            // Close asks the dispatcher to stop. This host-owned receipt
            // accounts for the effect already applied before that request.
            assert_eq!(fs::read(&self.file).unwrap(), b"committed before close");
            self.reconciled.store(true, Ordering::SeqCst);
            self.result.dispatch(call, context).await
        })
    }
}

#[test]
fn registered_close_joins_and_accounts_for_an_already_applied_effect() {
    let scratch = ScratchDir::new("claude-retirement-effect");
    let host = crate::host_id("claude-agent-sdk.fixture.retirement-effect");
    let workspace = Arc::new(
        LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_working_resource(
                WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
                scratch.path(),
            )
            .build(),
    );
    let dispatcher = Arc::new(AppliedEffect {
        file: scratch.path().join("effect-receipt"),
        applied: AtomicBool::new(false),
        reconciled: AtomicBool::new(false),
        result: CountingDispatcher {
            calls: Arc::default(),
        },
    });
    let (mut opened, prepared) = open_route_with_workspace(
        host,
        dispatcher.clone(),
        Arc::new(ScriptedAdmissionPort::current()),
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission),
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(workspace),
    );

    start_registered_prompt(&mut opened, "effect-seed", "Seed without an effect").decide(false);
    let binding = opened.session.resume_binding().unwrap().clone();
    // Drive the already-negotiated courier directly so its blocking read in
    // the scripted SDK cannot serialize close behind the in-flight call.
    opened
        .courier
        .send_tool_call(7, &tool_id().to_string(), "{}");
    wait_for(BOUND, || {
        dispatcher.applied.load(Ordering::SeqCst).then_some(())
    });
    assert!(!dispatcher.reconciled.load(Ordering::SeqCst));

    let outcome =
        block_on(Box::new(opened.session).close(cleanup_request(), opened.services.clone()));
    assert_eq!(
        outcome.diagnostic().unwrap().code(),
        "swallowtail.claude-agent.sdk.close_root_only_degraded"
    );
    assert!(dispatcher.reconciled.load(Ordering::SeqCst));
    assert_eq!(dispatcher.result.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        fs::read(&dispatcher.file).unwrap(),
        b"committed before close"
    );
    if let Some(response) = opened.courier.read_stdout_line() {
        let response: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["id"], 7);
        assert!(response["error"].is_object() || response["result"]["isError"] == true);
    }
    assert_resume_refused(
        &prepared,
        &binding,
        &opened.services,
        "swallowtail.claude-agent.sdk.registered_resume_retirement_missing",
    );
    assert_eq!(opened.local.registered_tool_lease_count(), 0);
    assert_eq!(opened.local.operation_bridge_listener_count(), 0);
    opened.local.shutdown_task_reapers().unwrap();
}
