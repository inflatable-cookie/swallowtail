use super::test_services::ThreadServices;
use crate::{
    OpenCodeCatalogueProfileInput, OpenCodeModelSelection, OpenCodeOwnedTarget,
    OpenCodePreparationInput, OpenCodePreparationProbe, OpenCodePreparedIntegration,
    OpenCodeSessionCatalogueInput, OpenCodeSessionHistoryInput, OpenCodeSessionManagementInput,
    OpenCodeSessionProfileInput, OpenCodeSessionReconciliationInput, opencode_http_descriptor,
    prepare_opencode_attached, prepare_opencode_owned,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_executor::block_on;
use futures_util::StreamExt;
use std::num::{NonZeroU32, NonZeroU64};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;
use std::time::Duration;
use swallowtail_core::*;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::*;
use swallowtail_testkit::{FakeBlockingWorkService, FakeClock, FakeCredentialService};

#[test]
#[ignore = "requires the digest-checked OpenCode binary and the loopback proof harness"]
fn prepared_route_on_exact_binary() {
    block_on(async {
        let fixture = Fixture::new();
        crate::managed::prove_gateway_egress(&fixture.root);
        fixture.exercise_attached_roles().await;
        fixture.exercise_interrupted_owned_open().await;
        fixture.exercise_managed_retry().await;
        #[cfg(unix)]
        fixture.exercise_durable_restoration().await;
    });
}

struct Fixture {
    host: LocalProcessHost,
    services: HostServices,
    time: Arc<ThreadServices>,
    resource: WorkingResourceRef,
    owned_resource: WorkingResourceRef,
    owned_workspace: PathBuf,
    root: PathBuf,
    version: String,
}

impl Fixture {
    fn new() -> Self {
        let endpoint = std::env::var("SWALLOWTAIL_OPENCODE_FIXTURE_ENDPOINT").unwrap();
        let upstream = std::env::var("SWALLOWTAIL_OPENCODE_FIXTURE_UPSTREAM").unwrap();
        let root = PathBuf::from(std::env::var_os("SWALLOWTAIL_OPENCODE_FIXTURE_ROOT").unwrap());
        let workspace =
            PathBuf::from(std::env::var_os("SWALLOWTAIL_OPENCODE_FIXTURE_WORKSPACE").unwrap());
        let owned_workspace = root.join("owned-workspace");
        std::fs::create_dir(&owned_workspace).unwrap();
        // Project discovery would otherwise re-enable the title agent. Keep
        // this conflicting config outside the attached server's workspace.
        std::fs::write(
            owned_workspace.join("opencode.json"),
            br#"{"agents":{"title":{"disabled":false}}}"#,
        )
        .unwrap();
        let executable = std::env::var_os("SWALLOWTAIL_OPENCODE_V2_EXECUTABLE").unwrap();
        let version = std::env::var("SWALLOWTAIL_OPENCODE_FIXTURE_VERSION").unwrap();
        let image = root.join("fixture-input.png");
        std::fs::write(
            &image,
            STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGMwTttNEmIY1TCqYfhqAAA5iFQQhjEH+wAAAABJRU5ErkJggg==").unwrap(),
        ).unwrap();
        let resource = WorkingResourceRef::new("fixture-resource").unwrap();
        let owned_resource = WorkingResourceRef::new("fixture-owned-resource").unwrap();
        let host = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_endpoint(
                EndpointRef::from_instance_target(&target(false)),
                audience(false),
                endpoint,
            )
            .approve_delegated_credential(credential(false), audience(false))
            .approve_endpoint(
                EndpointRef::from_instance_target(&target(true)),
                audience(true),
                upstream,
            )
            .approve_secret_credential(credential(true), audience(true), b"fixture-provider-key")
            .approve_executable(artifact(), PathBuf::from(executable))
            .approve_working_resource(resource.clone(), &workspace)
            .approve_working_resource(owned_resource.clone(), &owned_workspace)
            .approve_attachment(AttachmentRef::new("fixture-png").unwrap(), image)
            .build();
        let time = Arc::new(ThreadServices::new());
        let shared_host = Arc::new(host.clone());
        let services = HostServices::new(ExecutionHostId::new("fixture-host").unwrap())
            .with_network(shared_host.clone())
            .with_credential(shared_host.clone())
            .with_working_resource(shared_host.clone())
            .with_attachment(shared_host)
            .with_time(time.clone())
            .with_task(Arc::new(swallowtail_testkit::FakeTaskService::threaded()))
            .with_blocking_work(Arc::new(FakeBlockingWorkService::threaded()));
        Self {
            host,
            services,
            time,
            resource,
            owned_resource,
            owned_workspace,
            root,
            version,
        }
    }

    fn probe(&self, name: &str) -> OpenCodePreparationProbe {
        OpenCodePreparationProbe::new(
            ScopeId::new(name).unwrap(),
            self.time.deadline_after(Duration::from_secs(20)),
            DiscoveryCancellation::new(),
        )
    }

    fn session_input(&self, name: &str, owned: bool) -> OpenCodeSessionProfileInput {
        let resource = if owned {
            &self.owned_resource
        } else {
            &self.resource
        };
        OpenCodeSessionProfileInput::new(id(name), model(owned), resource.clone())
    }

    fn preparation(&self, owned: bool) -> OpenCodePreparationInput {
        let profile_id = AccessProfileId::new(if owned {
            "owned-profile"
        } else {
            "attached-profile"
        })
        .unwrap();
        let authority = SupportAuthority::IntegrationMaintainerSupported;
        let mechanism = if owned {
            CredentialMechanism::ApiKey
        } else {
            CredentialMechanism::ProviderSpecific(
                ExtensionNamespace::new("opencode/delegated-auth").unwrap(),
            )
        };
        let profile = AccessProfile::new(
            profile_id.clone(),
            mechanism,
            EntitlementMetering::Unknown,
            audience(owned),
            authority,
        )
        .with_credential_reference(credential(owned));
        let status = AccessStatus::new(
            profile_id,
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            authority,
        );
        OpenCodePreparationInput::new(
            ConfiguredInstanceId::new(if owned {
                "owned-fixture"
            } else {
                "attached-fixture"
            })
            .unwrap(),
            InstanceRevision::new("rev-one").unwrap(),
            self.services.execution_host_id().clone(),
            target(owned),
            profile,
            PreparedAccessEvidence::caller_asserted(status),
        )
    }

    async fn exercise_attached_roles(&self) {
        let prepared = prepare_opencode_attached(
            self.preparation(false),
            self.probe("shipped-attach"),
            self.services.clone(),
        )
        .await
        .unwrap();
        assert_eq!(prepared.server().binding().version().as_str(), self.version);
        assert!(prepared.server().is_qualified());
        let models = prepared
            .prepare_catalogue(OpenCodeCatalogueProfileInput::new(id("fixture-models")))
            .unwrap()
            .list_models(self.services.clone())
            .await
            .unwrap();
        assert!(models.iter().any(|model| model.id().as_str() == "coder"));

        let binding = self.import_attached_session(&prepared).await;
        let session = prepared
            .prepare_session(self.session_input("fixture-attach", false))
            .unwrap();
        let refused_open = session
            .open_session(self.services.clone())
            .await
            .err()
            .unwrap();
        let refused_load = session
            .load_session(id("attached-load"), binding.clone(), self.services.clone())
            .unwrap()
            .await
            .err()
            .unwrap();
        let refused_resume = session
            .resume_session(
                id("attached-resume"),
                binding.clone(),
                self.services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        for refusal in [refused_open, refused_load, refused_resume] {
            assert_eq!(
                refusal.diagnostic().code(),
                "swallowtail.opencode.unsupported"
            );
        }

        self.observe_attached_history_and_settlement(&prepared, &binding)
            .await;
        let management = ProviderSessionManagementBinding::from_bound_session(
            binding.provider_session_ref().clone(),
            &opencode_http_descriptor(),
            prepared.instance(),
            prepared.access_evidence().clone(),
            Some(self.resource.clone()),
            binding.origin(),
        )
        .unwrap();
        let deletion = prepared
            .prepare_delete_session(OpenCodeSessionManagementInput::new(
                id("delete"),
                management,
            ))
            .unwrap()
            .execute(self.services.clone())
            .await
            .unwrap();
        assert_eq!(
            deletion.effect().affected_scope(),
            Some(ProviderSessionAffectedScope::ProviderDefinedDescendants)
        );
    }

    async fn import_attached_session(
        &self,
        prepared: &OpenCodePreparedIntegration,
    ) -> SessionResumeBinding {
        let expected = SessionRef::new(
            std::env::var("SWALLOWTAIL_OPENCODE_FIXTURE_ATTACHED_SESSION").unwrap(),
        )
        .unwrap();
        let browse = prepared
            .prepare_session_catalogue(OpenCodeSessionCatalogueInput::new(
                id("browse"),
                ProviderSessionCatalogueId::new("fixture-catalogue").unwrap(),
                self.resource.clone(),
                ProviderSessionCatalogueBounds::new(nz(1), nz(5), nz(4096), nz(4096), nz(256))
                    .unwrap(),
            ))
            .unwrap();
        let first = browse.list_sessions(self.services.clone()).await.unwrap();
        let candidate = first.candidates().next().unwrap().clone();
        if let Some(cursor) = first.next_cursor() {
            let next = browse
                .next_page_request(id("next"), cursor.clone())
                .unwrap();
            let page = browse.list_page(next, self.services.clone()).await.unwrap();
            assert_eq!(page.candidates().len(), 0);
        }
        let imported = prepared
            .prepare_session_import(&browse, candidate, self.session_input("import", false))
            .unwrap()
            .import_session(self.services.clone())
            .await
            .unwrap();
        assert_eq!(imported.binding().provider_session_ref(), &expected);
        assert_eq!(
            imported.binding().origin(),
            ProviderSessionBindingOrigin::ExplicitlyImported
        );
        imported.binding().clone()
    }

    async fn observe_attached_history_and_settlement(
        &self,
        prepared: &OpenCodePreparedIntegration,
        binding: &SessionResumeBinding,
    ) {
        let history = prepared
            .prepare_session_history(OpenCodeSessionHistoryInput::new(
                id("history"),
                ProviderSessionHistoryId::new("fixture-history").unwrap(),
                model(false),
                binding.clone(),
                ProviderSessionHistoryBounds::new(
                    nz(1),
                    NonZeroU64::new(65536).unwrap(),
                    nz(4096),
                    nz(4096),
                ),
            ))
            .unwrap();
        let page = history.page_history(self.services.clone()).await.unwrap();
        assert_eq!(page.items().len(), 1);
        let newest = page.items().next().unwrap();
        let cursor = page.older_cursor().unwrap().clone();
        let older = history
            .page(
                history.older_page_request(id("older"), cursor).unwrap(),
                self.services.clone(),
            )
            .await
            .unwrap();
        assert_eq!(older.items().len(), 1);
        assert!(
            older
                .items()
                .all(|item| item.sequence() < newest.sequence())
        );

        let native_turn =
            TurnRef::new(std::env::var("SWALLOWTAIL_OPENCODE_FIXTURE_ATTACHED_TURN").unwrap())
                .unwrap();
        let reconciliation = prepared
            .prepare_session_reconciliation(
                OpenCodeSessionReconciliationInput::new(
                    id("reconcile"),
                    model(false),
                    binding.clone(),
                    RuntimeTurnId::new("attached-completed").unwrap(),
                    ProviderSessionReconciliationBounds::new(
                        nz(64),
                        NonZeroU64::new(65536).unwrap(),
                    ),
                )
                .with_provider_turn_ref(native_turn.clone()),
            )
            .unwrap()
            .reconcile(self.services.clone())
            .await
            .unwrap();
        assert_eq!(reconciliation.state(), InterruptedTurnState::Completed);
        assert_eq!(
            reconciliation.attribution(),
            InterruptedTurnAttribution::ExactProviderTurn
        );
        assert_eq!(reconciliation.provider_turn_ref(), Some(&native_turn));
        assert!(reconciliation.replay_complete());
        assert!(reconciliation.replay().any(|item| {
            item.content()
                .is_some_and(|text| text.as_str().contains("attached fixture history"))
        }));
    }

    async fn exercise_managed_retry(&self) {
        let make_target = || {
            OpenCodeOwnedTarget::from_local_host(&self.host, &artifact(), self.root.clone())
                .unwrap()
        };
        let prepared = prepare_opencode_owned(
            self.preparation(true),
            make_target(),
            self.probe("prohibited-open"),
            self.session_input("prohibited", true),
            ProviderRecoveryPolicy::Prohibited,
            None,
            &self.services,
        );
        assert!(prepared.is_err());
        let prepared = prepare_opencode_owned(
            self.preparation(true),
            make_target(),
            self.probe("managed-open"),
            self.session_input("managed", true)
                .with_provider_callbacks()
                .with_image_attachments(),
            ProviderRecoveryPolicy::ManagedAllowed,
            None,
            &self.services,
        )
        .unwrap();
        assert_eq!(prepared.maximum_requests().get(), 3);
        let binding = prepared.plan().interface_versions().next().unwrap();
        assert_eq!(binding.version().as_str(), self.version);
        let mut session = prepared.open_session(self.services.clone()).await.unwrap();
        self.callbacks(session.as_mut()).await;
        let (outcome, recovery) = self.turn(session.as_mut(), "retry succeed").await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert!(matches!(
            &recovery[..],
            [ProviderManagedRecoveryObservation::RetryScheduled {
                after_request: 1,
                maximum_requests: 3,
                ..
            }]
        ));
        self.cancel_waiting_retry(session.as_mut()).await;
        let (deadline, recovery) = self
            .turn_with_budget(session.as_mut(), "retry deadline", Duration::from_secs(1))
            .await;
        assert_eq!(deadline.status(), &TerminalStatus::TimedOut);
        assert!(matches!(
            &recovery[..],
            [ProviderManagedRecoveryObservation::RetryScheduled {
                after_request: 1,
                next_retry_at_unix_ms,
                provider_sequence,
                ..
            }] if *next_retry_at_unix_ms > 0 && *provider_sequence > 0
        ));
        assert_eq!(
            session
                .close(
                    SessionCleanupRequest::new(self.time.deadline_after(Duration::from_secs(10))),
                    self.services.clone(),
                )
                .await,
            CleanupOutcome::Clean,
        );
        assert_no_launch_directory(&self.root);
    }

    #[cfg(unix)]
    async fn exercise_durable_restoration(&self) {
        use std::os::unix::fs::DirBuilderExt as _;

        let store_root = self.root.join("durable-store");
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&store_root)
            .unwrap();
        let instance = self.preparation(true).instance_id;
        let store_host = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_executable(
                artifact(),
                self.host.approved_executable_path(&artifact()).unwrap(),
            )
            .approve_durable_store(instance.clone(), &store_root, artifact())
            .unwrap()
            .build();
        let store = store_host.open(instance.clone()).await.unwrap();
        let prepare = |name| {
            let target =
                OpenCodeOwnedTarget::from_local_host(&self.host, &artifact(), self.root.clone())
                    .unwrap()
                    .with_durable_store(store_root.clone(), store.clone())
                    .unwrap();
            prepare_opencode_owned(
                self.preparation(true),
                target,
                self.probe(name),
                self.session_input(name, true),
                ProviderRecoveryPolicy::ManagedAllowed,
                None,
                &self.services,
            )
            .unwrap()
        };
        let close =
            || SessionCleanupRequest::new(self.time.deadline_after(Duration::from_secs(10)));
        let prepared = prepare("durable-create");
        let plan = prepared.plan().clone();
        let mut session = prepared.open_session(self.services.clone()).await.unwrap();
        let (initial, _) = self.turn(session.as_mut(), "durable fixture history").await;
        assert_eq!(initial.status(), &TerminalStatus::Completed);
        let binding = session.resume_binding().unwrap();
        let retained = binding.export_persisted(&plan).unwrap();
        let session_ref = binding.provider_session_ref().clone();
        assert_eq!(
            store_host.open(instance.clone()).await.unwrap_err(),
            DurableStoreError::InUse
        );
        assert_eq!(
            session.close(close(), self.services.clone()).await,
            CleanupOutcome::Clean
        );
        assert_no_launch_directory(&self.root);
        assert_eq!(store_host.open(instance.clone()).await.unwrap(), store);

        let prepared = prepare("durable-load");
        let binding = SessionResumeBinding::restore_persisted(
            &retained,
            prepared.plan(),
            &self.owned_resource,
            prepared
                .plan()
                .requirements()
                .session_access_policy()
                .unwrap(),
        )
        .unwrap();
        let reconciliation = OpenCodeSessionReconciliationInput::new(
            id("durable-observe"),
            model(true),
            binding,
            RuntimeTurnId::new("durable-fixture-history").unwrap(),
            ProviderSessionReconciliationBounds::new(nz(2), NonZeroU64::new(4096).unwrap()),
        );
        let restoration = prepared
            .prepare_settled_session_restoration(
                reconciliation,
                self.probe("durable-observe"),
                &self.services,
            )
            .unwrap();
        let SettledSessionRestorationOutcome::Attached(attached) =
            restoration.restore(self.services.clone()).await.unwrap()
        else {
            panic!("the settled durable session must load");
        };
        let (observation, SettledSessionAttachment::Loaded(loaded)) = attached.into_parts() else {
            panic!("durable restoration returns a bounded load");
        };
        assert_eq!(
            observation.state(),
            InterruptedTurnState::InactiveUnresolved
        );
        let (replay, mut session) = loaded.into_parts();
        assert!(replay.iter().any(|item| {
            item.content()
                .is_some_and(|text| text.as_str() == "durable fixture history")
        }));
        assert_eq!(session.provider_session_ref(), Some(&session_ref));
        assert_eq!(
            store_host.open(instance.clone()).await.unwrap_err(),
            DurableStoreError::InUse
        );
        let (outcome, recovery) = self.turn(session.as_mut(), "retry exhaust").await;
        assert!(
            matches!(outcome.status(), TerminalStatus::ProviderFailed(error)
            if error.code() == "swallowtail.opencode.managed.budget_exhausted")
        );
        assert_eq!(recovery.len(), 4);
        for (index, observation) in recovery[..3].iter().enumerate() {
            assert!(
                matches!(observation, ProviderManagedRecoveryObservation::RetryScheduled {
                after_request, maximum_requests: 3, ..
            } if *after_request as usize == index + 1)
            );
        }
        assert_eq!(
            recovery[3],
            ProviderManagedRecoveryObservation::BudgetExhausted {
                maximum_requests: 3
            }
        );
        assert_eq!(
            session.close(close(), self.services.clone()).await,
            CleanupOutcome::Clean
        );
        assert_eq!(store_host.open(instance).await.unwrap(), store);
        assert_no_launch_directory(&self.root);
    }

    async fn exercise_interrupted_owned_open(&self) {
        for (request_id, during_config, cancelled) in [
            ("config-cancelled", true, true),
            ("config-timed-out", true, false),
            ("session-cancelled", false, true),
            ("session-timed-out", false, false),
        ] {
            let deadline = self.time.deadline_after(Duration::from_secs(20));
            let expiration = Arc::new(FakeClock::at(0));
            let clock = Arc::new(StartupClock {
                time: Arc::clone(&self.time),
                expiration: Arc::clone(&expiration),
                deadline,
            });
            let cancellation = DiscoveryCancellation::new();
            let probe_scope = ScopeId::new(request_id).unwrap();
            let stop = if cancelled {
                StartupStop::Cancel(cancellation.clone())
            } else {
                StartupStop::Expire(expiration, deadline)
            };
            let blocking = Arc::new(InterruptStartup {
                scope: if during_config {
                    probe_scope.clone()
                } else {
                    ScopeId::new(format!("opencode-v2.session.{request_id}")).unwrap()
                },
                stop,
                // In the session phase, allow the info read and create to run before stopping.
                after_create: !during_config,
                requests: AtomicUsize::new(0),
                inner: FakeBlockingWorkService::threaded(),
            });
            let credentials = Arc::new(
                FakeCredentialService::secret(b"fixture-provider-key").with_release_outcome(
                    CleanupOutcome::Failed(SafeDiagnostic::new(
                        "fixture.credential_release_failed",
                        "Fixture credential release failed",
                    )),
                ),
            );
            let services = self
                .services
                .clone()
                .with_time(clock)
                .with_blocking_work(blocking.clone())
                .with_credential(credentials.clone());
            let target =
                OpenCodeOwnedTarget::from_local_host(&self.host, &artifact(), self.root.clone())
                    .unwrap();
            let prepared = prepare_opencode_owned(
                self.preparation(true),
                target,
                OpenCodePreparationProbe::new(probe_scope, deadline, cancellation),
                self.session_input(request_id, true),
                ProviderRecoveryPolicy::ManagedAllowed,
                None,
                &services,
            )
            .unwrap();
            let Err(error) = prepared.open_session(services).await else {
                panic!("{request_id} must fail to open");
            };
            let diagnostic = error.diagnostic();
            assert_eq!(
                diagnostic.code(),
                if cancelled {
                    "swallowtail.opencode.v2.cancelled"
                } else {
                    "swallowtail.opencode.v2.timed_out"
                },
                "{request_id}: {diagnostic}",
            );
            assert!(
                diagnostic
                    .message()
                    .contains("fixture.credential_release_failed")
            );
            credentials.assert_settled(1);
            if !during_config {
                assert_eq!(
                    blocking.requests.load(Ordering::SeqCst),
                    3,
                    "the drained create must be followed by its session deletion"
                );
                assert!(!diagnostic.message().contains("session deletion"));
            }
            assert_no_launch_directory(&self.root);
        }
    }

    async fn callbacks(&self, handle: &mut dyn InteractiveSessionHandle) {
        let png = AttachmentDescriptor::new(
            AttachmentRef::new("fixture-png").unwrap(),
            "image/png",
            AttachmentRole::Input,
        )
        .unwrap();
        let mut turn = handle
            .start_turn(
                TurnRequest::new(
                    RuntimeTurnId::new("callbacks-turn").unwrap(),
                    OperationContent::new("interactive callbacks").unwrap(),
                )
                .with_deadline(self.time.deadline_after(Duration::from_secs(30)))
                .with_attachments([png]),
                self.services.clone(),
            )
            .await
            .unwrap();
        let mut events = turn.take_events().unwrap();
        let terminal = turn.take_terminal_outcome().unwrap();
        let mut exchange = turn.take_callbacks().unwrap();
        let mut requests = exchange.take_requests().unwrap();
        let responder = exchange.responder();
        let permission = requests.next().await.unwrap().unwrap();
        let file = self.owned_workspace.join("approved.txt");
        assert!(!file.exists());
        let response = |answer: &[u8]| {
            CallbackResponse::new(
                permission.callback_id().clone(),
                permission.turn_id().unwrap().clone(),
                CallbackResult::Success(CallbackPayload::new(answer, 1024).unwrap()),
            )
        };
        assert!(
            responder
                .respond(response(br#"{"reply":"always"}"#))
                .await
                .is_err()
        );
        responder
            .respond(response(br#"{"reply":"once"}"#))
            .await
            .unwrap();
        let form = requests.next().await.unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fixture\n");
        let CallbackRequestKind::HarnessUserInput(questions) = form.kind() else {
            panic!("expected an ordered form");
        };
        let questions: Vec<_> = questions.questions().collect();
        assert_eq!(questions.len(), 2);
        let selected = |index: usize, ids: &[&str]| {
            HarnessUserInputAnswer::selected(
                questions[index].id().clone(),
                ids.iter()
                    .map(|id| HarnessQuestionOptionId::new(*id).unwrap()),
                None,
            )
        };
        let answer = HarnessUserInputResponse::new(
            vec![selected(0, &["Blue"]), selected(1, &["Square", "Circle"])],
            32,
            64 * 1024,
        )
        .unwrap();
        responder
            .respond(CallbackResponse::new(
                form.callback_id().clone(),
                form.turn_id().unwrap().clone(),
                CallbackResult::UserInput(answer),
            ))
            .await
            .unwrap();
        let mut usage = Vec::new();
        while let Some(event) = events.next().await {
            if let RuntimeEventKind::ProviderObservation(ProviderObservation::Usage(tokens)) =
                event.unwrap().kind()
            {
                usage.push(*tokens);
            }
        }
        let outcome = terminal.await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].input_tokens(), Some(39));
        assert_eq!(usage[0].output_tokens(), Some(15));
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
    }

    async fn cancel_waiting_retry(&self, session: &mut dyn InteractiveSessionHandle) {
        let request = TurnRequest::new(
            RuntimeTurnId::new("retry-cancel").unwrap(),
            OperationContent::new("retry cancel").unwrap(),
        )
        .with_deadline(self.time.deadline_after(Duration::from_secs(20)));
        let mut turn = session
            .start_turn(request, self.services.clone())
            .await
            .unwrap();
        let terminal = turn.take_terminal_outcome().unwrap();
        let mut events = turn.take_events().unwrap();
        loop {
            let event = events
                .next()
                .await
                .expect("retry record before settlement")
                .unwrap();
            if matches!(
                event.kind(),
                RuntimeEventKind::ProviderObservation(ProviderObservation::ManagedRecovery(
                    ProviderManagedRecoveryObservation::RetryScheduled {
                        after_request: 1,
                        ..
                    }
                ))
            ) {
                break;
            }
        }
        assert_eq!(
            turn.cancellation().request().await.unwrap(),
            CancellationAcknowledgement::Requested
        );
        assert_eq!(terminal.await.status(), &TerminalStatus::Cancelled);
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
    }

    async fn turn(
        &self,
        session: &mut dyn InteractiveSessionHandle,
        text: &str,
    ) -> (TerminalOutcome, Vec<ProviderManagedRecoveryObservation>) {
        self.turn_with_budget(session, text, Duration::from_secs(45))
            .await
    }

    async fn turn_with_budget(
        &self,
        session: &mut dyn InteractiveSessionHandle,
        text: &str,
        wait: Duration,
    ) -> (TerminalOutcome, Vec<ProviderManagedRecoveryObservation>) {
        let request = TurnRequest::new(
            RuntimeTurnId::new(text.replace(' ', "-")).unwrap(),
            OperationContent::new(text).unwrap(),
        )
        .with_deadline(self.time.deadline_after(wait));
        let mut turn = session
            .start_turn(request, self.services.clone())
            .await
            .unwrap();
        let terminal = turn.take_terminal_outcome().unwrap();
        let mut events = turn.take_events().unwrap();
        let mut observed = Vec::new();
        while let Some(event) = events.next().await {
            if let RuntimeEventKind::ProviderObservation(ProviderObservation::ManagedRecovery(
                recovery,
            )) = event.unwrap().kind()
            {
                observed.push(recovery.clone());
            }
        }
        let terminal = terminal.await;
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        (terminal, observed)
    }
}

fn artifact() -> ExecutableRef {
    ExecutableRef::new("fixture-shipped-opencode").unwrap()
}

fn id(value: &str) -> RequestId {
    RequestId::new(value).unwrap()
}

fn nz(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap()
}

fn assert_no_launch_directory(root: &std::path::Path) {
    let leaked = std::fs::read_dir(root).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("opencode-")
    });
    assert!(!leaked, "managed launch directory survived joined close");
}

#[derive(Clone)]
enum StartupStop {
    Cancel(DiscoveryCancellation),
    Expire(Arc<FakeClock>, Deadline),
}

struct StartupClock {
    time: Arc<ThreadServices>,
    expiration: Arc<FakeClock>,
    deadline: Deadline,
}

impl TimeService for StartupClock {
    fn now(&self) -> MonotonicInstant {
        self.time.now().max(self.expiration.now())
    }

    fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
        if deadline == self.deadline {
            self.expiration.wait_until(deadline)
        } else {
            self.time.wait_until(deadline)
        }
    }
}

