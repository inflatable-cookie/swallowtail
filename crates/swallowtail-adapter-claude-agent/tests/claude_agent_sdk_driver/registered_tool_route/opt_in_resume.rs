//! Same-host opt-in registered-tool resume proofs under Contract 063.
//!
//! Exercises the real prepared `claude-agent.sdk` facade, real local
//! `OperationBridgeRegistry` and `LocalRegisteredToolBridgeHostService`, real
//! `swallowtail-registered-tool-courier`, and scripted sidecar peer. No live
//! accounts, credentials, or native original launches are used.

use super::{
    OPEN_DEADLINE_TICKS, OpenedRoute, courier_binary, open_route_with_workspace, preparation_for,
    schema_with_document, snapshot_with_input, start_registered_prompt, tool_id,
};
use crate::host_id;
use crate::sdk_support::{
    CleanupEvent, SdkFixtureHost, SdkScenario, cleanup_request, preparation_with_deadline,
    prepared_session,
};
use futures_executor::block_on;
use std::fs;
use std::future::ready;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkSessionProfile, prepare_claude_agent_sdk_session,
};
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    BoxFuture, CallbackOperationId, CallbackPayload, CallbackResponse, CallbackResult,
    CleanupOutcome, Deadline, EnvironmentRef, ExecutableRef, InteractiveSessionHandle,
    MonotonicInstant, OperationContent, RegisteredToolCall, RegisteredToolDispatchContext,
    RegisteredToolDispatcher, RegisteredToolLimits, RegisteredToolOutcome, RegisteredToolPayload,
    RegisteredToolPreparation, RegisteredToolResult, RegisteredToolSchemaDigest,
    RegisteredToolSchemaMediaType, RegisteredToolSelection, RequestId, RuntimeFailure,
    RuntimeTurnId, SessionOptions, TurnRequest, WorkingResourceService,
};
use swallowtail_testkit::{ScratchDir, ScriptedAdmissionPort, fixture_admission};

/// Dispatcher that records observed bridge lease generations and writes a
/// synthetic revision to a scratch file on each admitted call.
struct SyntheticRevisionDispatcher {
    calls: Arc<AtomicUsize>,
    generations: Arc<Mutex<Vec<u64>>>,
    revision_file: PathBuf,
}

