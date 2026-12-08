use super::test_services::ThreadServices;
use crate::{
    OpenCodeCatalogueProfileInput, OpenCodeModelSelection, OpenCodePreparationInput,
    OpenCodePreparationProbe, OpenCodePreparedIntegration, OpenCodeRunProfileInput,
    OpenCodeSessionCatalogueInput, OpenCodeSessionHistoryInput, OpenCodeSessionManagementInput,
    OpenCodeSessionProfileInput, OpenCodeSessionReconciliationInput, prepare_opencode_attached,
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
        let fixture = Fixture::new().await;
        let models = fixture
            .prepared
            .prepare_catalogue(OpenCodeCatalogueProfileInput::new(id("models")))
            .unwrap()
            .list_models(fixture.services.clone())
            .await
            .unwrap();
        assert!(
            models
                .iter()
                .any(|model| { model.id().as_str() == "coder" && model.metadata().is_default() })
        );
        assert!(
            fixture
                .prepared
                .prepare_run(OpenCodeRunProfileInput::new(
                    id("structured"),
                    model(),
                    OperationContent::new("unused").unwrap(),
                    fixture.resource.clone(),
                ))
                .is_err()
        );
        fixture.callbacks_and_import().await;
        fixture.cancel_and_detach().await;
    });
}

struct Fixture {
    prepared: OpenCodePreparedIntegration,
    services: HostServices,
    time: Arc<ThreadServices>,
    resource: WorkingResourceRef,
    root: PathBuf,
    workspace: PathBuf,
}

impl Fixture {
    async fn new() -> Self {
        let endpoint = std::env::var("SWALLOWTAIL_OPENCODE_FIXTURE_ENDPOINT").unwrap();
        let root = PathBuf::from(std::env::var_os("SWALLOWTAIL_OPENCODE_FIXTURE_ROOT").unwrap());
        let workspace =
            PathBuf::from(std::env::var_os("SWALLOWTAIL_OPENCODE_FIXTURE_WORKSPACE").unwrap());
        let image = root.join("input.png");
        std::fs::write(
            &image,
            STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGMwTttNEmIY1TCqYfhqAAA5iFQQhjEH+wAAAABJRU5ErkJggg==").unwrap(),
        ).unwrap();
        let resource = WorkingResourceRef::new("fixture-resource").unwrap();
        let host_id = ExecutionHostId::new("fixture-host").unwrap();
        let target = InstanceTargetRef::new("fixture-loopback-gateway").unwrap();
        let audience = EndpointAudience::new("fixture-opencode").unwrap();
        let credential = CredentialRef::new("fixture-delegated").unwrap();
        let profile_id = AccessProfileId::new("fixture-profile").unwrap();
        let authority = SupportAuthority::IntegrationMaintainerSupported;
        let profile = AccessProfile::new(
            profile_id.clone(),
            CredentialMechanism::ProviderSpecific(
                ExtensionNamespace::new("opencode/delegated-auth").unwrap(),
            ),
            EntitlementMetering::Unknown,
            audience.clone(),
            authority,
        )
        .with_credential_reference(credential.clone());
        let status = AccessStatus::new(
            profile_id,
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            authority,
        );
        let host = Arc::new(
            LocalProcessHost::builder(LocalProcessLimits::default())
                .approve_endpoint(
                    EndpointRef::from_instance_target(&target),
                    audience.clone(),
                    endpoint,
                )
                .approve_delegated_credential(credential, audience)
                .approve_working_resource(resource.clone(), &workspace)
                .approve_attachment(AttachmentRef::new("fixture-png").unwrap(), image)
                .build(),
        );
        let time = Arc::new(ThreadServices::new());
        let services = HostServices::new(host_id.clone())
            .with_network(host.clone())
            .with_credential(host.clone())
            .with_working_resource(host.clone())
            .with_attachment(host)
            .with_time(time.clone())
            .with_task(time.clone())
            .with_blocking_work(time.clone());
        let prepared = prepare_opencode_attached(
            OpenCodePreparationInput::new(
                ConfiguredInstanceId::new("fixture-opencode").unwrap(),
                InstanceRevision::new("rev-one").unwrap(),
                host_id,
                target,
                profile,
                PreparedAccessEvidence::caller_asserted(status),
            ),
            OpenCodePreparationProbe::new(
                ScopeId::new("shipped-attach").unwrap(),
                time.deadline_after(Duration::from_secs(10)),
                DiscoveryCancellation::new(),
            ),
            services.clone(),
        )
        .await
        .unwrap();
        assert_eq!(prepared.server().binding().version().as_str(), "2.4.5");
        assert!(prepared.server().is_qualified());
        Self {
            prepared,
            services,
            time,
            resource,
            root,
            workspace,
        }
    }

