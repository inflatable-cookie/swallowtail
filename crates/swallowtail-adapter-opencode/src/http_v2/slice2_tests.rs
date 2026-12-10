#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod durable;
mod server;

use super::models::ModelRef;
use super::test_services::ThreadServices;
use super::turn::V2SessionConfig;
use super::{Attachment, ReadControl};
use crate::OPENCODE_BASELINE_VERSION;
use futures_executor::block_on;
use futures_util::{FutureExt, StreamExt};
use serde_json::{Value, json};
use server::{Gate, SessionRecord, V2ServerState, V2TestServer, v2_event};
use std::io::Write;
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use swallowtail_core::*;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::*;

const DIRECTORY: &str = "/fixture/workspace";

fn test_scope(name: &str) -> ScopeId {
    ScopeId::new(format!("opencode-v2.slice2.{name}")).expect("static scope")
}

fn test_request_id(name: &str) -> RequestId {
    RequestId::new(format!("opencode-v2-slice2-{name}")).expect("static request id")
}

fn test_model() -> ModelRef {
    serde_json::from_value(json!({
        "id": "fixture-model",
        "providerID": "fixture",
        "variant": "deep-review"
    }))
    .expect("fixture ModelRef parses")
}

struct TestEnv {
    driver: DriverDescriptor,
    instance: ConfiguredInstance,
    profile: AccessProfile,
    access_evidence: PreparedAccessEvidence,
    interactive: PreflightPlan,
    reconciliation: PreflightPlan,
    management: PreflightPlan,
    services: HostServices,
    resource: WorkingResourceRef,
}

impl TestEnv {
    fn new(endpoint: &str) -> Self {
        let id = ConfiguredInstanceId::new("opencode-v2-slice2").unwrap();
        let host_id = ExecutionHostId::new("opencode-v2-slice2-host").unwrap();
        let target = InstanceTargetRef::new("opencode-v2-slice2-target").unwrap();
        let resource = WorkingResourceRef::new("opencode-v2-slice2-resource").unwrap();
        let audience = EndpointAudience::new("opencode-v2-slice2-audience").unwrap();
        let credential = CredentialRef::new("opencode-v2-slice2-cred").unwrap();
        let access_id = AccessProfileId::new("opencode-v2-slice2-access").unwrap();
        let authority = SupportAuthority::IntegrationMaintainerSupported;
        let profile = AccessProfile::new(
            access_id.clone(),
            CredentialMechanism::ProviderSpecific(
                ExtensionNamespace::new("opencode/delegated-auth").unwrap(),
            ),
            EntitlementMetering::Unknown,
            audience.clone(),
            authority,
        )
        .with_credential_reference(credential.clone());
        let status = AccessStatus::new(
            access_id.clone(),
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            authority,
        );
        let access_evidence = PreparedAccessEvidence::caller_asserted(status.clone());
        let host = Arc::new(
            LocalProcessHost::builder(LocalProcessLimits::default())
                .approve_endpoint(
                    EndpointRef::from_instance_target(&target),
                    audience.clone(),
                    endpoint,
                )
                .approve_delegated_credential(credential, audience)
                .approve_working_resource(resource.clone(), DIRECTORY)
                .build(),
        );
        let thread = Arc::new(ThreadServices::new());
        let services = HostServices::new(host_id.clone())
            .with_network(host.clone())
            .with_credential(host.clone())
            .with_working_resource(host)
            .with_blocking_work(Arc::new(
                swallowtail_testkit::FakeBlockingWorkService::threaded(),
            ))
            .with_task(Arc::new(swallowtail_testkit::FakeTaskService::threaded()))
            .with_time(thread);

        let binding = crate::opencode_server_binding(OPENCODE_BASELINE_VERSION).unwrap();
        let claim = InterfaceCompatibilityClaim::new(
            InterfaceCompatibilityClaimId::new("opencode-v2-slice2").unwrap(),
            binding.axis().clone(),
            InterfaceVersionScheme::Semantic,
            InterfaceNewerVersionPosture::QualifiedOnly,
            [InterfaceVersionSegment::exact(
                binding.version().clone(),
                InterfaceBehaviorRevision::new("slice2").unwrap(),
                InterfaceSupportStatus::Maintained,
            )],
            [],
        )
        .unwrap();
        let driver = crate::opencode_http_descriptor().with_interface_compatibility(claim);
        let working = crate::prepared::working_resource_capability(ResourceAccess::Read);
        let policy = SessionAccessPolicy::ambient_harness(ResourceAccess::Read);

        let interactive_caps = [
            CapabilityRequirement::new(
                Capability::Interruption,
                [CapabilityConstraint::CancellationScope(
                    CancellationScope::ActiveTurn,
                )],
            ),
            CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
            working.clone(),
        ];
        let recon_caps = [
            CapabilityRequirement::new(
                Capability::ProviderSessionReconciliation,
                [
                    CapabilityConstraint::ReplayMaximumItems(64),
                    CapabilityConstraint::ReplayMaximumBytes(65536),
                ],
            ),
            CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
            working.clone(),
        ];
        let mgmt_caps = [
            CapabilityRequirement::new(Capability::ProviderSessionDelete, []),
            CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
            working,
        ];
        let capabilities = CapabilityProfile::new(
            interactive_caps
                .iter()
                .cloned()
                .chain(recon_caps.iter().cloned())
                .chain(mgmt_caps.iter().cloned()),
        );
        let instance = ConfiguredInstanceBuilder {
            id: id.clone(),
            revision: InstanceRevision::new("one").unwrap(),
            driver_id: driver.identity().id().clone(),
            execution_host_id: host_id.clone(),
            target_reference: target,
            ownership: InstanceOwnership::ExternalAttached,
            access_profile_id: access_id.clone(),
            support_authority: authority,
            protocol_facade_id: ProtocolFacadeId::new(crate::selection::HTTP_FACADE_ID).unwrap(),
            policy_id: InstancePolicyId::new("slice2").unwrap(),
            capabilities: capabilities.clone(),
        }
        .build()
        .with_interface_versions([binding.clone()])
        .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient);
        let route = ModelRoute::new(
            ModelRouteId::new("fixture-model-route").unwrap(),
            ModelRouteRevision::new("one").unwrap(),
            id,
            ModelId::new("fixture-model").unwrap(),
            capabilities,
        )
        .with_provider_id(ProviderId::new("fixture").unwrap());
        let context = PreflightContext::new(
            &driver,
            &instance,
            &profile,
            &status,
            services.available_kinds(),
        )
        .with_model_route(&route);
        let reqs = |shape, role| {
            OperationRequirements::new(
                ExecutionLayer::HarnessInteraction,
                shape,
                role,
                host_id.clone(),
                AccessRequirement::new(access_id.clone())
                    .with_support_authorities([authority])
                    .with_credential_states([CredentialState::Ready])
                    .with_entitlement_states([EntitlementState::Available])
                    .with_endpoint_authorizations([EndpointAuthorization::Allowed])
                    .with_runtime_readiness([RuntimeReadiness::Ready]),
            )
            .with_ownership_modes([InstanceOwnership::ExternalAttached])
            .with_host_services(driver.required_host_services(role))
            .with_interface_versions([binding.clone()])
            .with_harness_isolation(HarnessIsolation::AmbientHost)
            .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient)
        };
        let interactive = preflight(
            &context,
            &reqs(
                OperationShape::InteractiveSession,
                DriverRole::InteractiveSession,
            )
            .with_session_access_policy(policy.clone())
            .with_session_provider_state_policy(
                SessionProviderStatePolicy::DurableProviderSessionPreserved,
            )
            .with_capabilities(interactive_caps),
        )
        .unwrap();
        let reconciliation = preflight(
            &context,
            &reqs(
                OperationShape::ProviderSessionReconciliation,
                DriverRole::ProviderSessionReconciliation,
            )
            .with_session_access_policy(policy.clone())
            .with_session_provider_state_policy(
                SessionProviderStatePolicy::DurableProviderSessionPreserved,
            )
            .with_capabilities(recon_caps),
        )
        .unwrap();
        let management = preflight(
            &context,
            &reqs(
                OperationShape::ProviderSessionManagement,
                DriverRole::ProviderSessionManagement,
            )
            .with_capabilities(mgmt_caps),
        )
        .unwrap();

        Self {
            driver,
            instance,
            profile,
            access_evidence,
            interactive,
            reconciliation,
            management,
            services,
            resource,
        }
    }

    fn management_binding(&self, session_id: &str) -> ProviderSessionManagementBinding {
        ProviderSessionManagementBinding::from_bound_session(
            SessionRef::new(session_id).unwrap(),
            &self.driver,
            &self.instance,
            self.access_evidence.clone(),
            Some(self.resource.clone()),
            ProviderSessionBindingOrigin::Created,
        )
        .unwrap()
    }

    async fn probe(&self) -> Attachment {
        Attachment::probe(
            self.interactive.clone(),
            test_scope("probe"),
            &self.services,
            ReadControl::default(),
        )
        .await
        .expect("v2 probe succeeds")
    }

    fn session_config(
        &self,
        name: &str,
        image_attachments: bool,
        provider_callbacks: bool,
        active_turn_detachment: bool,
    ) -> V2SessionConfig {
        V2SessionConfig {
            request_id: test_request_id(name),
            runtime_session_id: RuntimeSessionId::new(format!("session-{name}")).unwrap(),
            plan: self.interactive.clone(),
            resource: self.resource.clone(),
            model: test_model(),
            image_attachments,
            provider_callbacks,
            active_turn_detachment,
            resume_binding: None,
            private_session_id: None,
            directory: DIRECTORY.to_owned(),
            deadline: None,
        }
    }
}

struct TempPng {
    _dir: swallowtail_testkit::ScratchDir,
    path: String,
}

