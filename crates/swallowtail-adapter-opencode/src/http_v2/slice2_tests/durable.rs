use super::super::test_services::ThreadServices;
use super::server::{V2ServerState, V2TestServer, v2_event};
use super::{close_session_req, test_request_id, test_scope, turn_request};
use crate::{
    OpenCodeModelSelection, OpenCodeOwnedPreparedSession, OpenCodeOwnedTarget,
    OpenCodePreparationInput, OpenCodePreparationProbe, OpenCodeSessionCatalogueInput,
    OpenCodeSessionProfileInput, OpenCodeSessionReconciliationInput, prepare_opencode_attached,
    prepare_opencode_owned,
};
use futures_executor::block_on;
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use std::fs;
use std::num::{NonZeroU32, NonZeroU64};
use std::os::unix::fs::DirBuilderExt as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use swallowtail_core::*;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::*;
use swallowtail_testkit::{FakeBlockingWorkService, FakeTaskService, ScratchDir};
use swallowtail_transport_http::{HttpRequest, HttpTransport, Method, SecretHeader};

const SESSION: &str = "ses_created";
const BINDING_MISMATCH: &str = "swallowtail.opencode.managed.durable_binding_mismatch";

struct Fixture {
    server: V2TestServer,
    host: LocalProcessHost,
    services: HostServices,
    time: Arc<ThreadServices>,
    root: PathBuf,
    store_root: PathBuf,
    workspace: PathBuf,
    store: DurableStoreIdentity,
    _scratch: ScratchDir,
}

impl Fixture {
    async fn new() -> Self {
        let scratch = ScratchDir::new("opencode-durable");
        let root = scratch.path().canonicalize().unwrap();
        let store_root = root.join("store");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&store_root)
            .unwrap();
        let workspace = root.join("workspace");
        fs::create_dir(&workspace).unwrap();
        let server = V2TestServer::start(V2ServerState::default());
        fs::write(
            workspace.join("fake-endpoint"),
            format!("{}\n", server.endpoint()),
        )
        .unwrap();
        let executable = ExecutableRef::new("store-approval").unwrap();
        let host = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_executable(executable.clone(), "/bin/sleep")
            .approve_durable_store(instance(), &store_root, executable)
            .unwrap()
            .approve_working_resource(resource(), &workspace)
            .approve_endpoint(endpoint(false), audience(false), server.endpoint())
            .approve_endpoint(endpoint(true), audience(true), server.endpoint())
            .approve_delegated_credential(credential(false), audience(false))
            .approve_secret_credential(credential(true), audience(true), b"fixture-upstream-key")
            .build();
        let store = host.open(instance()).await.unwrap();
        let shared = Arc::new(host.clone());
        let time = Arc::new(ThreadServices::new());
        let services = HostServices::new(ExecutionHostId::new("durable-fixture").unwrap())
            .with_network(shared.clone())
            .with_working_resource(shared.clone())
            .with_credential(shared)
            .with_task(Arc::new(FakeTaskService::threaded()))
            .with_blocking_work(Arc::new(FakeBlockingWorkService::threaded()))
            .with_time(time.clone());
        Self {
            server,
            host,
            services,
            time,
            root,
            store_root,
            workspace,
            store,
            _scratch: scratch,
        }
    }

    fn preparation(&self, owned: bool, revision: &str) -> OpenCodePreparationInput {
        let profile_id = AccessProfileId::new(if owned { "owned" } else { "attached" }).unwrap();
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
        let access = PreparedAccessEvidence::caller_asserted(AccessStatus::new(
            profile_id,
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            authority,
        ));
        OpenCodePreparationInput::new(
            instance(),
            InstanceRevision::new(revision).unwrap(),
            self.services.execution_host_id().clone(),
            InstanceTargetRef::new(endpoint(owned).as_host_value()).unwrap(),
            profile,
            access,
        )
    }

    fn probe(&self, name: &str) -> OpenCodePreparationProbe {
        OpenCodePreparationProbe::new(
            test_scope(name),
            self.time.deadline_after(Duration::from_secs(10)),
            DiscoveryCancellation::new(),
        )
    }

    fn prepare(
        &self,
        name: &str,
        revision: &str,
        resource: WorkingResourceRef,
        store: DurableStoreIdentity,
    ) -> OpenCodeOwnedPreparedSession {
        let target = OpenCodeOwnedTarget::fake_artifact(self.root.clone())
            .unwrap()
            .with_durable_store(self.store_root.clone(), store)
            .unwrap();
        prepare_opencode_owned(
            self.preparation(true, revision),
            target,
            self.probe(name),
            session_input(name, resource),
            ProviderRecoveryPolicy::ManagedAllowed,
            NonZeroU32::new(1),
            &self.services,
        )
        .unwrap()
    }

    fn normal(&self, name: &str) -> OpenCodeOwnedPreparedSession {
        self.prepare(name, "one", resource(), self.store.clone())
    }

    fn restore(
        &self,
        prepared: OpenCodeOwnedPreparedSession,
        binding: SessionResumeBinding,
    ) -> Result<PreparedSettledSessionRestoration, PreparationFailure> {
        prepared.prepare_settled_session_restoration(
            OpenCodeSessionReconciliationInput::new(
                test_request_id("observe-durable"),
                model(),
                binding,
                RuntimeTurnId::new("previous-turn").unwrap(),
                ProviderSessionReconciliationBounds::new(
                    NonZeroU32::MIN,
                    NonZeroU64::new(4096).unwrap(),
                ),
            ),
            self.probe("observe-durable"),
            &self.services,
        )
    }

    fn launch_file(&self, name: &str) -> String {
        let roots: Vec<_> = fs::read_dir(&self.root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("opencode-")
            })
            .collect();
        assert_eq!(roots.len(), 1, "exactly one server launch holds custody");
        fs::read_to_string(roots[0].join("tmp").join(name)).unwrap()
    }
}