struct InterruptStartup {
    scope: ScopeId,
    stop: StartupStop,
    after_create: bool,
    requests: AtomicUsize,
    inner: FakeBlockingWorkService,
}

impl BlockingWorkService for InterruptStartup {
    fn run(
        &self,
        scope: ScopeId,
        job: BlockingJob,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        if scope != self.scope
            || self.requests.fetch_add(1, Ordering::SeqCst) != usize::from(self.after_create)
        {
            return self.inner.run(scope, job);
        }
        let stop = self.stop.clone();
        let work = self.after_create.then(|| self.inner.run(scope, job));
        Box::pin(async move {
            if let Some(work) = work {
                work.await?;
            }
            match stop {
                StartupStop::Cancel(cancellation) => {
                    cancellation.request().await?;
                }
                StartupStop::Expire(clock, deadline) => {
                    clock.advance_to(deadline.instant().ticks())
                }
            }
            // Let the outer control race observe the stop before this work settles.
            let mut yielded = false;
            std::future::poll_fn(|context| {
                if yielded {
                    Poll::Ready(())
                } else {
                    yielded = true;
                    context.waker().wake_by_ref();
                    Poll::Pending
                }
            })
            .await;
            Ok(())
        })
    }
}

fn model(owned: bool) -> OpenCodeModelSelection {
    OpenCodeModelSelection::new(
        ModelRouteId::new("fixture-route").unwrap(),
        ModelRouteRevision::new("fixture-route-one").unwrap(),
        ProviderId::new("fixture").unwrap(),
        ModelId::new(if owned { "fixture-model" } else { "coder" }).unwrap(),
    )
}

fn target(owned: bool) -> InstanceTargetRef {
    InstanceTargetRef::new(if owned {
        "fixture-provider"
    } else {
        "fixture-loopback-gateway"
    })
    .unwrap()
}

fn audience(owned: bool) -> EndpointAudience {
    EndpointAudience::new(if owned {
        "fixture-provider-audience"
    } else {
        "fixture-opencode"
    })
    .unwrap()
}

fn credential(owned: bool) -> CredentialRef {
    CredentialRef::new(if owned {
        "fixture-api-key"
    } else {
        "fixture-delegated"
    })
    .unwrap()
}