    fn session(&self, id: &str) -> OpenCodeSessionProfileInput {
        OpenCodeSessionProfileInput::new(
            RequestId::new(id).unwrap(),
            model(),
            self.resource.clone(),
        )
    }

    fn close_request(&self) -> SessionCleanupRequest {
        SessionCleanupRequest::new(self.time.deadline_after(Duration::from_secs(10)))
    }

    async fn callbacks_and_import(&self) {
        let callbacks = self
            .prepared
            .prepare_session(
                self.session("interactive")
                    .with_provider_callbacks()
                    .with_image_attachments(),
            )
            .unwrap();
        let mut handle = callbacks.open_session(self.services.clone()).await.unwrap();
        let png = AttachmentDescriptor::new(
            AttachmentRef::new("fixture-png").unwrap(),
            "image/png",
            AttachmentRole::Input,
        )
        .unwrap();
        let mut turn = handle
            .start_turn(
                self.turn("callbacks-turn", "interactive callbacks")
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
        let expected_session = handle.provider_session_ref().unwrap().clone();
        let callback_binding = handle.resume_binding().unwrap().clone();
        let management = handle.management_binding().unwrap().clone();
        assert_eq!(
            handle
                .close(self.close_request(), self.services.clone())
                .await,
            CleanupOutcome::Clean
        );

        let browse = self
            .prepared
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
            assert_eq!(
                browse
                    .list_page(next, self.services.clone())
                    .await
                    .unwrap()
                    .candidates()
                    .len(),
                0
            );
        }
        let imported = self
            .prepared
            .prepare_session_import(&browse, candidate, self.session("import"))
            .unwrap()
            .import_session(self.services.clone())
            .await
            .unwrap();
        assert_eq!(imported.binding().provider_session_ref(), &expected_session);
        let history = self
            .prepared
            .prepare_session_history(OpenCodeSessionHistoryInput::new(
                id("history"),
                ProviderSessionHistoryId::new("fixture-history").unwrap(),
                model(),
                imported.binding().clone(),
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
        let request = history.older_page_request(id("older"), cursor).unwrap();
        let older = history.page(request, self.services.clone()).await.unwrap();
        assert!(
            older
                .items()
                .all(|item| item.sequence() < newest.sequence())
        );

        let detached = self
            .prepared
            .prepare_session(
                self.session("imported-detachment")
                    .with_active_turn_detachment(),
            )
            .unwrap();
        let refused = detached
            .resume_session(
                id("incompatible-resume"),
                imported.binding().clone(),
                self.services.clone(),
            )
            .unwrap()
            .await
            .err()
            .expect("imported callback session must reject callback-free resume");
        assert_eq!(
            refused.diagnostic().code(),
            "swallowtail.opencode.v2.session_permissions_mismatch"
        );
        let refused = detached
            .load_session(
                id("incompatible-load"),
                imported.binding().clone(),
                self.services.clone(),
            )
            .unwrap()
            .await
            .err()
            .expect("load must also reject the incompatible interactive posture");
        assert_eq!(
            refused.diagnostic().code(),
            "swallowtail.opencode.v2.session_permissions_mismatch"
        );
        let loaded = callbacks
            .load_session(id("load"), callback_binding.clone(), self.services.clone())
            .unwrap()
            .await
            .unwrap();
        assert!(loaded.replay().any(|item| {
            item.content()
                .is_some_and(|content| content.as_str().contains("interactive callbacks"))
        }));
        let (_, loaded_handle) = loaded.into_parts();
        loaded_handle
            .close(self.close_request(), self.services.clone())
            .await;
        let resumed = callbacks
            .resume_session(id("resume"), callback_binding, self.services.clone())
            .unwrap()
            .await
            .unwrap();
        assert_eq!(resumed.provider_session_ref(), Some(&expected_session));
        resumed
            .close(self.close_request(), self.services.clone())
            .await;
        self.delete(management).await;
    }

    async fn cancel_and_detach(&self) {
        let profile = self
            .prepared
            .prepare_session(self.session("continuity").with_active_turn_detachment())
            .unwrap();
        let mut session = profile.open_session(self.services.clone()).await.unwrap();
        let binding = session.resume_binding().unwrap().clone();
        let management = session.management_binding().unwrap().clone();

        let mut turn = session
            .start_turn(self.turn("cancel-turn", "cancel"), self.services.clone())
            .await
            .unwrap();
        let _events = wait_delta(&mut *turn).await;
        let refused = self
            .prepared
            .prepare_delete_session(OpenCodeSessionManagementInput::new(
                id("active-delete"),
                management.clone(),
            ))
            .unwrap()
            .execute(self.services.clone())
            .await
            .unwrap();
        assert_eq!(refused.effect().affected_scope(), None);
        turn.cancellation().request().await.unwrap();
        std::fs::write(self.root.join("release-cancel"), "").unwrap();
        assert_eq!(
            turn.take_terminal_outcome().unwrap().await.status(),
            &TerminalStatus::Cancelled
        );
        turn.close().await;
        assert_eq!(
            session
                .close(self.close_request(), self.services.clone())
                .await,
            CleanupOutcome::Clean
        );
        let mut session = profile
            .resume_session(id("resume-detach"), binding.clone(), self.services.clone())
            .unwrap()
            .await
            .unwrap();

        let mut turn = session
            .start_turn(self.turn("detach-turn", "detach"), self.services.clone())
            .await
            .unwrap();
        let _events = wait_delta(&mut *turn).await;
        assert!(turn.take_callbacks().is_none());
        let native_turn = turn.provider_turn_ref().unwrap().clone();
        turn.detachment().unwrap().request().await.unwrap();
        assert_eq!(
            turn.take_terminal_outcome().unwrap().await.status(),
            &TerminalStatus::Detached
        );
        turn.close().await;
        session
            .close(self.close_request(), self.services.clone())
            .await;
        let reconciler = self
            .prepared
            .prepare_session_reconciliation(
                OpenCodeSessionReconciliationInput::new(
                    id("reconcile"),
                    model(),
                    binding,
                    RuntimeTurnId::new("detach-turn").unwrap(),
                    ProviderSessionReconciliationBounds::new(
                        nz(64),
                        NonZeroU64::new(65536).unwrap(),
                    ),
                )
                .with_provider_turn_ref(native_turn),
            )
            .unwrap();
        let active = self
            .wait_for_reconciliation(&reconciler, InterruptedTurnState::Active)
            .await;
        assert_eq!(active.state(), InterruptedTurnState::Active);
        std::fs::write(self.root.join("release-detach"), "").unwrap();
        let settled = self
            .wait_for_reconciliation(&reconciler, InterruptedTurnState::Completed)
            .await;
        assert_eq!(
            settled.attribution(),
            InterruptedTurnAttribution::ExactProviderTurn
        );
        self.delete(management).await;
    }

    async fn wait_for_reconciliation(
        &self,
        reconciler: &crate::OpenCodePreparedSessionReconciliation,
        expected: InterruptedTurnState,
    ) -> ProviderSessionReconciliationOutcome {
        for _ in 0..100 {
            match reconciler.reconcile(self.services.clone()).await {
                Ok(observation) if observation.state() == expected => return observation,
                Ok(_) => {}
                Err(error)
                    if error.diagnostic().code()
                        == "swallowtail.opencode.v2.reconciliation_snapshot_changed" => {}
                Err(error) => panic!("reconciliation failed: {error:?}"),
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("remote detached turn did not reach {expected:?}");
    }

    async fn delete(&self, binding: ProviderSessionManagementBinding) {
        let outcome = self
            .prepared
            .prepare_delete_session(OpenCodeSessionManagementInput::new(id("delete"), binding))
            .unwrap()
            .execute(self.services.clone())
            .await
            .unwrap();
        assert_eq!(
            outcome.effect().affected_scope(),
            Some(ProviderSessionAffectedScope::ProviderDefinedDescendants)
        );
    }

    fn turn(&self, id: &str, text: &str) -> TurnRequest {
        TurnRequest::new(
            RuntimeTurnId::new(id).unwrap(),
            OperationContent::new(text).unwrap(),
        )
        .with_deadline(self.time.deadline_after(Duration::from_secs(15)))
    }
}

async fn wait_delta(turn: &mut dyn TurnHandle) -> BoxEventStream {
    let mut events = turn.take_events().unwrap();
    while let Some(event) = events.next().await {
        if matches!(event.unwrap().kind(), RuntimeEventKind::OutputDelta) {
            return events;
        }
    }
    panic!("expected a live provider delta");
}

fn model() -> OpenCodeModelSelection {
    OpenCodeModelSelection::new(
        ModelRouteId::new("fixture-route").unwrap(),
        ModelRouteRevision::new("rev-one").unwrap(),
        ProviderId::new("fixture").unwrap(),
        ModelId::new("coder").unwrap(),
    )
}

fn id(value: &str) -> RequestId {
    RequestId::new(value).unwrap()
}

fn nz(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap()
}