impl TempPng {
    fn new(name: &str) -> Self {
        let dir = swallowtail_testkit::ScratchDir::new(&format!("swallowtail-v2-png-{name}"));
        let file_path = dir.path().join("fixture.png");
        let mut file = std::fs::File::create(&file_path).expect("temp png creates");
        // Minimal valid PNG header bytes.
        file.write_all(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")
            .expect("temp png writes");
        Self {
            _dir: dir,
            path: file_path.to_string_lossy().into_owned(),
        }
    }
}

#[derive(Default)]
struct AttachmentCounts {
    materializations: AtomicUsize,
    releases: AtomicUsize,
}

struct CountingCredential {
    inner: Arc<dyn CredentialService>,
    acquired: Arc<AtomicUsize>,
    released: Arc<AtomicUsize>,
}

impl CredentialService for CountingCredential {
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        let future = self.inner.acquire(scope, reference, audience);
        let acquired = self.acquired.clone();
        Box::pin(async move {
            let lease = future.await?;
            acquired.fetch_add(1, Ordering::SeqCst);
            Ok(lease)
        })
    }

    fn release(&self, lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        let future = self.inner.release(lease);
        let released = self.released.clone();
        Box::pin(async move {
            let outcome = future.await;
            if outcome == CleanupOutcome::Clean {
                released.fetch_add(1, Ordering::SeqCst);
            }
            outcome
        })
    }
}

#[test]
fn interactive_admission_refuses_before_session_effects_after_probe_cleanup() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState::default());
        let mut env = TestEnv::new(server.endpoint());
        let acquired = Arc::new(AtomicUsize::new(0));
        let released = Arc::new(AtomicUsize::new(0));
        env.services = env
            .services
            .clone()
            .with_credential(Arc::new(CountingCredential {
                inner: env.services.credential().unwrap().clone(),
                acquired: acquired.clone(),
                released: released.clone(),
            }));
        let deadline = Deadline::at(
            env.services
                .time()
                .unwrap()
                .now()
                .saturating_add_duration(Duration::from_secs(10)),
        );
        let prepared = crate::prepare_opencode_attached(
            crate::OpenCodePreparationInput::new(
                env.instance.id().clone(),
                env.instance.revision().clone(),
                env.interactive.execution_host_id().clone(),
                env.instance.target_reference().clone(),
                env.profile.clone(),
                env.access_evidence.clone(),
            ),
            crate::OpenCodePreparationProbe::new(
                test_scope("admission-probe"),
                deadline,
                DiscoveryCancellation::new(),
            ),
            env.services.clone(),
        )
        .await
        .expect("shared preparation succeeds");
        assert_eq!(acquired.load(Ordering::SeqCst), 1);
        assert_eq!(released.load(Ordering::SeqCst), 1);
        let before = server.requests();
        let plan = env.interactive.clone();
        let binding = SessionResumeBinding::new(
            &plan,
            SessionRef::new("ses_existing").unwrap(),
            env.resource.clone(),
            SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
        );
        let open = OpenSessionRequest::from_plan(
            &plan,
            test_request_id("refuse-open"),
            env.resource.clone(),
            None,
        )
        .unwrap();
        let load = LoadSessionRequest::from_plan(
            &plan,
            test_request_id("refuse-load"),
            binding.clone(),
            env.resource.clone(),
            None,
        )
        .unwrap();
        let resume = ResumeSessionRequest::from_plan(
            &plan,
            test_request_id("refuse-resume"),
            binding,
            env.resource.clone(),
            None,
        )
        .unwrap();
        let driver = prepared.low_level_driver();
        let open_error = match driver
            .open_session(plan.clone(), open, env.services.clone())
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("open must refuse"),
        };
        let load_error = match driver
            .load_session(plan.clone(), load, env.services.clone())
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("load must refuse"),
        };
        let resume_error = match driver
            .resume_session(plan, resume, env.services.clone())
            .await
        {
            Err(error) => error,
            Ok(_) => panic!("resume must refuse"),
        };
        for error in [open_error, load_error, resume_error] {
            assert_eq!(
                error.diagnostic().code(),
                "swallowtail.opencode.unsupported"
            );
            assert!(
                error
                    .diagnostic()
                    .message()
                    .contains("provider-managed recovery")
            );
        }
        assert_eq!(
            server.requests(),
            before,
            "refusal must not send session or prompt requests"
        );
        assert_eq!(acquired.load(Ordering::SeqCst), 1);
        assert_eq!(released.load(Ordering::SeqCst), 1);
        server.shutdown();
    });
}

struct FixtureAttachment {
    path: String,
    counts: Arc<AttachmentCounts>,
}

impl AttachmentService for FixtureAttachment {
    fn materialize_file(
        &self,
        scope: ScopeId,
        descriptor: AttachmentDescriptor,
    ) -> BoxFuture<'static, Result<AttachmentFileLease, RuntimeFailure>> {
        self.counts.materializations.fetch_add(1, Ordering::SeqCst);
        let path = self.path.clone();
        let reference = descriptor.reference().clone();
        Box::pin(async move {
            Ok(AttachmentFileLease::operation_scoped(
                scope,
                reference,
                MaterializedFileRef::new(path).unwrap(),
            ))
        })
    }

    fn release_file(&self, _lease: AttachmentFileLease) -> BoxFuture<'static, CleanupOutcome> {
        self.counts.releases.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { CleanupOutcome::Clean })
    }
}

fn turn_request(id: &str, text: &str) -> TurnRequest {
    TurnRequest::new(
        RuntimeTurnId::new(id).unwrap(),
        OperationContent::new(text).unwrap(),
    )
}

fn close_session_req() -> SessionCleanupRequest {
    SessionCleanupRequest::new(Deadline::at(MonotonicInstant::from_ticks(
        1_000_000_000_000,
    )))
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for condition");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn v2_interactive_turn_settlement_streams_deltas_tools_and_exact_per_step_usage() {
    block_on(async {
        let mut initial = V2ServerState::default();
        let sid = "ses_created";
        initial.prompt_events.push_back(vec![
            // Foreign session event must be ignored.
            v2_event(
                "session.text.ended",
                json!({"sessionID":"ses_other","assistantMessageID":"msg_other","ordinal":0,"text":"FOREIGN"}),
            ),
            // Stray event before our inbox item is delivered must be ignored.
            v2_event(
                "session.text.ended",
                json!({"sessionID":sid,"assistantMessageID":"msg_prev","ordinal":0,"text":"STRAY"}),
            ),
            v2_event(
                "session.execution.succeeded",
                json!({"sessionID":sid}),
            ),
            // Our turn's inbox delivery opens our execution window.
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_turn_1"}),
            ),
            v2_event("session.execution.started", json!({"sessionID":sid})),
            v2_event(
                "session.reasoning.delta",
                json!({"sessionID":sid,"assistantMessageID":"msg_a1","ordinal":0,"delta":"Thinking..."}),
            ),
            v2_event(
                "session.tool.input.started",
                json!({"sessionID":sid,"assistantMessageID":"msg_a1","id":"call_1","name":"read"}),
            ),
            v2_event(
                "session.tool.called",
                json!({"sessionID":sid,"assistantMessageID":"msg_a1","id":"call_1","input":{},"executed":true}),
            ),
            v2_event(
                "session.tool.success",
                json!({"sessionID":sid,"assistantMessageID":"msg_a1","id":"call_1","content":[{"type":"text","text":"ok"}],"executed":true}),
            ),
            // Declared server-wide events (object and non-object `data`) must be ignored, not abort the turn.
            v2_event(
                "filesystem.changed",
                json!({"event":"change","file":"/fixture/workspace/lib.rs"}),
            ),
            v2_event("model.updated", json!(true)),
            v2_event("rpc.ping", json!({})),
            v2_event(
                "session.step.ended",
                json!({
                    "sessionID":sid,"assistantMessageID":"msg_a1","finish":"tool-calls","cost":0.01,
                    "tokens":{"input":10,"output":5,"reasoning":2,"cache":{"read":1,"write":0}}
                }),
            ),
            // Inflated session-cumulative usage must NEVER contaminate turn usage!
            v2_event(
                "session.usage.updated",
                json!({
                    "sessionID":sid,"cost":9.99,
                    "tokens":{"input":99999,"output":88888,"reasoning":77777,"cache":{"read":66666,"write":55555}}
                }),
            ),
            v2_event(
                "session.text.delta",
                json!({"sessionID":sid,"assistantMessageID":"msg_a2","ordinal":0,"delta":"Hello "}),
            ),
            v2_event(
                "session.text.ended",
                json!({"sessionID":sid,"assistantMessageID":"msg_a2","ordinal":0,"text":"Hello world"}),
            ),
            v2_event(
                "session.step.ended",
                json!({
                    "sessionID":sid,"assistantMessageID":"msg_a2","finish":"stop","cost":0.02,
                    "tokens":{"input":20,"output":15,"reasoning":3,"cache":{"read":4,"write":2}}
                }),
            ),
            v2_event("session.execution.succeeded", json!({"sessionID":sid})),
        ]);

        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("t1", false, false, false),
                env.services.clone(),
            )
            .await
            .expect("session opens");

        let mut turn = session
            .start_turn(turn_request("turn_1", "Say hello"), env.services.clone())
            .await
            .expect("turn starts");
        assert_eq!(
            turn.provider_turn_ref().map(TurnRef::as_provider_value),
            Some("msg_turn_1")
        );

        let mut events = turn.take_events().unwrap();
        let terminal = turn.take_terminal_outcome().unwrap();
        let mut observed = Vec::new();
        while let Some(item) = events.next().await {
            observed.push(item.expect("valid runtime event"));
        }
        let outcome = terminal.await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(outcome.cleanup(), &CleanupOutcome::Clean);
        assert_eq!(
            outcome.output().map(OperationContent::as_str),
            Some("Hello world")
        );

        let usage = observed
            .iter()
            .find_map(|event| match event.kind() {
                RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(usage)) => {
                    Some(*usage)
                }
                _ => None,
            })
            .expect("turn usage emitted");
        assert_eq!(usage.input_tokens(), Some(30));
        assert_eq!(usage.output_tokens(), Some(20));
        assert_eq!(usage.reasoning_tokens(), Some(5));
        assert_eq!(usage.cache_read_input_tokens(), Some(5));
        assert_eq!(usage.cache_write_input_tokens(), Some(2));
        assert!(
            observed
                .iter()
                .any(|event| matches!(event.kind(), RuntimeEventKind::OutputDelta))
        );
        assert!(
            observed
                .iter()
                .any(|event| matches!(event.kind(), RuntimeEventKind::ReasoningProgress))
        );
        assert!(
            observed
                .iter()
                .any(|event| matches!(event.kind(), RuntimeEventKind::Activity(_)))
        );

        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        assert_eq!(
            Box::new(session)
                .close(close_session_req(), env.services.clone())
                .await,
            CleanupOutcome::Clean
        );
        server.shutdown();
    });
}