#[test]
fn durable_owned_facade_observes_loads_and_continues_with_the_same_store_and_budget() {
    block_on(async {
        let fixture = Fixture::new().await;
        let original = fixture.normal("open-durable");
        let plan = original.plan().clone();
        let session = original
            .open_session(fixture.services.clone())
            .await
            .unwrap();
        let home = PathBuf::from(fixture.launch_file("store").trim());
        assert!(home.starts_with(&fixture.store_root));
        let persisted = session
            .resume_binding()
            .unwrap()
            .export_persisted(&plan)
            .unwrap();
        fixture.server.with_state(|state| {
            state.messages.insert(
                SESSION.to_owned(),
                vec![
                    json!({"type":"user","id":"msg_second","time":{"created":11},"text":"second"}),
                    json!({"type":"user","id":"msg_first","time":{"created":10},"text":"first"}),
                ],
            );
        });
        assert_eq!(
            session
                .close(close_session_req(), fixture.services.clone())
                .await,
            CleanupOutcome::Clean
        );
        assert_eq!(
            fs::read_to_string(home.join("fixture-entry")).unwrap(),
            "started\n"
        );
        let before = fixture.server.requests().len();

        let prepared = fixture.normal("load-durable");
        let binding = SessionResumeBinding::restore_persisted(
            &persisted,
            prepared.plan(),
            &resource(),
            prepared
                .plan()
                .requirements()
                .session_access_policy()
                .unwrap(),
        )
        .unwrap();
        let restoration = fixture.restore(prepared, binding).unwrap();
        assert_eq!(
            restoration.attachment_kind(),
            SettledSessionAttachmentKind::Load
        );
        let SettledSessionRestorationOutcome::Attached(result) =
            restoration.restore(fixture.services.clone()).await.unwrap()
        else {
            panic!("expected the settled session to attach");
        };
        let (observed, SettledSessionAttachment::Loaded(loaded)) = result.into_parts() else {
            panic!("expected a new bounded load");
        };
        assert_eq!(observed.state(), InterruptedTurnState::InactiveUnresolved);
        assert_eq!(observed.replay().len(), 1);
        assert!(!observed.replay_complete());
        let (replay, mut session) = loaded.into_parts();
        assert_eq!(replay.len(), 2);
        assert_eq!(replay[0].content().unwrap().as_str(), "first");
        assert_eq!(replay[1].content().unwrap().as_str(), "second");
        assert_eq!(
            session.provider_session_ref().unwrap().as_provider_value(),
            SESSION
        );
        assert_eq!(
            fixture.host.open(instance()).await.unwrap_err(),
            DurableStoreError::InUse
        );
        assert_eq!(
            fs::read_to_string(home.join("fixture-entry")).unwrap(),
            "started\nstarted\n"
        );
        let requests = fixture.server.requests();
        assert!(
            requests[before..]
                .iter()
                .all(|(line, _)| line.starts_with("GET "))
        );
        assert_eq!(
            requests[before..]
                .iter()
                .filter(|(line, _)| line.starts_with("GET /api/session/ses_created/message"))
                .count(),
            2
        );

        let mut turn = session
            .start_turn(
                turn_request("continue-durable", "Continue")
                    .with_deadline(fixture.time.deadline_after(Duration::from_secs(5))),
                fixture.services.clone(),
            )
            .await
            .unwrap();
        let config: Value = serde_json::from_str(&fixture.launch_file("gateway.json")).unwrap();
        let gateway = &config["providers"]["fixture"]["settings"];
        let url = gateway["baseURL"]
            .as_str()
            .unwrap()
            .strip_suffix("/v1")
            .unwrap();
        let key =
            SecretHeader::bearer(gateway["apiKey"].as_str().unwrap().as_bytes().to_vec()).unwrap();
        for expected_status in [200, 400] {
            let response = HttpTransport::new()
                .execute(
                    test_scope("durable-model"),
                    url,
                    HttpRequest::new(Method::Post, "/v1/chat/completions")
                        .with_secret_header(key.clone())
                        .with_body(br#"{"model":"fixture-model","stream":true}"#.to_vec()),
                    &fixture.services,
                    Arc::new(AtomicBool::new(false)),
                )
                .await
                .unwrap();
            assert_eq!(response.status, expected_status);
        }
        assert_eq!(
            fixture
                .server
                .requests()
                .iter()
                .filter(|(line, _)| line == "POST /v1/chat/completions")
                .count(),
            1
        );
        assert!(
            fixture
                .server
                .requests()
                .iter()
                .any(|(line, _)| line.starts_with("POST /api/session/ses_created/prompt"))
        );
        fixture.server.with_state(|state| {
            state.active.remove(SESSION);
        });
        fixture.server.push_event(v2_event(
            "session.inbox.delivered",
            json!({
                "sessionID":SESSION, "inboxID":turn.provider_turn_ref().unwrap().as_provider_value()
            }),
        ));
        fixture.server.push_event(v2_event(
            "session.execution.failed",
            json!({
                "sessionID":SESSION,
                "error":{"type":"api_error","message":"gateway budget refused the request"}
            }),
        ));
        let mut events = turn.take_events().unwrap();
        while events.next().await.is_some() {}
        let terminal = turn.take_terminal_outcome().unwrap().await;
        assert!(
            matches!(terminal.status(), TerminalStatus::ProviderFailed(error)
            if error.code() == "swallowtail.opencode.managed.budget_exhausted")
        );
        assert_eq!(turn.close().await, CleanupOutcome::Clean);
        assert_eq!(
            session
                .close(close_session_req(), fixture.services.clone())
                .await,
            CleanupOutcome::Clean
        );
        assert_eq!(fixture.host.open(instance()).await.unwrap(), fixture.store);
    });
}

#[test]
fn durable_owned_facade_refuses_wrong_session_resource_binding_predecessor_and_import() {
    block_on(async {
        let fixture = Fixture::new().await;
        let session = fixture
            .normal("predecessor")
            .open_session(fixture.services.clone())
            .await
            .unwrap();
        let binding = session.resume_binding().unwrap().clone();
        let before = fixture.server.requests().len();
        let prepared = fixture.normal("held-store");
        assert_reconciliation_failure(
            fixture
                .restore(prepared, binding.clone())
                .unwrap()
                .restore(fixture.services.clone())
                .await,
            "swallowtail.durable_store.in_use",
        );
        assert_eq!(
            fixture.server.requests().len(),
            before,
            "custody refusal must precede HTTP"
        );
        assert_eq!(
            session
                .close(close_session_req(), fixture.services.clone())
                .await,
            CleanupOutcome::Clean
        );

        let wrong_resource = fixture.prepare(
            "wrong-resource",
            "one",
            WorkingResourceRef::new("elsewhere").unwrap(),
            fixture.store.clone(),
        );
        let wrong_revision =
            fixture.prepare("wrong-revision", "two", resource(), fixture.store.clone());
        for prepared in [wrong_resource, wrong_revision] {
            assert_preparation_refusal(fixture.restore(prepared, binding.clone()));
        }
        assert_eq!(
            fixture.server.requests().len(),
            before,
            "binding drift must precede HTTP"
        );

        let wrong_session = fixture.normal("wrong-session");
        let absent = SessionResumeBinding::new(
            wrong_session.plan(),
            SessionRef::new("ses_missing").unwrap(),
            resource(),
            binding.access_policy().clone(),
        );
        assert_reconciliation_failure(
            fixture
                .restore(wrong_session, absent)
                .unwrap()
                .restore(fixture.services.clone())
                .await,
            "swallowtail.opencode.v2.read_failed",
        );
        fixture.server.with_state(|state| {
            state.sessions.get_mut(SESSION).unwrap().directory = "/different".to_owned()
        });
        assert_reconciliation_failure(
            fixture
                .restore(fixture.normal("wrong-location"), binding.clone())
                .unwrap()
                .restore(fixture.services.clone())
                .await,
            "swallowtail.opencode.v2.binding_mismatch",
        );
        fixture.server.with_state(|state| {
            state.sessions.get_mut(SESSION).unwrap().directory =
                fixture.workspace.to_str().unwrap().to_owned()
        });

        let attached = prepare_opencode_attached(
            fixture.preparation(false, "one"),
            fixture.probe("import"),
            fixture.services.clone(),
        )
        .await
        .unwrap();
        let catalogue = attached
            .prepare_session_catalogue(OpenCodeSessionCatalogueInput::new(
                test_request_id("catalogue"),
                ProviderSessionCatalogueId::new("external").unwrap(),
                resource(),
                ProviderSessionCatalogueBounds::new(
                    NonZeroU32::MIN,
                    NonZeroU32::MIN,
                    NonZeroU32::new(4096).unwrap(),
                    NonZeroU32::new(4096).unwrap(),
                    NonZeroU32::new(256).unwrap(),
                )
                .unwrap(),
            ))
            .unwrap();
        let page = catalogue
            .list_sessions(fixture.services.clone())
            .await
            .unwrap();
        let candidate = page.candidates().next().unwrap().clone();
        let imported = attached
            .prepare_session_import(&catalogue, candidate, session_input("imported", resource()))
            .unwrap()
            .import_session(fixture.services.clone())
            .await
            .unwrap();
        let prepared = fixture.normal("imported-refusal");
        let imported = imported
            .binding()
            .clone()
            .accepted_by(prepared.plan())
            .unwrap();
        assert_eq!(
            imported.origin(),
            ProviderSessionBindingOrigin::ExplicitlyImported
        );
        assert!(imported.export_persisted(prepared.plan()).is_ok());
        assert_preparation_refusal(fixture.restore(prepared, imported));

        fixture
            .host
            .durable_store_deletion()
            .delete(fixture.store.clone())
            .await
            .unwrap();
        let replacement = fixture.host.open(instance()).await.unwrap();
        assert_ne!(replacement, fixture.store);
        assert_preparation_refusal(fixture.restore(
            fixture.prepare("different-generation", "one", resource(), replacement),
            binding.clone(),
        ));
        assert_reconciliation_failure(
            fixture
                .restore(fixture.normal("stale-store"), binding)
                .unwrap()
                .restore(fixture.services.clone())
                .await,
            "swallowtail.durable_store.stale_generation",
        );
        assert!(
            fixture.server.requests()[before..]
                .iter()
                .all(|(line, _)| line.starts_with("GET "))
        );
    });
}

fn assert_preparation_refusal(
    result: Result<PreparedSettledSessionRestoration, PreparationFailure>,
) {
    let error = result.err().expect("preparation must refuse");
    assert_eq!(error.diagnostic().safe().code(), BINDING_MISMATCH);
}

fn assert_reconciliation_failure(
    result: Result<SettledSessionRestorationOutcome, SettledSessionRestorationFailure>,
    code: &str,
) {
    let Some(SettledSessionRestorationFailure::Reconciliation(error)) = result.err() else {
        panic!("reconciliation must fail with {code}");
    };
    assert_eq!(error.diagnostic().code(), code);
}

fn session_input(name: &str, resource: WorkingResourceRef) -> OpenCodeSessionProfileInput {
    OpenCodeSessionProfileInput::new(test_request_id(name), model(), resource)
}

fn model() -> OpenCodeModelSelection {
    OpenCodeModelSelection::new(
        ModelRouteId::new("fixture-route").unwrap(),
        ModelRouteRevision::new("one").unwrap(),
        ProviderId::new("fixture").unwrap(),
        ModelId::new("fixture-model").unwrap(),
    )
}

fn instance() -> ConfiguredInstanceId {
    ConfiguredInstanceId::new("fixture-durable").unwrap()
}

fn resource() -> WorkingResourceRef {
    WorkingResourceRef::new("fixture-resource").unwrap()
}

fn endpoint(owned: bool) -> EndpointRef {
    EndpointRef::new(if owned { "model" } else { "external" }).unwrap()
}

fn audience(owned: bool) -> EndpointAudience {
    EndpointAudience::new(if owned {
        "model-audience"
    } else {
        "external-audience"
    })
    .unwrap()
}

fn credential(owned: bool) -> CredentialRef {
    CredentialRef::new(if owned {
        "model-secret"
    } else {
        "external-lease"
    })
    .unwrap()
}
