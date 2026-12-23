//! The restricted prepared route issues a persistence binding after the seed
//! prompt, but refuses to attach it with registered tools selected.

use super::{
    CountingDispatcher, assert_forwarded, open_route_with_profile, start_registered_prompt, tool_id,
};
use crate::host_id;
use crate::sdk_support::{CleanupEvent, SdkFixtureHost, SdkScenario, cleanup_request};
use futures_executor::block_on;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use swallowtail_adapter_claude_agent::sdk::ClaudeAgentSdkSessionProfile;
use swallowtail_runtime::{
    CallbackOperationId, CallbackPayload, CallbackResponse, CallbackResult, CleanupOutcome,
    InteractiveSessionHandle, RegisteredToolLimits, RequestId,
};
use swallowtail_testkit::ScriptedAdmissionPort;

#[test]
fn registered_resume_refuses_an_issued_binding_after_joined_close() {
    let host = host_id("claude-agent-sdk.fixture.registered-resume");
    let calls = Arc::new(AtomicUsize::new(0));
    let admission = Arc::new(ScriptedAdmissionPort::current());
    let (mut opened, prepared) = open_route_with_profile(
        host,
        Arc::new(CountingDispatcher {
            calls: Arc::clone(&calls),
        }),
        Arc::clone(&admission),
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission).attesting_empty_owned_tree(),
        RegisteredToolLimits::ceiling(),
        ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true),
    );
    assert_eq!(opened.local.registered_tool_lease_count(), 1);
    assert!(opened.session.resume_binding().is_none());

    let prompt = "Draft the synthetic fixture";
    let pending = start_registered_prompt(&mut opened, "draft", prompt);
    assert_eq!(
        pending.request.operation_id(),
        &CallbackOperationId::Turn(pending.turn_id.clone())
    );
    let responder = pending.callbacks.responder();
    let reused_grant = CallbackResponse::new(
        pending.request.callback_id().clone(),
        pending.turn_id.clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"decision":"allow"}"#.to_vec(), 4096).expect("bounded grant"),
        ),
    );
    assert!(opened.fixture.forwarded_registered_results().is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    pending.decide(true);
    assert_forwarded(&opened, &calls, 1);

    let binding = opened
        .session
        .resume_binding()
        .expect("issued by seed turn")
        .clone();
    assert_eq!(
        opened.session.provider_session_ref(),
        Some(binding.provider_session_ref())
    );
    assert!(
        binding.matches_attachment(
            prepared.plan(),
            prepared
                .request()
                .working_resource()
                .expect("prepared resource"),
            prepared.request().access_policy(),
        )
    );
    let inputs = opened.fixture.inputs();
    let mut opens = inputs.iter().filter(|input| input["command"] == "open");
    let seed_open = opens.next().expect("seed open was sent");
    assert_eq!(seed_open["params"]["persistSession"], true);
    assert!(seed_open["params"].get("resume").is_none());
    assert!(opens.next().is_none());
    let mut queries = inputs.iter().filter(|input| input["command"] == "query");
    assert_eq!(
        queries.next().expect("one seed query")["params"]["text"],
        prompt
    );
    assert!(queries.next().is_none());

    let started = Instant::now();
    let cleanup =
        block_on(Box::new(opened.session).close(cleanup_request(), opened.services.clone()));
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(
        opened
            .fixture
            .cleanup_events()
            .contains(&CleanupEvent::ProcessWait)
    );
    assert!(opened.fixture.spawned_registered_courier().is_none());
    assert_eq!(opened.local.registered_tool_lease_count(), 0);
    assert_eq!(opened.local.operation_bridge_listener_count(), 0);
    let closed_inputs = opened.fixture.inputs();
    assert!(block_on(responder.respond(reused_grant)).is_err());
    assert!(
        opened
            .courier
            .try_call_tool(&tool_id().to_string(), "{}")
            .is_none()
    );
    assert_eq!(opened.fixture.inputs(), closed_inputs);

    // A fresh script instance records any attempted successor traffic. The
    // same local bridge and prepared plan retain their real admission path.
    let successor = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission);
    let services = opened
        .services
        .with_process(Arc::new(successor.clone()))
        .with_credential(Arc::new(successor.clone()))
        .with_working_resource(Arc::new(successor.clone()))
        .with_time(Arc::new(successor.clone()));
    let phases_before = admission.observed_phases();
    let resume = prepared
        .resume_session(
            RequestId::new("registered-resume").expect("request id"),
            binding,
            services,
        )
        .expect("the exact issued binding can form a prepared resume request");
    let Err(error) = block_on(resume) else {
        panic!("registered resume must refuse before opening a successor");
    };
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.claude-agent.sdk.unsupported_input"
    );
    assert_eq!(
        error.diagnostic().message(),
        "Claude Agent SDK sidecar does not support registered tools on resumed sessions"
    );
    assert_eq!(successor.credential_acquisitions(), 0);
    assert_eq!(successor.resource_resolutions(), 0);
    assert!(successor.process_environment_refs().is_empty());
    assert!(successor.inputs().is_empty());
    assert!(successor.spawned_registered_courier().is_none());
    assert_eq!(admission.observed_phases(), phases_before);
    assert_eq!(opened.local.registered_tool_lease_count(), 0);
    assert_eq!(opened.local.operation_bridge_listener_count(), 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