#[test]
fn semantic_event_overflow_terminates_as_runtime_failed_with_joined_cleanup() {
    block_on(async {
        let sid = "ses_created";
        let mut events_batch = vec![v2_event(
            "session.inbox.delivered",
            json!({"sessionID":sid,"inboxID":"msg_turn_overflow"}),
        )];
        // EVENT_CAPACITY = 256: Started (1) + AssistantMessage Activity(Started) (1)
        // + 254 OutputDelta (254) = 256; the 255th delta overflows.
        for index in 0..256 {
            events_batch.push(v2_event(
                "session.text.delta",
                json!({
                    "sessionID": sid,
                    "assistantMessageID": "msg_asst_1",
                    "ordinal": 0,
                    "delta": format!("d{index}"),
                }),
            ));
        }
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(events_batch);

        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("t-overflow", false, false, false),
                env.services.clone(),
            )
            .await
            .expect("session opens");
        let mut turn = session
            .start_turn(
                turn_request("turn_overflow", "overflow"),
                env.services.clone(),
            )
            .await
            .expect("turn starts");
        let events = turn.take_events().expect("event stream is available");
        let terminal = turn
            .take_terminal_outcome()
            .expect("terminal outcome is available");
        let close_services = env.services.clone();
        let observed = swallowtail_testkit::assert_semantic_event_overflow_conformance(
            events,
            terminal,
            Box::pin(async move {
                let turn_cleanup = turn.close().await;
                let session_cleanup = Box::new(session)
                    .close(close_session_req(), close_services)
                    .await;
                turn_cleanup.merge(session_cleanup)
            }),
            256,
        )
        .await;
        assert_eq!(observed.close_cleanup(), &CleanupOutcome::Clean);
        server.shutdown();
    });
}