impl RegisteredToolDispatcher for SyntheticRevisionDispatcher {
    fn dispatch(
        &self,
        call: RegisteredToolCall,
        _context: RegisteredToolDispatchContext,
    ) -> BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>> {
        let count = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        let generation = call.binding().lease_generation().get();
        self.generations.lock().unwrap().push(generation);
        let revision = format!("revision-{count}-gen-{generation}");
        fs::write(&self.revision_file, &revision).expect("write synthetic revision");
        let payload = RegisteredToolPayload::new(
            RegisteredToolSchemaMediaType::new("application/json").expect("media type"),
            format!("{{\"revision\":{revision:?}}}").into_bytes(),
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

fn opt_in_profile() -> ClaudeAgentSdkSessionProfile {
    ClaudeAgentSdkSessionProfile::read_only()
        .with_persist_session(true)
        .with_same_host_registered_tool_resume()
}

fn workspace_host(
    reference: swallowtail_runtime::WorkingResourceRef,
    root: &std::path::Path,
) -> Arc<dyn WorkingResourceService> {
    Arc::new(
        LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_working_resource(reference, root)
            .build(),
    )
}

fn bridge_generation(local: &swallowtail_host_local::LocalHostServices, request_id: &str) -> u64 {
    let turn = RuntimeTurnId::new(format!("claude-agent-sdk:registered:{request_id}")).unwrap();
    let observed = local.operation_bridge_generations(&turn);
    let [("registered-tool", generation)] = observed.as_slice() else {
        panic!("expected one live registered-tool generation for {request_id}, got {observed:?}");
    };
    *generation
}

#[test]
fn opt_in_registered_resume_runs_fresh_authority_revision_denial_and_clean_teardown() {
    let scratch = ScratchDir::new("claude-opt-in-registered-resume");
    let root = scratch.path().join("workspace");
    fs::create_dir(&root).unwrap();
    let revision_file = root.join("draft.txt");
    let host = host_id("claude-agent-sdk.fixture.opt-in-registered-resume");
    let reference = prepared_session(host.clone())
        .request()
        .working_resource()
        .unwrap()
        .clone();
    let workspace = workspace_host(reference, &root);

    let calls = Arc::new(AtomicUsize::new(0));
    let generations = Arc::new(Mutex::new(Vec::new()));
    let admission = Arc::new(ScriptedAdmissionPort::current());
    let dispatcher = Arc::new(SyntheticRevisionDispatcher {
        calls: Arc::clone(&calls),
        generations: Arc::clone(&generations),
        revision_file: revision_file.clone(),
    });

    // Generation 1: seed session with opt-in same-host registered resume.
    let seed_fixture = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
        .attesting_empty_owned_tree()
        .with_session_id("session-opt-in-1");
    let (mut seed, prepared) = open_route_with_workspace(
        host.clone(),
        dispatcher,
        Arc::clone(&admission),
        seed_fixture,
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(Arc::clone(&workspace)),
    );
    let seed_request_id = prepared.request().request_id().as_str().to_owned();
    let gen1 = bridge_generation(&seed.local, &seed_request_id);
    assert_eq!(seed.local.registered_tool_lease_count(), 1);
    assert_eq!(seed.local.operation_bridge_listener_count(), 1);

    let seed_prompt = "Draft the synthetic fixture";
    let pending_seed = start_registered_prompt(&mut seed, "seed-turn", seed_prompt);
    assert_eq!(
        pending_seed.request.operation_id(),
        &CallbackOperationId::Turn(pending_seed.turn_id.clone())
    );
    let seed_responder = pending_seed.callbacks.responder();
    let stale_seed_grant = CallbackResponse::new(
        pending_seed.request.callback_id().clone(),
        pending_seed.turn_id.clone(),
        CallbackResult::Success(
            CallbackPayload::new(br#"{"decision":"allow"}"#.to_vec(), 4096).expect("bounded grant"),
        ),
    );
    pending_seed.decide(true);
    let seed_forwarded = seed.fixture.forwarded_registered_results();
    assert_eq!(seed_forwarded.len(), 1);
    assert!(seed_forwarded[0].contains(&format!("revision-1-gen-{gen1}")));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        fs::read_to_string(&revision_file).unwrap(),
        format!("revision-1-gen-{gen1}")
    );
    assert_eq!(*generations.lock().unwrap(), vec![gen1]);

    let binding = seed
        .session
        .resume_binding()
        .expect("seed turn issued binding")
        .clone();
    assert_eq!(
        binding.provider_session_ref().as_provider_value(),
        "session-opt-in-1"
    );

    // Concurrent successor while predecessor is still active must fail closed.
    let active_probe = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission);
    let active_services = seed
        .services
        .clone()
        .with_process(Arc::new(active_probe.clone()))
        .with_credential(Arc::new(active_probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(active_probe.clone()));
    let Err(active_error) = block_on(
        prepared
            .resume_session(
                RequestId::new("resume-while-active").unwrap(),
                binding.clone(),
                active_services,
            )
            .expect("valid resume request"),
    ) else {
        panic!("resume must fail closed while predecessor is active");
    };
    assert_eq!(
        active_error.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_predecessor_active"
    );
    assert_eq!(active_probe.credential_acquisitions(), 0);
    assert!(active_probe.inputs().is_empty());

    // Verified clean close of generation 1.
    let started = Instant::now();
    let cleanup = block_on(Box::new(seed.session).close(cleanup_request(), seed.services.clone()));
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(
        seed.fixture
            .cleanup_events()
            .contains(&CleanupEvent::ProcessWait)
    );
    assert!(seed.fixture.spawned_registered_courier().is_none());
    assert_eq!(seed.local.registered_tool_lease_count(), 0);
    assert_eq!(seed.local.operation_bridge_listener_count(), 0);
    // Stale predecessor grant and courier produce zero effect.
    assert!(block_on(seed_responder.respond(stale_seed_grant)).is_err());
    assert!(
        seed.courier
            .try_call_tool(&tool_id().to_string(), "{}")
            .is_none()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // `resume_session_at` remains unsupported even with opt-in enabled.
    let boundary_probe = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission);
    let boundary_services = seed
        .services
        .clone()
        .with_process(Arc::new(boundary_probe.clone()))
        .with_credential(Arc::new(boundary_probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(boundary_probe.clone()));
    let Err(boundary_error) = block_on(
        prepared
            .resume_session_at(
                RequestId::new("resume-at-refused").unwrap(),
                binding.clone(),
                "msg-1",
                boundary_services,
            )
            .expect("valid resume_session_at request"),
    ) else {
        panic!("resume_session_at must remain unsupported for registered tools");
    };
    assert_eq!(
        boundary_error.diagnostic().code(),
        "swallowtail.claude-agent.sdk.unsupported_input"
    );
    assert_eq!(boundary_probe.credential_acquisitions(), 0);
    assert!(boundary_probe.inputs().is_empty());

    // Generation 2: genuine prepared resume with fresh authority and synthetic revision.
    let gen2_fixture = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
        .attesting_empty_owned_tree()
        .with_session_id("session-opt-in-1");
    let gen2_services = seed
        .services
        .clone()
        .with_process(Arc::new(gen2_fixture.clone()))
        .with_credential(Arc::new(gen2_fixture.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(gen2_fixture.clone()));
    let gen2_session = block_on(
        prepared
            .resume_session(
                RequestId::new("resume-gen-2").unwrap(),
                binding.clone(),
                gen2_services.clone(),
            )
            .expect("valid gen2 resume request"),
    )
    .expect("opt-in same-host registered resume succeeds");
    let gen2 = bridge_generation(&seed.local, "resume-gen-2");
    assert_ne!(
        gen2, gen1,
        "resumed session must mint a distinct generation"
    );
    assert_eq!(seed.local.registered_tool_lease_count(), 1);
    assert_eq!(seed.local.operation_bridge_listener_count(), 1);

    let gen2_courier = super::CourierClient {
        process: gen2_fixture
            .spawned_registered_courier()
            .expect("gen2 spawned fresh courier"),
    };
    let mut gen2_opened = OpenedRoute {
        session: gen2_session,
        fixture: gen2_fixture,
        local: seed.local.clone(),
        services: gen2_services,
        courier: gen2_courier,
        _courier_binary: seed._courier_binary,
    };
    let revision_prompt = "Apply the synthetic revision";
    let pending_gen2 = start_registered_prompt(&mut gen2_opened, "revision-turn", revision_prompt);
    assert_eq!(
        gen2_opened
            .session
            .provider_session_ref()
            .map(|r| r.as_provider_value()),
        Some("session-opt-in-1")
    );
    // Verify wire: resume carries same provider session and ONLY the new prompt.
    let gen2_inputs = gen2_opened.fixture.inputs();
    let gen2_open = gen2_inputs
        .iter()
        .find(|input| input["command"] == "open")
        .expect("gen2 open sent");
    assert_eq!(gen2_open["params"]["persistSession"], true);
    assert_eq!(gen2_open["params"]["resume"], "session-opt-in-1");
    let gen2_queries: Vec<_> = gen2_inputs
        .iter()
        .filter(|input| input["command"] == "query")
        .collect();
    assert_eq!(gen2_queries.len(), 1);
    assert_eq!(gen2_queries[0]["params"]["text"], revision_prompt);
    assert_ne!(gen2_queries[0]["params"]["text"], seed_prompt);

    // Fresh one-use approval triggers revision under distinct generation gen2.
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    pending_gen2.decide(true);
    let gen2_forwarded = gen2_opened.fixture.forwarded_registered_results();
    assert_eq!(gen2_forwarded.len(), 1);
    assert!(gen2_forwarded[0].contains(&format!("revision-2-gen-{gen2}")));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        fs::read_to_string(&revision_file).unwrap(),
        format!("revision-2-gen-{gen2}")
    );
    assert_eq!(*generations.lock().unwrap(), vec![gen1, gen2]);

    // Clean close of generation 2 retires it for generation 3.
    let cleanup2 = block_on(
        Box::new(gen2_opened.session).close(cleanup_request(), gen2_opened.services.clone()),
    );
    assert_eq!(cleanup2, CleanupOutcome::Clean);
    assert!(gen2_opened.fixture.spawned_registered_courier().is_none());
    assert_eq!(gen2_opened.local.registered_tool_lease_count(), 0);
    assert_eq!(gen2_opened.local.operation_bridge_listener_count(), 0);

    // Generation 3: resumed denial and revoked admission leave revision-2 intact.
    let gen3_fixture = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
        .attesting_empty_owned_tree()
        .with_session_id("session-opt-in-1");
    let gen3_services = gen2_opened
        .services
        .clone()
        .with_process(Arc::new(gen3_fixture.clone()))
        .with_credential(Arc::new(gen3_fixture.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(gen3_fixture.clone()));
    let gen3_session = block_on(
        prepared
            .resume_session(
                RequestId::new("resume-gen-3").unwrap(),
                binding.clone(),
                gen3_services.clone(),
            )
            .expect("valid gen3 resume request"),
    )
    .expect("gen3 resume succeeds after gen2 clean close");
    let gen3 = bridge_generation(&gen2_opened.local, "resume-gen-3");
    assert_ne!(gen3, gen2);
    assert_ne!(gen3, gen1);

    let gen3_courier = super::CourierClient {
        process: gen3_fixture
            .spawned_registered_courier()
            .expect("gen3 spawned fresh courier"),
    };
    let mut gen3_opened = OpenedRoute {
        session: gen3_session,
        fixture: gen3_fixture,
        local: gen2_opened.local.clone(),
        services: gen3_services,
        courier: gen3_courier,
        _courier_binary: gen2_opened._courier_binary,
    };
    // Denial: 0 new dispatcher calls, revision file untouched.
    let pending_deny = start_registered_prompt(&mut gen3_opened, "deny-turn", "Denied follow-up");
    pending_deny.decide(false);
    assert!(
        gen3_opened
            .fixture
            .forwarded_registered_results()
            .is_empty()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        fs::read_to_string(&revision_file).unwrap(),
        format!("revision-2-gen-{gen2}")
    );

    // Revocation: revoking admission before allow rejects dispatch/effect.
    admission.revoke_now();
    let pending_revoked =
        start_registered_prompt(&mut gen3_opened, "revoked-turn", "Revoked follow-up");
    pending_revoked.decide(true);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        fs::read_to_string(&revision_file).unwrap(),
        format!("revision-2-gen-{gen2}")
    );

    let cleanup3 = block_on(
        Box::new(gen3_opened.session).close(cleanup_request(), gen3_opened.services.clone()),
    );
    assert_eq!(cleanup3, CleanupOutcome::Clean);
    assert!(gen3_opened.fixture.spawned_registered_courier().is_none());
    assert_eq!(gen3_opened.local.registered_tool_lease_count(), 0);
    assert_eq!(gen3_opened.local.operation_bridge_listener_count(), 0);

    // Consume gen3 once via a fresh resume, then verify stale replay fails closed.
    let gen4_fixture = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
        .attesting_empty_owned_tree()
        .with_session_id("session-opt-in-1");
    let gen4_services = gen3_opened
        .services
        .clone()
        .with_process(Arc::new(gen4_fixture.clone()))
        .with_credential(Arc::new(gen4_fixture.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(gen4_fixture.clone()));
    let gen4_session = block_on(
        prepared
            .resume_session(
                RequestId::new("resume-gen-4").unwrap(),
                binding.clone(),
                gen4_services.clone(),
            )
            .expect("valid gen4 resume request"),
    )
    .expect("gen4 consumes gen3 retirement");
    // Drop gen4 without closing cleanly (non-clean teardown -> no new retirement).
    drop(gen4_session);
    // Replaying the consumed retirement must fail closed before any host work.
    let replay_probe = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission);
    let replay_services = gen3_opened
        .services
        .clone()
        .with_process(Arc::new(replay_probe.clone()))
        .with_credential(Arc::new(replay_probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(replay_probe.clone()));
    let Err(replay_error) = block_on(
        prepared
            .resume_session(
                RequestId::new("resume-replay").unwrap(),
                binding,
                replay_services,
            )
            .expect("valid replay request"),
    ) else {
        panic!("replaying a consumed retirement must fail closed");
    };
    assert!(
        matches!(
            replay_error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.registered_resume_replayed"
                | "swallowtail.claude-agent.sdk.registered_resume_predecessor_active"
        ),
        "unexpected replay code: {}",
        replay_error.diagnostic().code()
    );
    assert_eq!(replay_probe.credential_acquisitions(), 0);
    assert!(replay_probe.inputs().is_empty());
}

#[test]
fn opt_in_registered_resume_refuses_independent_conversation_host_root_and_schema_drift() {
    let scratch = ScratchDir::new("claude-opt-in-drift");
    let root = scratch.path().join("workspace");
    fs::create_dir(&root).unwrap();
    let host = host_id("claude-agent-sdk.fixture.opt-in-drift");
    let reference = prepared_session(host.clone())
        .request()
        .working_resource()
        .unwrap()
        .clone();
    let workspace = workspace_host(reference.clone(), &root);

    let calls = Arc::new(AtomicUsize::new(0));
    let admission = Arc::new(ScriptedAdmissionPort::current());
    let (mut seed_a, prepared_a) = open_route_with_workspace(
        host.clone(),
        Arc::new(super::CountingDispatcher {
            calls: Arc::clone(&calls),
        }),
        Arc::clone(&admission),
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
            .attesting_empty_owned_tree()
            .with_session_id("session-alpha"),
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(Arc::clone(&workspace)),
    );
    start_registered_prompt(&mut seed_a, "seed-a", "Seed alpha").decide(false);
    let binding_a = seed_a.session.resume_binding().unwrap().clone();
    assert_eq!(
        block_on(Box::new(seed_a.session).close(cleanup_request(), seed_a.services.clone())),
        CleanupOutcome::Clean
    );

    // Independent predecessor B on a separate host issues `session-beta`.
    let (mut seed_b, _prepared_b) = open_route_with_workspace(
        host.clone(),
        Arc::new(super::CountingDispatcher {
            calls: Arc::clone(&calls),
        }),
        Arc::clone(&admission),
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
            .attesting_empty_owned_tree()
            .with_session_id("session-beta"),
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(Arc::clone(&workspace)),
    );
    start_registered_prompt(&mut seed_b, "seed-b", "Seed beta").decide(false);
    let binding_b = seed_b.session.resume_binding().unwrap().clone();
    assert_ne!(
        binding_a.provider_session_ref(),
        binding_b.provider_session_ref()
    );
    assert_eq!(
        block_on(Box::new(seed_b.session).close(cleanup_request(), seed_b.services.clone())),
        CleanupOutcome::Clean
    );

    // 1. Independent issued conversation mismatch: presenting binding_b on host A refuses.
    let probe = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission);
    let services_a = seed_a
        .services
        .clone()
        .with_process(Arc::new(probe.clone()))
        .with_credential(Arc::new(probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(probe.clone()));
    let Err(conv_err) = block_on(
        prepared_a
            .resume_session(
                RequestId::new("drift-conv").unwrap(),
                binding_b,
                services_a.clone(),
            )
            .expect("valid request"),
    ) else {
        panic!("independent conversation mismatch must refuse");
    };
    assert_eq!(
        conv_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_retirement_missing"
    );
    assert_eq!(probe.credential_acquisitions(), 0);
    assert!(probe.inputs().is_empty());

    // 2. Host restart / durable binding alone: brand-new LocalHostServices refuses.
    let courier = courier_binary();
    let executable = ExecutableRef::new("fixture.registered-tool.courier").unwrap();
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").unwrap();
    let restarted_local = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable.clone(), courier.path())
        .approve_environment(environment.clone(), [("PATH".into(), "/usr/bin".into())])
        .with_registered_tool_dispatcher(Arc::new(super::CountingDispatcher {
            calls: Arc::clone(&calls),
        }))
        .with_registered_tool_clock(Arc::new(probe.clone()))
        .build_services(host.clone());
    let restarted_services = restarted_local
        .services()
        .clone()
        .with_process(Arc::new(probe.clone()))
        .with_credential(Arc::new(probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(probe.clone()));
    let Err(restart_err) = block_on(
        prepared_a
            .resume_session(
                RequestId::new("drift-restart").unwrap(),
                binding_a.clone(),
                restarted_services,
            )
            .expect("valid request"),
    ) else {
        panic!("host restart with durable binding alone must refuse");
    };
    assert_eq!(
        restart_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_retirement_missing"
    );
    assert_eq!(probe.credential_acquisitions(), 0);

    // 3. Workspace issuer replacement: same bridge, new WorkingResourceService refuses.
    let replacement_workspace = workspace_host(reference, &root);
    let replaced_services = services_a
        .clone()
        .with_working_resource(replacement_workspace);
    let Err(issuer_err) = block_on(
        prepared_a
            .resume_session(
                RequestId::new("drift-issuer").unwrap(),
                binding_a.clone(),
                replaced_services,
            )
            .expect("valid request"),
    ) else {
        panic!("replaced workspace issuer must refuse");
    };
    assert_eq!(
        issuer_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_host_mismatch"
    );
    assert_eq!(probe.credential_acquisitions(), 0);

    // 4. Schema / complete definition drift with same tool name and snapshot revision.
    let selected = prepared_a.registered_tools().unwrap().selection();
    let recipe = selected.proxy_recipe().unwrap();
    let drifted_snapshot = Arc::new(snapshot_with_input(
        &host,
        recipe.executable().clone(),
        recipe.environment().clone(),
        schema_with_document("sha256:input", r#"{"type":"object","required":["extra"]}"#),
    ));
    let drifted_selection = RegisteredToolSelection::new(
        Arc::clone(&drifted_snapshot),
        [tool_id()],
        selected.transport(),
        selected.protocol_version().clone(),
    )
    .unwrap()
    .with_proxy_recipe(recipe.clone());
    let drifted_prep = RegisteredToolPreparation::new(
        drifted_snapshot,
        drifted_selection,
        fixture_admission(Arc::clone(&admission)),
        RegisteredToolLimits::ceiling(),
    );
    let prepared_drifted = prepare_claude_agent_sdk_session(
        preparation_with_deadline(
            host,
            Deadline::at(MonotonicInstant::from_ticks(OPEN_DEADLINE_TICKS)),
        )
        .with_session_profile(opt_in_profile())
        .with_registered_tools(drifted_prep, seed_a.local.clone())
        .unwrap(),
        SessionOptions::default(),
    )
    .unwrap();
    let Err(schema_err) = block_on(
        prepared_drifted
            .resume_session(
                RequestId::new("drift-schema").unwrap(),
                binding_a.clone(),
                services_a.clone(),
            )
            .expect("valid request"),
    ) else {
        panic!("schema drift must refuse");
    };
    assert_eq!(
        schema_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_definitions_mismatch"
    );
    assert_eq!(probe.credential_acquisitions(), 0);

    // 5. Root directory replacement drift (same canonical path, new inode).
    let moved = root.with_file_name("workspace-original");
    fs::rename(&root, &moved).unwrap();
    fs::create_dir(&root).unwrap();
    let Err(root_err) = block_on(
        prepared_a
            .resume_session(
                RequestId::new("drift-root").unwrap(),
                binding_a.clone(),
                services_a.clone(),
            )
            .expect("valid request"),
    ) else {
        panic!("replaced root directory must refuse");
    };
    assert_eq!(
        root_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_root_mismatch"
    );
    assert_eq!(probe.credential_acquisitions(), 0);
    assert!(probe.inputs().is_empty());

    // Restore original directory -> matching resume succeeds once, then replay refuses.
    fs::remove_dir(&root).unwrap();
    fs::rename(&moved, &root).unwrap();
    let ok_fixture = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
        .attesting_empty_owned_tree()
        .with_session_id("session-alpha");
    let ok_services = seed_a
        .services
        .clone()
        .with_process(Arc::new(ok_fixture.clone()))
        .with_credential(Arc::new(ok_fixture.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(ok_fixture.clone()));
    let resumed = block_on(
        prepared_a
            .resume_session(
                RequestId::new("drift-ok").unwrap(),
                binding_a,
                ok_services.clone(),
            )
            .expect("valid request"),
    )
    .expect("exact restored attachment resumes cleanly");
    assert_eq!(
        block_on(Box::new(resumed).close(cleanup_request(), ok_services)),
        CleanupOutcome::Clean
    );
    assert_eq!(seed_a.local.registered_tool_lease_count(), 0);
    assert_eq!(seed_a.local.operation_bridge_listener_count(), 0);
}

#[test]
fn opt_in_registered_resume_refuses_degraded_failed_cleanup_and_missing_persistence() {
    let scratch = ScratchDir::new("claude-opt-in-cleanup-and-missing");
    let root = scratch.path().join("workspace");
    fs::create_dir(&root).unwrap();
    let host = host_id("claude-agent-sdk.fixture.opt-in-cleanup");
    let reference = prepared_session(host.clone())
        .request()
        .working_resource()
        .unwrap()
        .clone();
    let workspace = workspace_host(reference, &root);
    let calls = Arc::new(AtomicUsize::new(0));
    let admission = Arc::new(ScriptedAdmissionPort::current());

    // 1. Degraded cleanup (RootOnly without OwnedTreeEmpty) issues no retirement.
    let (mut degraded_seed, degraded_prepared) = open_route_with_workspace(
        host.clone(),
        Arc::new(super::CountingDispatcher {
            calls: Arc::clone(&calls),
        }),
        Arc::clone(&admission),
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
            .with_session_id("session-degraded"),
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(Arc::clone(&workspace)),
    );
    start_registered_prompt(&mut degraded_seed, "deg-seed", "Seed degraded").decide(false);
    let degraded_binding = degraded_seed.session.resume_binding().unwrap().clone();
    let degraded_outcome = block_on(
        Box::new(degraded_seed.session).close(cleanup_request(), degraded_seed.services.clone()),
    );
    assert!(matches!(degraded_outcome, CleanupOutcome::Degraded(_)));
    let probe = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission);
    let degraded_services = degraded_seed
        .services
        .clone()
        .with_process(Arc::new(probe.clone()))
        .with_credential(Arc::new(probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(probe.clone()));
    let Err(deg_err) = block_on(
        degraded_prepared
            .resume_session(
                RequestId::new("resume-degraded").unwrap(),
                degraded_binding,
                degraded_services,
            )
            .expect("valid request"),
    ) else {
        panic!("degraded cleanup must not authorize registered resume");
    };
    assert_eq!(
        deg_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_retirement_missing"
    );
    assert_eq!(probe.credential_acquisitions(), 0);

    // 2. Failed cleanup (unobservable exit) issues no retirement.
    let (mut failed_seed, failed_prepared) = open_route_with_workspace(
        host.clone(),
        Arc::new(super::CountingDispatcher {
            calls: Arc::clone(&calls),
        }),
        Arc::clone(&admission),
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
            .attesting_empty_owned_tree()
            .without_observable_exit()
            .with_session_id("session-failed-close"),
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(Arc::clone(&workspace)),
    );
    start_registered_prompt(&mut failed_seed, "fail-seed", "Seed failed").decide(false);
    let failed_binding = failed_seed.session.resume_binding().unwrap().clone();
    let failed_outcome = block_on(
        Box::new(failed_seed.session).close(cleanup_request(), failed_seed.services.clone()),
    );
    assert!(matches!(failed_outcome, CleanupOutcome::Failed(_)));
    let failed_services = failed_seed
        .services
        .clone()
        .with_process(Arc::new(probe.clone()))
        .with_credential(Arc::new(probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(probe.clone()));
    let Err(fail_err) = block_on(
        failed_prepared
            .resume_session(
                RequestId::new("resume-failed").unwrap(),
                failed_binding,
                failed_services,
            )
            .expect("valid request"),
    ) else {
        panic!("failed cleanup must not authorize registered resume");
    };
    assert_eq!(
        fail_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_retirement_missing"
    );
    assert_eq!(probe.credential_acquisitions(), 0);

    // 3. Missing provider persistence state on successor fails closed with zero tool calls
    //    and consumes the retirement so it cannot be replayed.
    let (mut missing_seed, missing_prepared) = open_route_with_workspace(
        host,
        Arc::new(super::CountingDispatcher {
            calls: Arc::clone(&calls),
        }),
        admission,
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
            .attesting_empty_owned_tree()
            .with_session_id("session-missing-state"),
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(Arc::clone(&workspace)),
    );
    start_registered_prompt(&mut missing_seed, "ms-seed", "Seed missing").decide(false);
    let missing_binding = missing_seed.session.resume_binding().unwrap().clone();
    assert_eq!(
        block_on(
            Box::new(missing_seed.session).close(cleanup_request(), missing_seed.services.clone())
        ),
        CleanupOutcome::Clean
    );
    let missing_peer = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
        .attesting_empty_owned_tree()
        .with_missing_resume_state();
    let missing_services = missing_seed
        .services
        .clone()
        .with_process(Arc::new(missing_peer.clone()))
        .with_credential(Arc::new(missing_peer.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(missing_peer.clone()));
    let mut missing_session = block_on(
        missing_prepared
            .resume_session(
                RequestId::new("resume-missing").unwrap(),
                missing_binding.clone(),
                missing_services.clone(),
            )
            .expect("valid request"),
    )
    .expect("open succeeds before first-turn provider state check");
    let turn_req = TurnRequest::new(
        RuntimeTurnId::new("missing-turn").unwrap(),
        OperationContent::new("Follow-up on missing state").unwrap(),
    )
    .with_deadline(Deadline::at(MonotonicInstant::from_ticks(
        OPEN_DEADLINE_TICKS + 10_000_000_000,
    )));
    let Err(missing_err) = block_on(missing_session.start_turn(turn_req, missing_services.clone()))
    else {
        panic!("missing persisted state must fail closed on first turn");
    };
    assert_eq!(
        missing_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.resume_session_unknown"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        block_on(Box::new(missing_session).close(cleanup_request(), missing_services)),
        CleanupOutcome::Clean
    );
    assert_eq!(missing_seed.local.registered_tool_lease_count(), 0);
    assert_eq!(missing_seed.local.operation_bridge_listener_count(), 0);
    // Closing a session that failed first-turn confirmation must NOT mint a fresh retirement.
    let retry_services = missing_seed
        .services
        .clone()
        .with_process(Arc::new(probe.clone()))
        .with_credential(Arc::new(probe.clone()))
        .with_working_resource(Arc::clone(&workspace))
        .with_time(Arc::new(probe.clone()));
    let Err(retry_err) = block_on(
        missing_prepared
            .resume_session(
                RequestId::new("resume-missing-retry").unwrap(),
                missing_binding,
                retry_services,
            )
            .expect("valid request"),
    ) else {
        panic!("failed successor must not reissue retirement");
    };
    assert_eq!(
        retry_err.diagnostic().code(),
        "swallowtail.claude-agent.sdk.registered_resume_replayed"
    );
    assert_eq!(probe.credential_acquisitions(), 0);
}

#[test]
fn opt_in_registered_resume_atomically_prevents_concurrent_successors() {
    let scratch = ScratchDir::new("claude-opt-in-concurrent");
    let root = scratch.path().join("workspace");
    fs::create_dir(&root).unwrap();
    let host = host_id("claude-agent-sdk.fixture.opt-in-concurrent");
    let reference = prepared_session(host.clone())
        .request()
        .working_resource()
        .unwrap()
        .clone();
    let workspace = workspace_host(reference, &root);
    let calls = Arc::new(AtomicUsize::new(0));
    let admission = Arc::new(ScriptedAdmissionPort::current());
    let (mut seed, prepared) = open_route_with_workspace(
        host,
        Arc::new(super::CountingDispatcher { calls }),
        admission,
        SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
            .attesting_empty_owned_tree()
            .with_session_id("session-concurrent"),
        RegisteredToolLimits::ceiling(),
        opt_in_profile(),
        Some(Arc::clone(&workspace)),
    );
    start_registered_prompt(&mut seed, "conc-seed", "Seed concurrent").decide(false);
    let binding = seed.session.resume_binding().unwrap().clone();
    assert_eq!(
        block_on(Box::new(seed.session).close(cleanup_request(), seed.services.clone())),
        CleanupOutcome::Clean
    );

    let prepared = Arc::new(prepared);
    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for index in 0..2 {
        let prepared = Arc::clone(&prepared);
        let barrier = Arc::clone(&barrier);
        let base_services = seed.services.clone();
        let workspace = Arc::clone(&workspace);
        let binding = binding.clone();
        handles.push(std::thread::spawn(move || {
            let peer = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission)
                .attesting_empty_owned_tree()
                .with_session_id("session-concurrent");
            let services = base_services
                .with_process(Arc::new(peer.clone()))
                .with_credential(Arc::new(peer.clone()))
                .with_working_resource(workspace)
                .with_time(Arc::new(peer.clone()));
            let req_id = RequestId::new(format!("concurrent-{index}")).unwrap();
            barrier.wait();
            let result = block_on(
                prepared
                    .resume_session(req_id, binding, services.clone())
                    .expect("valid request"),
            );
            (result, peer, services)
        }));
    }

    let mut winners = Vec::new();
    let mut losers = Vec::new();
    for handle in handles {
        let (result, peer, services) = handle.join().expect("thread finished");
        match result {
            Ok(session) => winners.push((session, services)),
            Err(error) => losers.push((error, peer)),
        }
    }
    assert_eq!(winners.len(), 1, "exactly one concurrent successor may win");
    assert_eq!(
        losers.len(),
        1,
        "exactly one concurrent successor must lose"
    );
    let (loser_err, loser_peer) = &losers[0];
    assert!(
        matches!(
            loser_err.diagnostic().code(),
            "swallowtail.claude-agent.sdk.registered_resume_predecessor_active"
                | "swallowtail.claude-agent.sdk.registered_resume_replayed"
        ),
        "unexpected concurrent loser code: {}",
        loser_err.diagnostic().code()
    );
    assert_eq!(loser_peer.credential_acquisitions(), 0);
    assert!(loser_peer.inputs().is_empty());

    let (winner, winner_services) = winners.pop().unwrap();
    assert_eq!(
        block_on(Box::new(winner).close(cleanup_request(), winner_services)),
        CleanupOutcome::Clean
    );
    assert_eq!(seed.local.registered_tool_lease_count(), 0);
    assert_eq!(seed.local.operation_bridge_listener_count(), 0);
}

#[test]
fn opt_in_registered_resume_profile_requires_persistence_and_registered_tools() {
    let host = host_id("claude-agent-sdk.fixture.opt-in-profile");
    let executable = ExecutableRef::new("fixture.registered-tool.courier").unwrap();
    let environment = EnvironmentRef::new("fixture.registered-tool.environment").unwrap();
    let admission = Arc::new(ScriptedAdmissionPort::current());
    let local =
        LocalProcessHost::builder(LocalProcessLimits::default()).build_services(host.clone());
    let reg_prep = preparation_for(
        host.clone(),
        fixture_admission(admission),
        executable,
        environment,
    );

    // Without persistence -> refused at prepare.
    let Err(no_persist) = prepare_claude_agent_sdk_session(
        preparation_with_deadline(
            host.clone(),
            Deadline::at(MonotonicInstant::from_ticks(OPEN_DEADLINE_TICKS)),
        )
        .with_session_profile(
            ClaudeAgentSdkSessionProfile::read_only().with_same_host_registered_tool_resume(),
        )
        .with_registered_tools(reg_prep, local)
        .unwrap(),
        SessionOptions::default(),
    ) else {
        panic!("opt-in registered resume without persistence must fail prepare");
    };
    assert_eq!(
        no_persist.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.resume_persistence_disabled"
    );

    // Without registered tools -> refused at prepare.
    let Err(no_reg) = prepare_claude_agent_sdk_session(
        preparation_with_deadline(
            host,
            Deadline::at(MonotonicInstant::from_ticks(OPEN_DEADLINE_TICKS)),
        )
        .with_session_profile(opt_in_profile()),
        SessionOptions::default(),
    ) else {
        panic!("opt-in registered resume without registered tools must fail prepare");
    };
    assert_eq!(
        no_reg.diagnostic().safe().code(),
        "swallowtail.claude-agent.sdk.profile.registered_resume_unbound"
    );
}
