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
use std::time::Duration;
use swallowtail_core::*;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::*;

#[test]
#[ignore = "requires the digest-checked OpenCode binary and the loopback proof harness"]
fn prepared_route_on_exact_binary() {
    block_on(async {
        let fixture = Fixture::new();
        crate::managed::prove_gateway_egress(&fixture.root);
        fixture.exercise_attached_roles().await;
        fixture.exercise_managed_retry().await;
    });
}

struct Fixture {
    host: LocalProcessHost,
    services: HostServices,
    time: Arc<ThreadServices>,
    resource: WorkingResourceRef,
    workspace: PathBuf,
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
        let executable = std::env::var_os("SWALLOWTAIL_OPENCODE_V2_EXECUTABLE").unwrap();
        let version = std::env::var("SWALLOWTAIL_OPENCODE_FIXTURE_VERSION").unwrap();
        let image = root.join("fixture-input.png");
        std::fs::write(
            &image,
            STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGMwTttNEmIY1TCqYfhqAAA5iFQQhjEH+wAAAABJRU5ErkJggg==").unwrap(),
        ).unwrap();
        let resource = WorkingResourceRef::new("fixture-resource").unwrap();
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
            .with_blocking_work(Arc::new(
                swallowtail_testkit::FakeBlockingWorkService::threaded(),
            ));
        Self {
            host,
            services,
            time,
            resource,
            workspace,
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
        OpenCodeSessionProfileInput::new(id(name), model(owned), self.resource.clone())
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
        // OpenCode's project-config discovery would otherwise re-enable the title agent.
        let project = self.workspace.join("opencode.json");
        let original = std::fs::read(&project).unwrap();
        std::fs::write(&project, br#"{"agents":{"title":{"disabled":false}}}"#).unwrap();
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
        let leaked = std::fs::read_dir(&self.root).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("opencode-")
        });
        assert!(!leaked, "managed launch directory survived joined close");
        std::fs::write(project, original).unwrap();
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
        let file = self.workspace.join("approved.txt");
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