#[test]
fn v2_turn_fails_closed_when_step_usage_is_missing_or_duplicated() {
    block_on(async {
        let sid = "ses_created";
        // Case 1: Only session.usage.updated, no per-step usage -> fails closed!
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_missing_usage"}),
            ),
            v2_event(
                "session.usage.updated",
                json!({"sessionID":sid,"cost":1.0,"tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":0,"write":0}}}),
            ),
            v2_event("session.execution.succeeded", json!({"sessionID":sid})),
        ]);
        // Case 2: Duplicate assistantMessageID in step.ended -> fails closed!
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_dup_usage"}),
            ),
            v2_event(
                "session.step.ended",
                json!({"sessionID":sid,"assistantMessageID":"msg_dup","finish":"stop","cost":0.01,"tokens":{"input":1,"output":1,"reasoning":0,"cache":{"read":0,"write":0}}}),
            ),
            v2_event(
                "session.step.ended",
                json!({"sessionID":sid,"assistantMessageID":"msg_dup","finish":"stop","cost":0.01,"tokens":{"input":1,"output":1,"reasoning":0,"cache":{"read":0,"write":0}}}),
            ),
        ]);

        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("usage", false, false, false),
                env.services.clone(),
            )
            .await
            .unwrap();

        let mut turn1 = session
            .start_turn(turn_request("missing_usage", "hi"), env.services.clone())
            .await
            .unwrap();
        let outcome1 = turn1.take_terminal_outcome().unwrap().await;
        match outcome1.status() {
            TerminalStatus::RuntimeFailed(diag) => {
                assert_eq!(diag.code(), "swallowtail.opencode.v2.usage_missing");
            }
            other => panic!("expected usage_missing, got {other:?}"),
        }
        let _ = turn1.close().await;

        let mut turn2 = session
            .start_turn(turn_request("dup_usage", "hi"), env.services.clone())
            .await
            .unwrap();
        let outcome2 = turn2.take_terminal_outcome().unwrap().await;
        match outcome2.status() {
            TerminalStatus::RuntimeFailed(diag) => {
                assert_eq!(diag.code(), "swallowtail.opencode.v2.usage_duplicate");
            }
            other => panic!("expected usage_duplicate, got {other:?}"),
        }
        let _ = turn2.close().await;
        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_png_attachment_is_encoded_validated_and_released() {
    block_on(async {
        let png = TempPng::new("attach");
        let counts = Arc::new(AttachmentCounts::default());
        let sid = "ses_created";
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_png_turn"}),
            ),
            v2_event(
                "session.text.ended",
                json!({"sessionID":sid,"assistantMessageID":"msg_a1","ordinal":0,"text":"Saw PNG"}),
            ),
            v2_event(
                "session.step.ended",
                json!({"sessionID":sid,"assistantMessageID":"msg_a1","finish":"stop","cost":0.01,"tokens":{"input":5,"output":5,"reasoning":0,"cache":{"read":0,"write":0}}}),
            ),
            v2_event("session.execution.succeeded", json!({"sessionID":sid})),
        ]);

        let mut server = V2TestServer::start(initial);
        let mut env = TestEnv::new(server.endpoint());
        env.services = env.services.with_attachment(Arc::new(FixtureAttachment {
            path: png.path.clone(),
            counts: Arc::clone(&counts),
        }));
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("png", true, false, false),
                env.services.clone(),
            )
            .await
            .unwrap();

        // Non-PNG attachment must be rejected before materialization.
        let bad_req =
            turn_request("bad_attach", "look").with_attachments([AttachmentDescriptor::new(
                AttachmentRef::new("bad-ref").unwrap(),
                "image/jpeg",
                AttachmentRole::Input,
            )
            .unwrap()]);
        assert!(
            session
                .start_turn(bad_req, env.services.clone())
                .await
                .is_err()
        );
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 0);

        // Approved PNG attachment succeeds and releases lease on close.
        let good_req = turn_request("png_turn", "inspect image").with_attachments([
            AttachmentDescriptor::new(
                AttachmentRef::new("png-ref").unwrap(),
                "image/png",
                AttachmentRole::Input,
            )
            .unwrap(),
        ]);
        let mut turn = session
            .start_turn(good_req, env.services.clone())
            .await
            .unwrap();
        let outcome = turn.take_terminal_outcome().unwrap().await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        assert_eq!(counts.materializations.load(Ordering::SeqCst), 1);
        assert_eq!(counts.releases.load(Ordering::SeqCst), 1);

        let prompt_body = server
            .requests()
            .into_iter()
            .find(|(route, _)| route == "POST /api/session/ses_created/prompt")
            .map(|(_, body)| serde_json::from_str::<Value>(&body).unwrap())
            .expect("prompt request recorded");
        assert!(
            prompt_body["files"][0]["uri"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert_eq!(prompt_body["files"][0]["source"]["type"], "inline");
        assert_eq!(prompt_body["files"][0]["name"], "approved-image.png");

        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_permission_and_form_callbacks_enforce_one_shot_ordered_answers_and_expiry() {
    async fn within<T>(phase: &str, future: impl Future<Output = T>) -> T {
        let clock = ThreadServices::new();
        let deadline = clock.deadline_after(Duration::from_secs(15));
        let timer = clock.wait_until(deadline);
        futures_util::pin_mut!(future);
        match futures_util::future::select(future, timer).await {
            futures_util::future::Either::Left((result, _)) => result,
            futures_util::future::Either::Right(_) => panic!("timed out waiting for {phase}"),
        }
    }

    block_on(async {
        let sid = "ses_created";
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_cb_turn"}),
            ),
            v2_event(
                "permission.asked",
                json!({"id":"per_1","sessionID":sid,"action":"bash","resources":["ls"]}),
            ),
        ]);
        // After per_1 reply -> ask per_2 (consumer will reject with Failure)
        initial.reply_events.push_back(vec![v2_event(
            "permission.asked",
            json!({"id":"per_2","sessionID":sid,"action":"write","resources":["/tmp/x"]}),
        )]);
        // After per_2 reply -> ask frm_1 (ordered 2-field form)
        initial.reply_events.push_back(vec![v2_event(
            "form.created",
            json!({
                "form": {
                    "id": "frm_1",
                    "sessionID": sid,
                    "title": "Confirm choices",
                    "fields": [
                        {
                            "key": "env",
                            "type": "string",
                            "title": "Environment",
                            "description": "Pick one target",
                            "options": [
                                {"value": "staging", "label": "Staging"},
                                {"value": "prod", "label": "Production"}
                            ]
                        },
                        {
                            "key": "checks",
                            "type": "multiselect",
                            "title": "Checks",
                            "description": "Pick checks",
                            "options": [
                                {"value": "unit", "label": "Unit"},
                                {"value": "lint", "label": "Lint"}
                            ]
                        }
                    ]
                }
            }),
        )]);
        // After frm_1 reply -> ask frm_2 (consumer will reject via Failure -> DELETE)
        initial.reply_events.push_back(vec![v2_event(
            "form.created",
            json!({
                "form": {
                    "id": "frm_2",
                    "sessionID": sid,
                    "title": "Optional confirm",
                    "fields": [
                        {"key": "note", "type": "string", "title": "Note"}
                    ]
                }
            }),
        )]);
        // After frm_2 cancel -> ask frm_3. Cancel it after the consumer receives it.
        initial.reply_events.push_back(vec![v2_event(
            "form.created",
            json!({
                "form": {
                    "id": "frm_3",
                    "sessionID": sid,
                    "title": "Expired form",
                    "fields": [
                        {"key": "expired", "type": "string", "title": "Expired"}
                    ]
                }
            }),
        )]);

        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = within("probe", env.probe()).await;
        let mut session = within(
            "open session",
            attachment.open_session(
                env.session_config("cb", false, true, false),
                env.services.clone(),
            ),
        )
        .await
        .unwrap();

        let mut turn = within(
            "start turn",
            session.start_turn(
                turn_request("cb_turn", "run callbacks"),
                env.services.clone(),
            ),
        )
        .await
        .unwrap();
        let mut events = turn.take_events().unwrap();
        let mut exchange = turn.take_callbacks().expect("callback exchange present");
        let mut requests = exchange.take_requests().unwrap();
        let responder = exchange.responder();
        let terminal = turn.take_terminal_outcome().unwrap();

        // 1. Permission per_1: "always" must be refused locally; "once" succeeds.
        let req1 = within("permission per_1 request", requests.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            req1.provider_request_ref(),
            Some(&ProviderRequestRef::new("per_1").unwrap())
        );
        let bad_always = CallbackResponse::new(
            req1.callback_id().clone(),
            req1.turn_id().unwrap().clone(),
            CallbackResult::Success(CallbackPayload::new(br#"{"reply":"always"}"#, 1024).unwrap()),
        );
        assert!(
            within("reject always response", responder.respond(bad_always))
                .await
                .is_err()
        );

        let ok_once = CallbackResponse::new(
            req1.callback_id().clone(),
            req1.turn_id().unwrap().clone(),
            CallbackResult::Success(CallbackPayload::new(br#"{"reply":"once"}"#, 1024).unwrap()),
        );
        within("per_1 response", responder.respond(ok_once))
            .await
            .unwrap();

        // 2. Permission per_2: Failure maps to deny-first reject.
        let req2 = within("permission per_2 request", requests.next())
            .await
            .unwrap()
            .unwrap();
        let deny = CallbackResponse::new(
            req2.callback_id().clone(),
            req2.turn_id().unwrap().clone(),
            CallbackResult::Failure {
                kind: CallbackFailureKind::ConsumerFailed,
                detail: None,
            },
        );
        within("per_2 response", responder.respond(deny))
            .await
            .unwrap();

        // 3. Form frm_1: ordered correlation across single-choice and multiselect.
        let req3 = within("form frm_1 request", requests.next())
            .await
            .unwrap()
            .unwrap();
        let user_input = match req3.kind() {
            CallbackRequestKind::HarnessUserInput(user_input) => user_input,
            other => panic!("expected HarnessUserInput, got {other:?}"),
        };
        assert_eq!(user_input.questions().len(), 2);
        let q0 = user_input.questions().next().unwrap().id().clone();
        let q1 = user_input.questions().nth(1).unwrap().id().clone();
        let form_answer = HarnessUserInputResponse::new(
            vec![
                HarnessUserInputAnswer::selected(
                    q0,
                    vec![HarnessQuestionOptionId::new("staging").unwrap()],
                    None,
                ),
                HarnessUserInputAnswer::selected(
                    q1,
                    vec![
                        HarnessQuestionOptionId::new("unit").unwrap(),
                        HarnessQuestionOptionId::new("lint").unwrap(),
                    ],
                    None,
                ),
            ],
            32,
            64 * 1024,
        )
        .unwrap();
        within(
            "frm_1 response",
            responder.respond(CallbackResponse::new(
                req3.callback_id().clone(),
                req3.turn_id().unwrap().clone(),
                CallbackResult::UserInput(form_answer),
            )),
        )
        .await
        .unwrap();

        // 4. Form frm_2: Failure maps to DELETE /api/session/{id}/form/frm_2.
        let req4 = within("form frm_2 request", requests.next())
            .await
            .unwrap()
            .unwrap();
        within(
            "frm_2 response",
            responder.respond(CallbackResponse::new(
                req4.callback_id().clone(),
                req4.turn_id().unwrap().clone(),
                CallbackResult::Failure {
                    kind: CallbackFailureKind::ConsumerFailed,
                    detail: None,
                },
            )),
        )
        .await
        .unwrap();

        // 5. Take frm_3 before the provider cancels it. Otherwise the hub can
        //    remove the queued request before the consumer sees it; that
        //    same-batch case is pinned deterministically by
        //    v2_form_created_and_cancelled_in_one_batch_never_reaches_the_consumer.
        let req5 = within("form frm_3 request", requests.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            req5.provider_request_ref(),
            Some(&ProviderRequestRef::new("frm_3").unwrap())
        );
        server.push_event(v2_event(
            "form.cancelled",
            json!({"id":"frm_3","sessionID":sid}),
        ));
        // The subsequent text delta confirms the pump processed the cancellation.
        server.push_event(v2_event(
            "session.text.delta",
            json!({"sessionID":sid,"assistantMessageID":"msg_cb_a1","ordinal":0,"delta":"after-cancel"}),
        ));
        within("output after frm_3 cancellation", async {
            loop {
                let ev = events.next().await.unwrap().unwrap();
                if matches!(ev.kind(), RuntimeEventKind::OutputDelta) {
                    break;
                }
            }
        })
        .await;
        let expired_user_input = match req5.kind() {
            CallbackRequestKind::HarnessUserInput(user_input) => user_input,
            other => panic!("expected HarnessUserInput for frm_3, got {other:?}"),
        };
        let expired_q = expired_user_input.questions().next().unwrap().id().clone();
        let expired_answer = HarnessUserInputResponse::new(
            vec![HarnessUserInputAnswer::selected(
                expired_q,
                Vec::new(),
                Some(OperationContent::new("late answer").unwrap()),
            )],
            32,
            64 * 1024,
        )
        .unwrap();
        let expired_err = within(
            "expired frm_3 response",
            responder.respond(CallbackResponse::new(
                req5.callback_id().clone(),
                req5.turn_id().unwrap().clone(),
                CallbackResult::UserInput(expired_answer),
            )),
        )
        .await
        .expect_err("reply to out-of-band cancelled form must fail cleanly");
        assert_eq!(
            expired_err.diagnostic().code(),
            "swallowtail.opencode.v2.callback_unknown_or_duplicate"
        );

        server.push_event(v2_event(
            "session.step.ended",
            json!({"sessionID":sid,"assistantMessageID":"msg_cb_a1","finish":"stop","cost":0.01,"tokens":{"input":8,"output":4,"reasoning":0,"cache":{"read":0,"write":0}}}),
        ));
        server.push_event(v2_event(
            "session.execution.succeeded",
            json!({"sessionID":sid}),
        ));
        let outcome = within("terminal outcome", terminal).await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(
            within("close turn", turn.close()).await,
            CleanupOutcome::Clean
        );

        let recorded = server.requests();
        assert!(recorded.iter().any(|(r, b)| {
            r == "POST /api/session/ses_created/permission/per_1/reply"
                && serde_json::from_str::<Value>(b).unwrap()["decision"] == "once"
        }));
        assert!(recorded.iter().any(|(r, b)| {
            r == "POST /api/session/ses_created/permission/per_2/reply"
                && serde_json::from_str::<Value>(b).unwrap()["decision"] == "reject"
        }));
        assert!(recorded.iter().any(|(r, b)| {
            r == "POST /api/session/ses_created/form/frm_1/reply"
                && serde_json::from_str::<Value>(b).unwrap()
                    == json!({"answer":{"env":"staging","checks":["unit","lint"]}})
        }));
        assert!(
            recorded
                .iter()
                .any(|(r, _)| r == "DELETE /api/session/ses_created/form/frm_2")
        );
        assert!(
            !recorded
                .iter()
                .any(|(r, _)| r.contains("/form/frm_3/reply"))
        );

        let _ = within(
            "close session",
            Box::new(session).close(close_session_req(), env.services.clone()),
        )
        .await;
        server.shutdown();
    });
}

/// Deterministic same-batch case for swallowtail#396: the provider creates
/// and cancels a form back to back, before the consumer can take the queued
/// callback request. Dropping the queued request is the intended semantics
/// (see `V2CallbackHub::expire_provider_request`): the consumer never sees a
/// request it cannot answer, and a late answer under the id announced on the
/// events stream fails cleanly without reaching the provider. The text
/// delta after the cancellation is the barrier that proves the pump has
/// processed the whole batch, so no assertion here depends on scheduling.
#[test]
fn v2_form_created_and_cancelled_in_one_batch_never_reaches_the_consumer() {
    block_on(async {
        let sid = "ses_created";
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_same_batch_turn"}),
            ),
            v2_event(
                "form.created",
                json!({
                    "form": {
                        "id": "frm_same_batch",
                        "sessionID": sid,
                        "title": "Same-batch form",
                        "fields": [
                            {"key": "note", "type": "string", "title": "Note"}
                        ]
                    }
                }),
            ),
            v2_event(
                "form.cancelled",
                json!({"id":"frm_same_batch","sessionID":sid}),
            ),
            v2_event(
                "session.text.delta",
                json!({"sessionID":sid,"assistantMessageID":"msg_same_a1","ordinal":0,"delta":"after-cancel"}),
            ),
        ]);

        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("same_batch", false, true, false),
                env.services.clone(),
            )
            .await
            .unwrap();

        let mut turn = session
            .start_turn(
                turn_request("same_batch_turn", "same batch"),
                env.services.clone(),
            )
            .await
            .unwrap();
        let mut events = turn.take_events().unwrap();
        let mut exchange = turn.take_callbacks().expect("callback exchange present");
        let mut requests = exchange.take_requests().unwrap();
        let responder = exchange.responder();
        let terminal = turn.take_terminal_outcome().unwrap();

        // The delta is handled after the cancellation, so receiving it
        // proves the pump processed both form events in order.
        let mut callback_requested = Vec::new();
        loop {
            let ev = events.next().await.unwrap().unwrap();
            if let RuntimeEventKind::CallbackRequested(callback_id) = ev.kind() {
                callback_requested.push(callback_id.clone());
            }
            if matches!(ev.kind(), RuntimeEventKind::OutputDelta) {
                break;
            }
        }
        assert_eq!(callback_requested.len(), 1);

        let waker = futures_util::task::noop_waker();
        let mut context = std::task::Context::from_waker(&waker);
        assert!(
            requests.poll_next_unpin(&mut context).is_pending(),
            "a form cancelled in the same batch must not reach the consumer"
        );

        let late_error = responder
            .respond(CallbackResponse::new(
                callback_requested[0].clone(),
                RuntimeTurnId::new("same_batch_turn").unwrap(),
                CallbackResult::Failure {
                    kind: CallbackFailureKind::ConsumerFailed,
                    detail: None,
                },
            ))
            .await
            .expect_err("late answer to a same-batch cancelled form must fail cleanly");
        assert_eq!(
            late_error.diagnostic().code(),
            "swallowtail.opencode.v2.callback_unknown_or_duplicate"
        );

        server.push_event(v2_event(
            "session.step.ended",
            json!({"sessionID":sid,"assistantMessageID":"msg_same_a1","finish":"stop","cost":0.01,"tokens":{"input":8,"output":4,"reasoning":0,"cache":{"read":0,"write":0}}}),
        ));
        server.push_event(v2_event(
            "session.execution.succeeded",
            json!({"sessionID":sid}),
        ));
        let outcome = terminal.await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        assert!(
            !server
                .requests()
                .iter()
                .any(|(route, _)| route.contains("/form/frm_same_batch/reply")),
            "no reply for the cancelled form may reach the provider"
        );

        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_callback_race_fixes_join_in_flight_worker_on_completion_and_cancel_separately() {
    // 1. Normal completion waits grace window for in-flight callback worker to finish cleanly.
    block_on(async {
        let gate = Gate::default();
        let sid = "ses_created";
        let mut initial = V2ServerState {
            callback_gate: Some(gate.clone()),
            ..Default::default()
        };
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_grace_turn"}),
            ),
            v2_event(
                "permission.asked",
                json!({"id":"per_grace","sessionID":sid,"action":"bash","resources":["pwd"]}),
            ),
        ]);
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("grace", false, true, false),
                env.services.clone(),
            )
            .await
            .unwrap();
        let mut turn = session
            .start_turn(
                turn_request("grace_turn", "race grace"),
                env.services.clone(),
            )
            .await
            .unwrap();
        let mut callbacks = turn.take_callbacks().unwrap();
        let mut requests = callbacks.take_requests().unwrap();
        let responder = callbacks.responder();
        let terminal = turn.take_terminal_outcome().unwrap();

        let req = requests.next().await.unwrap().unwrap();
        let reply = CallbackResponse::new(
            req.callback_id().clone(),
            req.turn_id().unwrap().clone(),
            CallbackResult::Success(CallbackPayload::new(br#"{"reply":"once"}"#, 1024).unwrap()),
        );
        let reply_thread = thread::spawn(move || block_on(responder.respond(reply)));
        gate.wait_until_entered();

        // While the permission reply is in flight, the turn settles on SSE.
        server.push_event(v2_event(
            "session.step.ended",
            json!({"sessionID":sid,"assistantMessageID":"msg_g1","finish":"stop","cost":0.01,"tokens":{"input":2,"output":2,"reasoning":0,"cache":{"read":0,"write":0}}}),
        ));
        server.push_event(v2_event(
            "session.execution.succeeded",
            json!({"sessionID":sid}),
        ));

        // Release the gated HTTP 204 reply shortly after; grace window joins it cleanly.
        let gate_release = gate.clone();
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            gate_release.release();
        });
        let outcome = terminal.await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(outcome.cleanup(), &CleanupOutcome::Clean);
        reply_thread
            .join()
            .unwrap()
            .expect("racing reply succeeded");
        releaser.join().unwrap();
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });

    // 2. Cancellation sets separate callback cancel flag and joins in-flight worker.
    block_on(async {
        let gate = Gate::default();
        let sid = "ses_created";
        let mut initial = V2ServerState {
            callback_gate: Some(gate.clone()),
            ..Default::default()
        };
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_cancel_cb"}),
            ),
            v2_event(
                "permission.asked",
                json!({"id":"per_cancel","sessionID":sid,"action":"bash","resources":["rm"]}),
            ),
        ]);
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("cancel_cb", false, true, false),
                env.services.clone(),
            )
            .await
            .unwrap();
        let mut turn = session
            .start_turn(
                turn_request("cancel_cb", "cancel during cb"),
                env.services.clone(),
            )
            .await
            .unwrap();
        let mut callbacks = turn.take_callbacks().unwrap();
        let mut requests = callbacks.take_requests().unwrap();
        let responder = callbacks.responder();
        let terminal = turn.take_terminal_outcome().unwrap();

        let req = requests.next().await.unwrap().unwrap();
        let reply = CallbackResponse::new(
            req.callback_id().clone(),
            req.turn_id().unwrap().clone(),
            CallbackResult::Success(CallbackPayload::new(br#"{"reply":"once"}"#, 1024).unwrap()),
        );
        let reply_thread = thread::spawn(move || block_on(responder.respond(reply)));
        gate.wait_until_entered();

        // Cancel turn while callback worker is blocked; separate callback flag cancels it.
        assert_eq!(
            turn.cancellation().request().await.unwrap(),
            CancellationAcknowledgement::Requested
        );
        let outcome = terminal.await;
        assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
        assert_eq!(outcome.cleanup(), &CleanupOutcome::Clean);
        gate.release();
        let _ = reply_thread.join().unwrap();
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_cancellation_interrupts_without_resuming_queued_work() {
    block_on(async {
        let sid = "ses_created";
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_cancel_1"}),
            ),
            v2_event("session.execution.started", json!({"sessionID":sid})),
        ]);
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("cancel", false, false, false),
                env.services.clone(),
            )
            .await
            .unwrap();

        let mut turn = session
            .start_turn(turn_request("cancel_1", "long work"), env.services.clone())
            .await
            .unwrap();
        let terminal = turn.take_terminal_outcome().unwrap();
        wait_until(|| server.with_state(|s| s.sse_connected));

        assert_eq!(
            turn.cancellation().request().await.unwrap(),
            CancellationAcknowledgement::Requested
        );
        assert_eq!(
            turn.cancellation().request().await.unwrap(),
            CancellationAcknowledgement::AlreadyRequested
        );
        let outcome = terminal.await;
        assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
        assert_eq!(turn.close().await, CleanupOutcome::Clean);

        assert!(
            server
                .requests()
                .iter()
                .any(|(r, _)| r == "POST /api/session/ses_created/interrupt")
        );
        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn attached_preparation_refuses_a_newer_server_than_the_qualified_ones() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState {
            server_version: "2.4.7",
            ..V2ServerState::default()
        });
        let env = TestEnv::new(server.endpoint());
        let deadline = Deadline::at(
            env.services
                .time()
                .unwrap()
                .now()
                .saturating_add_duration(Duration::from_secs(10)),
        );
        let error = crate::prepare_opencode_attached(
            crate::OpenCodePreparationInput::new(
                env.instance.id().clone(),
                env.instance.revision().clone(),
                env.interactive.execution_host_id().clone(),
                env.instance.target_reference().clone(),
                env.profile.clone(),
                env.access_evidence.clone(),
            ),
            crate::OpenCodePreparationProbe::new(
                test_scope("newer-probe"),
                deadline,
                DiscoveryCancellation::new(),
            ),
            env.services.clone(),
        )
        .await
        .expect_err("an unqualified newer server has no opt-in");
        assert_eq!(error.stage(), PreparationStage::CompatibilityClassification);
        assert_eq!(
            error.diagnostic().safe().code(),
            "swallowtail.opencode.version_unsupported"
        );
        server.shutdown();
    });
}

fn running_turn_events(sid: &str, inbox_id: &str) -> Vec<Value> {
    vec![
        v2_event(
            "session.inbox.delivered",
            json!({"sessionID":sid,"inboxID":inbox_id}),
        ),
        v2_event("session.execution.started", json!({"sessionID":sid})),
    ]
}

fn interrupts(server: &V2TestServer) -> usize {
    server
        .requests()
        .iter()
        .filter(|(route, _)| route == "POST /api/session/ses_created/interrupt")
        .count()
}

#[test]
fn v2_stale_turn_handle_cannot_interrupt_or_take_the_newer_turn() {
    block_on(async {
        let sid = "ses_created";
        let mut initial = V2ServerState::default();
        let mut first = running_turn_events(sid, "msg_first");
        first.push(v2_event(
            "session.execution.succeeded",
            json!({"sessionID":sid}),
        ));
        initial.prompt_events.push_back(first);
        initial
            .prompt_events
            .push_back(running_turn_events(sid, "msg_second"));
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("stale", false, false, false),
                env.services.clone(),
            )
            .await
            .unwrap();

        let mut first = session
            .start_turn(turn_request("first", "quick"), env.services.clone())
            .await
            .unwrap();
        first.take_terminal_outcome().unwrap().await;
        // The finished turn keeps the slot until this admission takes it.
        let mut second = session
            .start_turn(turn_request("second", "long"), env.services.clone())
            .await
            .unwrap();

        let refused = first.cancellation().request().await.unwrap_err();
        assert_eq!(
            refused.diagnostic().code(),
            "swallowtail.opencode.v2.turn_released"
        );
        // Closing the stale handle must neither wait on nor empty the slot.
        assert_eq!(
            first.close().now_or_never(),
            Some(CleanupOutcome::NotApplicable)
        );
        let third = session
            .start_turn(turn_request("third", "unused"), env.services.clone())
            .await
            .err()
            .expect("the second turn still holds the slot");
        assert_eq!(
            third.diagnostic().code(),
            "swallowtail.opencode.v2.turn_active"
        );
        assert_eq!(interrupts(&server), 0);

        let terminal = second.take_terminal_outcome().unwrap();
        assert_eq!(
            second.cancellation().request().await.unwrap(),
            CancellationAcknowledgement::Requested
        );
        assert_eq!(terminal.await.status(), &TerminalStatus::Cancelled);
        assert_eq!(second.close().await, CleanupOutcome::Clean);
        assert_eq!(interrupts(&server), 1);
        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_unanswered_interrupt_keeps_the_slot_from_a_newer_turn() {
    block_on(async {
        let sid = "ses_created";
        let gate = Gate::default();
        let mut initial = V2ServerState {
            interrupt_gate: Some(gate.clone()),
            emit_interrupted_on_interrupt: false,
            ..V2ServerState::default()
        };
        initial
            .prompt_events
            .push_back(running_turn_events(sid, "msg_first"));
        initial
            .prompt_events
            .push_back(running_turn_events(sid, "msg_second"));
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("unanswered", false, false, false),
                env.services.clone(),
            )
            .await
            .unwrap();

        let mut first = session
            .start_turn(turn_request("first", "long"), env.services.clone())
            .await
            .unwrap();
        let terminal = first.take_terminal_outcome().unwrap();
        let mut interrupt = first.cancellation().request();
        assert!((&mut interrupt).now_or_never().is_none());
        gate.wait_until_entered();
        // The local turn settles while the provider has not answered.
        assert_eq!(terminal.await.status(), &TerminalStatus::Cancelled);

        let early = session
            .start_turn(turn_request("second", "next"), env.services.clone())
            .await
            .err()
            .expect("an interrupt on the wire could stop the newer turn");
        assert_eq!(
            early.diagnostic().code(),
            "swallowtail.opencode.v2.turn_active"
        );

        gate.release();
        assert_eq!(
            interrupt.await.unwrap(),
            CancellationAcknowledgement::Requested
        );
        let second = session
            .start_turn(turn_request("second", "next"), env.services.clone())
            .await
            .expect("the answered interrupt frees the slot");
        assert_eq!(first.close().await, CleanupOutcome::NotApplicable);
        let _ = second.close().await;
        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_rejects_unproven_resume_permissions_and_rechecks_before_prompt() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState::default());
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let session = attachment
            .open_session(
                env.session_config("retain-callbacks", false, true, false),
                env.services.clone(),
            )
            .await
            .unwrap();
        let binding = session.resume_binding().unwrap().clone();
        let sid = binding.provider_session_ref().as_provider_value();
        assert_eq!(
            Box::new(session)
                .close(close_session_req(), env.services.clone())
                .await,
            CleanupOutcome::Clean
        );

        let mut detachment = env.session_config("resume-detached", false, false, true);
        detachment.resume_binding = Some(binding.clone());
        let error = attachment
            .open_session(detachment, env.services.clone())
            .await
            .err()
            .expect("callback-bearing session cannot resume in detachable posture");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.session_permissions_mismatch"
        );

        let original_rules = server.with_state(|s| s.sessions[sid].rules.clone());
        let mut callbacks = env.session_config("resume-callbacks", false, true, false);
        callbacks.resume_binding = Some(binding.clone());
        for rules in [
            None,
            Some(json!([{"action":"*","resource":"*","effect":"allow"}])),
        ] {
            server.with_state(|s| s.sessions.get_mut(sid).unwrap().rules = rules);
            let mut config = env.session_config("resume-unproven", false, true, false);
            config.resume_binding = Some(binding.clone());
            let error = attachment
                .open_session(config, env.services.clone())
                .await
                .err()
                .expect("missing or permissive policy cannot establish mediation");
            assert_eq!(
                error.diagnostic().code(),
                "swallowtail.opencode.v2.session_permissions_mismatch"
            );
        }
        server.with_state(|s| s.sessions.get_mut(sid).unwrap().rules = original_rules);
        let mut resumed = attachment
            .open_session(callbacks, env.services.clone())
            .await
            .unwrap();
        server.with_state(|s| s.sessions.get_mut(sid).unwrap().rules = None);
        let error = resumed
            .start_turn(turn_request("policy-drift", "unused"), env.services.clone())
            .await
            .err()
            .expect("policy drift must fail before starting a turn");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.session_permissions_mismatch"
        );
        assert!(
            !server
                .requests()
                .iter()
                .any(|(route, _)| route.ends_with("/prompt"))
        );
        Box::new(resumed)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_callback_free_detachment_continues_remotely_and_reconciles_to_completion() {
    block_on(async {
        let sid = "ses_created";
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_detach_1"}),
            ),
            v2_event("session.execution.started", json!({"sessionID":sid})),
            v2_event(
                "session.text.delta",
                json!({"sessionID":sid,"assistantMessageID":"msg_d1","ordinal":0,"delta":"Working..."}),
            ),
        ]);
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;

        // Detachment with callbacks enabled must be rejected up front.
        assert!(
            attachment
                .open_session(
                    env.session_config("bad_detach", false, true, true),
                    env.services.clone()
                )
                .await
                .is_err()
        );

        let mut session = attachment
            .open_session(
                env.session_config("detach", false, false, true),
                env.services.clone(),
            )
            .await
            .unwrap();
        let binding = session.resume_binding().unwrap().clone();
        let mut turn = session
            .start_turn(
                turn_request("detach_1", "background work"),
                env.services.clone(),
            )
            .await
            .unwrap();
        assert!(turn.take_callbacks().is_none());
        let provider_turn_ref = turn.provider_turn_ref().unwrap().clone();
        let terminal = turn.take_terminal_outcome().unwrap();
        wait_until(|| server.with_state(|s| s.sse_connected));

        // Detach closes ONLY local SSE subscription; never calls /interrupt or /background!
        assert_eq!(
            turn.detachment().unwrap().request().await.unwrap(),
            OperationDetachmentAcknowledgement::Requested
        );
        let outcome = terminal.await;
        assert_eq!(outcome.status(), &TerminalStatus::Detached);
        assert_eq!(outcome.cleanup(), &CleanupOutcome::Clean);
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        assert!(
            !server
                .requests()
                .iter()
                .any(|(r, _)| r.contains("/interrupt") || r.contains("/background"))
        );

        // Remote session is still active -> read-only reconciliation observes Active.
        server.with_state(|s| {
            let rec = s.sessions.get_mut(sid).unwrap();
            rec.busy = Some(10);
            s.messages.insert(
                sid.to_owned(),
                vec![json!({"type":"user","id":"msg_detach_1","time":{"created":10},"text":"background work"})],
            );
        });
        let recon_agreement = ProviderSessionReconciliationAgreement::new(
            binding.clone(),
            RuntimeTurnId::new("detach_1").unwrap(),
            Some(provider_turn_ref.clone()),
            ProviderSessionReconciliationBounds::new(
                NonZeroU32::new(64).unwrap(),
                NonZeroU64::new(65536).unwrap(),
            ),
            None,
        );
        let recon_plan =
            ProviderSessionReconciliationPlan::new(env.reconciliation.clone(), recon_agreement)
                .expect("valid reconciliation plan");
        let recon_req_1 =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("recon1"), &recon_plan)
                .unwrap();
        let recon_active = attachment
            .reconcile_session(&recon_plan, &recon_req_1, &env.services)
            .await
            .unwrap();
        assert_eq!(recon_active.state(), InterruptedTurnState::Active);

        // Remote session settles -> read-only reconciliation observes exact-turn Completed!
        server.with_state(|s| {
            s.active.remove(sid);
            let rec = s.sessions.get_mut(sid).unwrap();
            rec.idle = Some(20);
            rec.updated = 20;
            rec.outcome = Some("succeeded".to_owned());
            s.messages.insert(
                sid.to_owned(),
                vec![
                    json!({"type":"idle","id":"msg_d_idle","time":{"created":20},"outcome":"succeeded"}),
                    json!({"type":"assistant","id":"msg_d1","time":{"created":15},"agent":"build","model":{"id":"fixture-model","providerID":"fixture"},"content":[{"type":"text","text":"Done remotely"}]}),
                    json!({"type":"user","id":"msg_detach_1","time":{"created":10},"text":"background work"}),
                ],
            );
        });
        let recon_req_2 =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("recon2"), &recon_plan)
                .unwrap();
        let recon_done = attachment
            .reconcile_session(&recon_plan, &recon_req_2, &env.services)
            .await
            .unwrap();
        assert_eq!(recon_done.state(), InterruptedTurnState::Completed);
        assert_eq!(recon_done.provider_turn_ref(), Some(&provider_turn_ref));
        assert_eq!(recon_done.replay().len(), 3);

        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

#[test]
fn v2_reconciliation_fails_closed_on_waiting_restart_newer_activity_and_snapshot_drift() {
    block_on(async {
        let sid = "ses_recon";
        let mut initial = V2ServerState::default();
        initial
            .sessions
            .insert(sid.to_owned(), SessionRecord::new(sid, DIRECTORY));
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;

        let binding = SessionResumeBinding::new(
            &env.reconciliation,
            SessionRef::new(sid).unwrap(),
            env.resource.clone(),
            SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
        );
        let bounds = ProviderSessionReconciliationBounds::new(
            NonZeroU32::new(64).unwrap(),
            NonZeroU64::new(65536).unwrap(),
        );
        let exact_plan = ProviderSessionReconciliationPlan::new(
            env.reconciliation.clone(),
            ProviderSessionReconciliationAgreement::new(
                binding.clone(),
                RuntimeTurnId::new("t_exact").unwrap(),
                Some(TurnRef::new("msg_t1").unwrap()),
                bounds,
                None,
            ),
        )
        .unwrap();
        let session_plan = ProviderSessionReconciliationPlan::new(
            env.reconciliation.clone(),
            ProviderSessionReconciliationAgreement::new(
                binding,
                RuntimeTurnId::new("t_scoped").unwrap(),
                None,
                bounds,
                None,
            ),
        )
        .unwrap();

        // 1. Active + pending permission (matching turn msg_t1) -> WaitingForProviderInput
        server.with_state(|s| {
            s.active.insert(sid.to_owned());
            s.permissions.insert(
                sid.to_owned(),
                vec![json!({"id":"per_wait","sessionID":sid,"action":"bash","resources":["ls"]})],
            );
            s.messages.insert(
                sid.to_owned(),
                vec![json!({"type":"user","id":"msg_t1","time":{"created":10},"text":"orig turn"})],
            );
        });
        let req =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("r1"), &exact_plan)
                .unwrap();
        let out = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::WaitingForProviderInput);

        server.with_state(|s| {
            s.messages.remove(sid);
        });
        let out = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::Unknown);

        server.with_state(|s| {
            s.messages.insert(
                sid.to_owned(),
                vec![
                    json!({"type":"idle","id":"msg_settled","time":{"created":11},"outcome":"succeeded"}),
                    json!({"type":"user","id":"msg_t1","time":{"created":10},"text":"prior turn"}),
                ],
            );
        });
        let out = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::Unknown);

        // 1b. Active newer turn (latest user message msg_t2 != msg_t1) -> Unknown!
        server.with_state(|s| {
            s.messages.insert(
                sid.to_owned(),
                vec![
                    json!({"type":"user","id":"msg_t2","time":{"created":20},"text":"newer active turn"}),
                    json!({"type":"user","id":"msg_t1","time":{"created":10},"text":"orig turn"}),
                ],
            );
        });
        let req =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("r1b"), &exact_plan)
                .unwrap();
        let out = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::Unknown);
        // Even without pending permissions, active newer turn still fails closed as Unknown.
        server.with_state(|s| {
            s.permissions.clear();
        });
        let req =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("r1c"), &exact_plan)
                .unwrap();
        let out = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::Unknown);

        // 2. Restart ambiguity: absent from active, but time.busy > time.idle -> Unknown!
        server.with_state(|s| {
            s.active.clear();
            s.permissions.clear();
            let rec = s.sessions.get_mut(sid).unwrap();
            rec.busy = Some(50);
            rec.idle = Some(40);
            rec.outcome = Some("succeeded".to_owned());
        });
        let req =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("r2"), &exact_plan)
                .unwrap();
        let out = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::Unknown);

        // 3. Newer activity (latest user message is msg_t2 != msg_t1) -> Unknown!
        server.with_state(|s| {
            let rec = s.sessions.get_mut(sid).unwrap();
            rec.busy = Some(50);
            rec.idle = Some(60);
            rec.outcome = Some("succeeded".to_owned());
            s.messages.insert(
                sid.to_owned(),
                vec![
                    json!({"type":"idle","id":"msg_i2","time":{"created":60},"outcome":"succeeded"}),
                    json!({"type":"user","id":"msg_t2","time":{"created":55},"text":"newer turn"}),
                    json!({"type":"user","id":"msg_t1","time":{"created":10},"text":"old turn"}),
                ],
            );
        });
        let req =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("r3"), &exact_plan)
                .unwrap();
        let out = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::Unknown);

        // 4. Session-scoped idle -> InactiveUnresolved (never invents terminal state).
        let req =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("r4"), &session_plan)
                .unwrap();
        let out = attachment
            .reconcile_session(&session_plan, &req, &env.services)
            .await
            .unwrap();
        assert_eq!(out.state(), InterruptedTurnState::InactiveUnresolved);

        // 5. Mid-read snapshot change -> fails closed with error!
        server.with_state(|s| {
            s.messages_fetched.clear();
            s.mutate_session_after_messages = Some(sid.to_owned());
        });
        let req =
            ProviderSessionReconciliationRequest::from_plan(test_request_id("r5"), &exact_plan)
                .unwrap();
        let err = attachment
            .reconcile_session(&exact_plan, &req, &env.services)
            .await
            .unwrap_err();
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.opencode.v2.reconciliation_snapshot_changed"
        );

        server.shutdown();
    });
}

#[test]
fn v2_inactive_deletion_removes_descendants_guards_active_and_enforces_private_ownership() {
    block_on(async {
        let mut initial = V2ServerState::default();
        let parent = SessionRecord::new("ses_parent", DIRECTORY);
        let mut child = SessionRecord::new("ses_child", DIRECTORY);
        child.parent_id = Some("ses_parent".to_owned());
        let mut grandchild = SessionRecord::new("ses_grandchild", DIRECTORY);
        grandchild.parent_id = Some("ses_child".to_owned());
        let other = SessionRecord::new("ses_other", DIRECTORY);
        initial.sessions.insert("ses_parent".to_owned(), parent);
        initial.sessions.insert("ses_child".to_owned(), child);
        initial
            .sessions
            .insert("ses_grandchild".to_owned(), grandchild);
        initial.sessions.insert("ses_other".to_owned(), other);
        initial.active.insert("ses_parent".to_owned());

        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;

        let binding = env.management_binding("ses_parent");
        let agreement = ProviderSessionManagementAgreement::new(
            binding,
            ProviderSessionManagementAction::Delete(
                ProviderSessionDeletionStrength::ProviderDataDeleted,
            ),
            ProviderSessionInitialStateRequirement::UnarchivedOrArchived,
            ProviderSessionAffectedScope::ProviderDefinedDescendants,
            ProviderSessionActivityEvidence::CallerAssertedInactive,
            ProviderSessionCancellationPosture::BeforeDispatchOnly,
            None,
        );
        let plan = ProviderSessionManagementPlan::new(env.management.clone(), agreement).unwrap();

        // 1. Active session must be refused before DELETE dispatch!
        let req_active =
            DeleteProviderSessionRequest::from_plan(test_request_id("del1"), &plan).unwrap();
        let res_active = attachment
            .delete_session(&plan, &req_active, &env.services)
            .await
            .unwrap();
        assert_eq!(
            res_active.effect(),
            ProviderSessionManagementEffect::failed_before_effect(
                ProviderSessionManagementAction::Delete(
                    ProviderSessionDeletionStrength::ProviderDataDeleted,
                ),
            )
        );
        assert!(
            !server
                .requests()
                .iter()
                .any(|(r, _)| r == "DELETE /api/session/ses_parent")
        );

        // 2. Inactive session is deleted with HTTP 204 and descendant scope; ses_other survives!
        server.with_state(|s| {
            s.active.remove("ses_parent");
        });
        let req_ok =
            DeleteProviderSessionRequest::from_plan(test_request_id("del2"), &plan).unwrap();
        let res_ok = attachment
            .delete_session(&plan, &req_ok, &env.services)
            .await
            .unwrap();
        assert_eq!(
            res_ok.effect(),
            ProviderSessionManagementEffect::applied(
                ProviderSessionManagementAction::Delete(
                    ProviderSessionDeletionStrength::ProviderDataDeleted,
                ),
                ProviderSessionAffectedScope::ProviderDefinedDescendants,
            )
        );
        server.with_state(|s| {
            assert!(!s.sessions.contains_key("ses_parent"));
            assert!(!s.sessions.contains_key("ses_child"));
            assert!(!s.sessions.contains_key("ses_grandchild"));
            assert!(s.sessions.contains_key("ses_other"));
        });

        // 3. Private-session ownership mismatch is refused without deleting foreign session!
        server.with_state(|s| {
            s.override_create_id = Some("ses_foreign".to_owned());
        });
        let mut bad_private = env.session_config("priv_bad", false, false, false);
        bad_private.private_session_id = Some("ses_priv_owned".to_owned());
        let err = match attachment
            .open_session(bad_private, env.services.clone())
            .await
        {
            Ok(_) => panic!("mismatched private session ID must be refused"),
            Err(error) => error,
        };
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.opencode.v2.private_session_ownership_mismatch"
        );
        assert!(
            !server
                .requests()
                .iter()
                .any(|(r, _)| r == "DELETE /api/session/ses_foreign")
        );

        // 3b. Combining resume_binding with private_session_id is rejected up front.
        let mut conflicting = env.session_config("priv_conflict", false, false, false);
        conflicting.private_session_id = Some("ses_priv_conflict".to_owned());
        conflicting.resume_binding = Some(SessionResumeBinding::new(
            &env.interactive,
            SessionRef::new("ses_other").unwrap(),
            env.resource.clone(),
            SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
        ));
        let conflict_err = match attachment
            .open_session(conflicting, env.services.clone())
            .await
        {
            Ok(_) => panic!("resume_binding + private_session_id must be rejected"),
            Err(error) => error,
        };
        assert_eq!(
            conflict_err.diagnostic().code(),
            "swallowtail.opencode.v2.private_session_resume_conflict"
        );

        // 4. Owned private session cleans up with confirmed HTTP 204 and preserves server!
        server.with_state(|s| {
            s.override_create_id = None;
        });
        let mut good_private = env.session_config("priv_ok", false, false, false);
        good_private.private_session_id = Some("ses_priv_owned".to_owned());
        let priv_session = attachment
            .open_session(good_private, env.services.clone())
            .await
            .unwrap();
        assert_eq!(
            priv_session.close_private().await.unwrap(),
            CleanupOutcome::Clean
        );
        server.with_state(|s| {
            assert!(!s.sessions.contains_key("ses_priv_owned"));
            assert!(s.sessions.contains_key("ses_other"));
        });
        // Server still answers probes after private-session cleanup.
        let _ = env.probe().await;

        // 5. Post-dispatch cancellation during gated DELETE -> unconfirmed_after_effect!
        let gate = Gate::default();
        server.with_state(|s| {
            s.sessions.insert(
                "ses_race".to_owned(),
                SessionRecord::new("ses_race", DIRECTORY),
            );
            s.delete_gate = Some(gate.clone());
        });
        let race_binding = env.management_binding("ses_race");
        let race_plan = ProviderSessionManagementPlan::new(
            env.management.clone(),
            ProviderSessionManagementAgreement::new(
                race_binding,
                ProviderSessionManagementAction::Delete(
                    ProviderSessionDeletionStrength::ProviderDataDeleted,
                ),
                ProviderSessionInitialStateRequirement::UnarchivedOrArchived,
                ProviderSessionAffectedScope::ProviderDefinedDescendants,
                ProviderSessionActivityEvidence::CallerAssertedInactive,
                ProviderSessionCancellationPosture::BeforeDispatchOnly,
                None,
            ),
        )
        .unwrap();
        let race_req =
            DeleteProviderSessionRequest::from_plan(test_request_id("del_race"), &race_plan)
                .unwrap();
        let cancel_handle = race_req.cancellation().clone();
        let gate_for_cancel = gate.clone();
        let canceller = thread::spawn(move || {
            gate_for_cancel.wait_until_entered();
            let _ = block_on(cancel_handle.request());
            thread::sleep(Duration::from_millis(20));
            gate_for_cancel.release();
        });
        let res_race = attachment
            .delete_session(&race_plan, &race_req, &env.services)
            .await
            .unwrap();
        canceller.join().unwrap();
        assert_eq!(
            res_race.effect(),
            ProviderSessionManagementEffect::unconfirmed_after_effect(
                ProviderSessionManagementAction::Delete(
                    ProviderSessionDeletionStrength::ProviderDataDeleted,
                ),
            )
        );

        server.shutdown();
    });
}

#[test]
fn v2_callback_free_session_refuses_permission_request_and_interrupts() {
    block_on(async {
        let sid = "ses_created";
        let mut initial = V2ServerState::default();
        initial.prompt_events.push_back(vec![
            v2_event(
                "session.inbox.delivered",
                json!({"sessionID":sid,"inboxID":"msg_deny_cb"}),
            ),
            v2_event(
                "permission.asked",
                json!({"id":"per_unwanted","sessionID":sid,"action":"bash","resources":["whoami"]}),
            ),
        ]);
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let mut session = attachment
            .open_session(
                env.session_config("no_cb", false, false, false),
                env.services.clone(),
            )
            .await
            .unwrap();
        let mut turn = session
            .start_turn(
                turn_request("deny_cb", "do something"),
                env.services.clone(),
            )
            .await
            .unwrap();
        let outcome = turn.take_terminal_outcome().unwrap().await;
        match outcome.status() {
            TerminalStatus::RuntimeFailed(diag) => {
                assert_eq!(
                    diag.code(),
                    "swallowtail.opencode.v2.provider_request_rejected"
                );
            }
            other => panic!("expected provider_request_rejected, got {other:?}"),
        }
        assert!(
            server
                .requests()
                .iter()
                .any(|(r, _)| r == "POST /api/session/ses_created/interrupt")
        );
        let _ = turn.close().await;
        let _ = Box::new(session)
            .close(close_session_req(), env.services.clone())
            .await;
        server.shutdown();
    });
}

fn delete_requests(server: &V2TestServer) -> Vec<String> {
    server
        .requests()
        .into_iter()
        .filter(|(route, _)| route.starts_with("DELETE "))
        .map(|(route, _)| route)
        .collect()
}

async fn open_error_code(
    attachment: &Attachment,
    env: &TestEnv,
    name: &str,
    private_session_id: Option<&str>,
) -> String {
    open_error(attachment, env, name, private_session_id)
        .await
        .diagnostic()
        .code()
        .to_owned()
}

async fn open_error(
    attachment: &Attachment,
    env: &TestEnv,
    name: &str,
    private_session_id: Option<&str>,
) -> RuntimeFailure {
    let mut config = env.session_config(name, false, false, false);
    config.private_session_id = private_session_id.map(str::to_owned);
    match attachment.open_session(config, env.services.clone()).await {
        Ok(_) => panic!("open must fail for {name}"),
        Err(error) => error,
    }
}

#[test]
fn v2_open_reclaims_its_created_session_when_the_location_check_fails() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState {
            override_create_directory: Some("/fixture/elsewhere".to_owned()),
            ..Default::default()
        });
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let err = match attachment
            .open_session(
                env.session_config("open_location", false, false, false),
                env.services.clone(),
            )
            .await
        {
            Ok(_) => panic!("a session created in another directory must be refused"),
            Err(error) => error,
        };
        assert_eq!(
            err.diagnostic().code(),
            super::binding_mismatch().diagnostic().code(),
            "a confirmed reclaim keeps the open's own failure"
        );
        assert_eq!(
            delete_requests(&server),
            ["DELETE /api/session/ses_created"]
        );
        server.with_state(|s| assert!(!s.sessions.contains_key("ses_created")));
        server.shutdown();
    });
}

#[test]
fn v2_open_reports_an_unconfirmed_reclaim_instead_of_dropping_it() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState {
            override_create_directory: Some("/fixture/elsewhere".to_owned()),
            delete_status_override: Some(500),
            ..Default::default()
        });
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let code = open_error_code(&attachment, &env, "open_failed_delete", None).await;
        assert_eq!(
            code,
            "swallowtail.opencode.v2.session_open_cleanup_unconfirmed"
        );
        assert_eq!(
            delete_requests(&server),
            ["DELETE /api/session/ses_created"]
        );
        server.shutdown();
    });
}

#[test]
fn v2_open_does_not_delete_a_session_whose_id_cannot_be_addressed() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState {
            override_create_id: Some("ses bad/id".to_owned()),
            ..Default::default()
        });
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let error = open_error(
            &attachment,
            &env,
            "open_unaddressable",
            Some("ses_private_requested"),
        )
        .await;
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.malformed"
        );
        assert!(error.provider_session_ref().is_none());
        assert!(
            delete_requests(&server).is_empty(),
            "an unsafe session ID must never reach a DELETE path"
        );
        server.shutdown();
    });
}

#[test]
fn v2_open_never_deletes_a_session_it_did_not_request_under_a_private_id() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState {
            override_create_id: Some("ses_foreign".to_owned()),
            ..Default::default()
        });
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let error = open_error(&attachment, &env, "open_foreign", Some("ses_priv_owned")).await;
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.private_session_ownership_mismatch"
        );
        assert_eq!(
            error
                .provider_session_ref()
                .map(SessionRef::as_provider_value),
            Some("ses_foreign")
        );
        assert!(delete_requests(&server).is_empty());
        server.shutdown();
    });
}

#[test]
fn v2_open_never_deletes_a_foreign_session_even_when_its_location_is_also_wrong() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState {
            override_create_id: Some("ses_foreign".to_owned()),
            override_create_directory: Some("/fixture/elsewhere".to_owned()),
            ..Default::default()
        });
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let code = open_error_code(
            &attachment,
            &env,
            "open_foreign_location",
            Some("ses_priv_owned"),
        )
        .await;
        assert_eq!(code, super::binding_mismatch().diagnostic().code());
        assert!(
            delete_requests(&server).is_empty(),
            "a session under an unrequested ID is never deleted, whichever check fails"
        );
        server.shutdown();
    });
}

#[test]
fn v2_open_reclaims_its_session_when_the_create_body_is_malformed() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState {
            malformed_create_body: true,
            ..Default::default()
        });
        let env = TestEnv::new(server.endpoint());
        let attachment = env.probe().await;
        let code = open_error_code(&attachment, &env, "open_malformed_body", None).await;
        assert_eq!(
            code,
            super::malformed().diagnostic().code(),
            "a confirmed reclaim keeps the open's own failure"
        );
        assert_eq!(
            delete_requests(&server),
            ["DELETE /api/session/ses_created"]
        );
        server.with_state(|s| assert!(!s.sessions.contains_key("ses_created")));
        server.shutdown();
    });
}

#[test]
fn v2_expired_provider_request_leaves_no_queued_callback_and_keeps_its_id_reserved() {
    block_on(async {
        let mut server = V2TestServer::start(V2ServerState::default());
        let env = TestEnv::new(server.endpoint());
        let (hub, mut exchange) = super::callbacks::V2CallbackHub::new(
            test_scope("expire-queued"),
            "ses_created".to_owned(),
            crate::managed::ControlEndpoint {
                url: server.endpoint().to_owned(),
                auth: None,
            },
            env.services.clone(),
        );
        let turn_id = RuntimeTurnId::new("expire-turn").unwrap();
        let permission = |id: &str| super::events::V2PermissionRequest {
            id: id.to_owned(),
            action: "bash".to_owned(),
            resources: vec!["echo".to_owned()],
        };
        for (sequence, id) in [(1, "per_expired"), (2, "per_live")] {
            hub.enqueue_permission(
                CallbackOperationId::Turn(turn_id.clone()),
                sequence,
                None,
                permission(id),
            )
            .unwrap();
        }
        hub.expire_provider_request("per_expired");

        // Poll without blocking: the expired request must be gone from the queue,
        // and only the live request may remain.
        let mut requests = exchange.take_requests().unwrap();
        let waker = futures_util::task::noop_waker();
        let mut context = std::task::Context::from_waker(&waker);
        let live = match requests.poll_next_unpin(&mut context) {
            std::task::Poll::Ready(Some(Ok(request))) => request,
            _ => panic!("the live provider request must still be queued"),
        };
        assert_eq!(
            live.provider_request_ref(),
            Some(&ProviderRequestRef::new("per_live").unwrap())
        );
        assert!(
            requests.poll_next_unpin(&mut context).is_pending(),
            "the expired request must not stay queued"
        );

        // The provider ID stays reserved for the turn, so a replay is refused.
        let replay = hub
            .enqueue_permission(
                CallbackOperationId::Turn(turn_id),
                3,
                None,
                permission("per_expired"),
            )
            .unwrap_err();
        assert_eq!(
            replay.diagnostic().code(),
            "swallowtail.opencode.v2.callback_provider_id_reused"
        );
        server.shutdown();
    });
}

#[test]
fn v2_callback_hub_dropped_respond_future_cancels_worker_and_drains() {
    block_on(async {
        let gate = Gate::default();
        let initial = V2ServerState {
            callback_gate: Some(gate.clone()),
            ..Default::default()
        };
        let mut server = V2TestServer::start(initial);
        let env = TestEnv::new(server.endpoint());
        let (hub, mut exchange) = super::callbacks::V2CallbackHub::new(
            test_scope("drop-future"),
            "ses_created".to_owned(),
            crate::managed::ControlEndpoint {
                url: server.endpoint().to_owned(),
                auth: None,
            },
            env.services.clone(),
        );
        let turn_id = RuntimeTurnId::new("drop-turn").unwrap();
        let cb_id = hub
            .enqueue_permission(
                CallbackOperationId::Turn(turn_id.clone()),
                2,
                None,
                super::events::V2PermissionRequest {
                    id: "per_drop".to_owned(),
                    action: "bash".to_owned(),
                    resources: vec!["echo".to_owned()],
                },
            )
            .unwrap();
        assert!(!hub.is_cancelled());
        assert!(!hub.has_in_flight());
        let responder = exchange.responder();
        let _requests = exchange.take_requests().unwrap();
        let response = CallbackResponse::new(
            cb_id,
            turn_id,
            CallbackResult::Success(CallbackPayload::new(br#"{"reply":"once"}"#, 256).unwrap()),
        );
        // Poll respond once so the blocking worker starts, then drop the future.
        let mut fut = responder.respond(response);
        let waker = futures_util::task::noop_waker();
        let mut cx = std::task::Context::from_waker(&waker);
        assert!(fut.as_mut().poll(&mut cx).is_pending());
        gate.wait_until_entered();
        assert!(hub.has_in_flight());
        drop(fut);
        // Dropping the future cancels its per-request flag without cancelling the hub itself.
        assert!(!hub.is_cancelled());
        gate.release();
        let cleanup = hub
            .abandon_and_join(CallbackAbandonment::TurnTerminated, &env.services)
            .await;
        assert!(matches!(
            cleanup,
            CleanupOutcome::Clean | CleanupOutcome::NotApplicable
        ));
        assert!(!hub.has_in_flight());
        server.shutdown();
    });
}
