use super::replay::ReplayRequest;
use super::{Attachment, ReadControl};
use crate::OPENCODE_BASELINE_VERSION;
use futures_executor::block_on;
use serde_json::json;
use std::num::NonZeroU32;
use std::sync::Arc;
use swallowtail_core::*;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::*;

#[path = "../../tests/http_support/mod.rs"]
pub(super) mod http_support;

use super::test_services::ThreadServices;
use http_support::{FixtureServer, ReadFixture, StreamFixture};

const DIRECTORY: &str = "/fixture/workspace";

struct Fixture {
    server: FixtureServer,
    catalogue: ProviderSessionCataloguePlan,
    import: PreflightPlan,
    history: PreflightPlan,
    services: HostServices,
    resource: WorkingResourceRef,
}

impl Fixture {
    fn new(mode: ReadFixture) -> Self {
        let server = FixtureServer::start(StreamFixture::OpenCodeV2Read(mode));
        let (catalogue, import, history, services, resource) =
            fixture_plans(server.endpoint(), DIRECTORY);
        Self {
            server,
            catalogue,
            import,
            history,
            services,
            resource,
        }
    }

    async fn probe(&self) -> Attachment {
        Attachment::probe(
            self.catalogue.preflight().clone(),
            scope("probe"),
            &self.services,
            ReadControl::default(),
        )
        .await
        .expect("fixture reports the exact v2 version")
    }

    async fn models(
        &self,
        attachment: &Attachment,
    ) -> Result<super::models::ModelCatalogue, RuntimeFailure> {
        attachment
            .models(
                self.catalogue.preflight(),
                &self.resource,
                scope("models"),
                &self.services,
                ReadControl::default(),
            )
            .await
    }

    async fn first_page(
        &self,
        attachment: &Attachment,
    ) -> Result<ProviderSessionCatalogueOutcome, ProviderSessionOperationFailure> {
        let request =
            ProviderSessionCatalogueRequest::from_plan(request("list"), &self.catalogue, None)
                .expect("first-page request");
        attachment
            .list_sessions(&self.catalogue, &request, &self.services)
            .await
    }

    async fn import(
        &self,
        attachment: &Attachment,
        page: &ProviderSessionCatalogueOutcome,
    ) -> Result<ProviderSessionImportOutcome, ProviderSessionOperationFailure> {
        let candidate = page.candidates().next().expect("fixture candidate").clone();
        let session =
            SessionPlanAgreement::from_plan(&self.import).expect("exact import agreement");
        let plan = ProviderSessionImportPlan::new(
            self.import.clone(),
            self.catalogue.clone(),
            ProviderSessionImportAgreement::new(candidate, self.resource.clone(), session, None),
        )
        .expect("import plan for an eligible candidate");
        let request = ProviderSessionImportRequest::from_plan(request("import"), &plan)
            .expect("import request");
        attachment
            .import_session(&plan, &request, &self.services)
            .await
    }

    fn replay<'a>(&'a self, imported: &'a ProviderSessionImportOutcome) -> ReplayRequest<'a> {
        ReplayRequest {
            plan: &self.import,
            binding: imported.binding(),
            resource: &self.resource,
            scope: scope("replay"),
            control: ReadControl::default(),
        }
    }
}

#[test]
fn v2_reads_emit_an_exact_binding_and_load_bounded_chronological_replay() {
    block_on(async {
        let mut fixture = Fixture::new(ReadFixture::Normal);
        let attachment = fixture.probe().await;
        assert_eq!(fixture.server.requests(), ["GET /api/info HTTP/1.1"]);

        let models = fixture
            .models(&attachment)
            .await
            .expect("consistent model snapshot");
        assert_eq!(
            models.entries().len(),
            1,
            "only enabled chat models are offered"
        );
        let model = models.entries().next().expect("fixture model");
        assert!(model.metadata().is_default());
        let provider = ProviderId::new("fixture").unwrap();
        let id = ModelId::new("fixture-model").unwrap();
        let selected = models.select(&provider, &id, Some("deep-review")).unwrap();
        assert_eq!(
            serde_json::to_value(selected).unwrap(),
            json!({"id":"fixture-model","providerID":"fixture","variant":"deep-review"})
        );
        assert!(models.select(&provider, &id, Some("DEEP-REVIEW")).is_err());

        let first = fixture.first_page(&attachment).await.unwrap();
        let cursor = first.next_cursor().unwrap().clone();
        assert!(!format!("{cursor:?}").contains("catalogue+opaque"));
        let next = ProviderSessionCatalogueRequest::from_plan(
            request("next"),
            &fixture.catalogue,
            Some(cursor),
        )
        .unwrap();
        let last = attachment
            .list_sessions(&fixture.catalogue, &next, &fixture.services)
            .await
            .unwrap();
        assert_eq!(last.candidates().len(), 0);
        assert!(last.next_cursor().is_none());

        let imported = fixture.import(&attachment, &first).await.unwrap();
        assert_eq!(
            imported.binding().origin(),
            ProviderSessionBindingOrigin::ExplicitlyImported
        );
        assert_eq!(
            imported
                .binding()
                .provider_session_ref()
                .as_provider_value(),
            "ses_fixture"
        );
        assert_eq!(
            imported.binding().working_resource(),
            Some(&fixture.resource)
        );

        let first_resume = fixture.server.requests().len();
        attachment
            .resume(fixture.replay(&imported), &fixture.services)
            .await
            .unwrap();
        assert_eq!(
            &fixture.server.requests()[first_resume..],
            [
                "GET /api/info HTTP/1.1",
                "GET /api/session/ses_fixture HTTP/1.1",
            ]
        );
        let replay = attachment
            .load(fixture.replay(&imported), &fixture.services)
            .await
            .unwrap();
        use SessionReplayKind as Kind;
        assert_eq!(
            replay
                .iter()
                .map(SessionReplayItem::kind)
                .collect::<Vec<_>>(),
            [
                Kind::UserMessage,
                Kind::Configuration,
                Kind::AgentReasoning,
                Kind::AgentMessage,
                Kind::ToolCallUpdate,
                Kind::Configuration,
                Kind::Configuration,
            ]
        );
        assert!(
            replay
                .iter()
                .enumerate()
                .all(|(index, item)| item.sequence() == index as u64
                    && item.provider_session_ref() == imported.binding().provider_session_ref())
        );
        assert_eq!(replay[0].content().unwrap().as_str(), "Question");
        assert_eq!(replay[3].content().unwrap().as_str(), "Answer");
        assert!(replay[1].content().is_none() && replay[5].content().is_none());
        assert!(
            fixture
                .server
                .requests()
                .iter()
                .all(|line| line.starts_with("GET /api/"))
        );
        assert_eq!(
            fixture
                .server
                .requests()
                .iter()
                .filter(|line| line.contains("/message?"))
                .count(),
            3
        );
        let history = ProviderSessionHistoryPlan::new(
            fixture.history.clone(),
            ProviderSessionHistoryAgreement::new(
                ProviderSessionHistoryId::new("fixture-history").unwrap(),
                imported.binding().clone(),
                ProviderSessionHistoryBounds::new(
                    NonZeroU32::new(3).unwrap(),
                    std::num::NonZeroU64::new(128).unwrap(),
                    NonZeroU32::new(32).unwrap(),
                    NonZeroU32::new(10).unwrap(),
                ),
                None,
            ),
        )
        .unwrap();
        let newest_request =
            ProviderSessionHistoryRequest::from_plan(request("newest"), &history, None).unwrap();
        let newest = attachment
            .page_history(&history, &newest_request, &fixture.services)
            .await
            .unwrap();
        assert_eq!(newest.total(), ProviderSessionHistoryTotal::Exact(7));
        assert_eq!(newest.items().cloned().collect::<Vec<_>>(), replay[4..]);
        let older_request = ProviderSessionHistoryRequest::from_plan(
            request("older"),
            &history,
            newest.older_cursor().cloned(),
        )
        .unwrap();
        let older = attachment
            .page_history(&history, &older_request, &fixture.services)
            .await
            .unwrap();
        assert_eq!(older.items().cloned().collect::<Vec<_>>(), replay[1..4]);
        fixture.server.shutdown();
    });
}

#[test]
fn v2_execution_rechecks_version_and_the_host_approved_endpoint() {
    block_on(async {
        let mut fixture = Fixture::new(ReadFixture::VersionDrift("2.4.6"));
        let attachment = fixture.probe().await;
        let mut second = FixtureServer::start(StreamFixture::OpenCodeV2Read(ReadFixture::Normal));
        let (_, _, _, drifted_services, _) = fixture_plans(second.endpoint(), DIRECTORY);
        assert!(
            attachment
                .models(
                    fixture.catalogue.preflight(),
                    &fixture.resource,
                    scope("drift"),
                    &drifted_services,
                    ReadControl::default()
                )
                .await
                .is_err()
        );
        assert!(second.requests().is_empty());
        second.shutdown();
        let error = fixture.models(&attachment).await.err().unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.binding_mismatch"
        );
        assert_eq!(fixture.server.requests(), ["GET /api/info HTTP/1.1"; 2]);
        fixture.server.shutdown();
    });
}

#[test]
fn v2_execution_rejects_drift_to_an_unqualified_version_before_catalogue_reads() {
    block_on(async {
        let mut fixture = Fixture::new(ReadFixture::VersionDrift("2.4.5+other"));
        let attachment = fixture.probe().await;
        let error = fixture.models(&attachment).await.err().unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.version_unsupported"
        );
        assert_eq!(fixture.server.requests(), ["GET /api/info HTTP/1.1"; 2]);
        fixture.server.shutdown();
    });
}

#[test]
fn v2_reads_reject_cross_directory_rows_and_changed_imports() {
    block_on(async {
        let mut wrong = Fixture::new(ReadFixture::WrongLocation);
        let attachment = wrong.probe().await;
        let error = wrong.first_page(&attachment).await.err().unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.binding_mismatch"
        );
        assert!(!format!("{error:?}").contains("/other/private/workspace"));
        wrong.server.shutdown();

        let mut changed = Fixture::new(ReadFixture::ChangedTitle);
        let attachment = changed.probe().await;
        let listed = changed.first_page(&attachment).await.unwrap();
        let error = changed.import(&attachment, &listed).await.err().unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.candidate_changed"
        );
        assert!(!format!("{error:?}").contains("Changed title"));
        changed.server.shutdown();

        let mut active = Fixture::new(ReadFixture::ActiveImport);
        let attachment = active.probe().await;
        let listed = active.first_page(&attachment).await.unwrap();
        let candidate = listed.candidates().next().unwrap();
        assert_eq!(
            candidate.import_availability(),
            ProviderSessionImportAvailability::Available
        );
        let error = active.import(&attachment, &listed).await.err().unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.candidate_changed"
        );
        active.server.shutdown();
    });
}

#[test]
fn v2_import_rejects_an_updated_candidate_with_the_same_title() {
    block_on(async {
        let mut fixture = Fixture::new(ReadFixture::ChangedUpdateTime);
        let attachment = fixture.probe().await;
        let listed = fixture.first_page(&attachment).await.unwrap();
        let error = fixture.import(&attachment, &listed).await.unwrap_err();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.candidate_changed"
        );
        fixture.server.shutdown();
    });
}

#[test]
fn v2_load_and_resume_reject_lookup_drift() {
    block_on(async {
        for (mode, expected_message_reads) in [
            (ReadFixture::ChangedSessionId, 0),
            (ReadFixture::SessionMovedAfterReplay, 3),
        ] {
            let mut fixture = Fixture::new(mode);
            let attachment = fixture.probe().await;
            let listed = fixture.first_page(&attachment).await.unwrap();
            let imported = fixture.import(&attachment, &listed).await.unwrap();
            let start = fixture.server.requests().len();

            let error = attachment
                .load(fixture.replay(&imported), &fixture.services)
                .await
                .unwrap_err();
            assert_eq!(
                error.diagnostic().code(),
                "swallowtail.opencode.v2.binding_mismatch"
            );
            let requests = fixture.server.requests();
            assert_eq!(
                requests.len() - start,
                if expected_message_reads == 0 { 2 } else { 6 }
            );
            assert_eq!(
                requests[start..]
                    .iter()
                    .filter(|line| line.contains("/message?"))
                    .count(),
                expected_message_reads,
            );
            assert_eq!(
                requests.last().unwrap(),
                "GET /api/session/ses_fixture HTTP/1.1"
            );

            let error = attachment
                .resume(fixture.replay(&imported), &fixture.services)
                .await
                .unwrap_err();
            assert_eq!(
                error.diagnostic().code(),
                "swallowtail.opencode.v2.binding_mismatch"
            );
            assert_eq!(
                &fixture.server.requests()[requests.len()..],
                [
                    "GET /api/info HTTP/1.1",
                    "GET /api/session/ses_fixture HTTP/1.1",
                ]
            );
            fixture.server.shutdown();
        }
    });
}

#[test]
fn v2_replay_rejects_foreign_locations_and_empty_pages_with_cursors() {
    block_on(async {
        for (mode, code, pages) in [
            (
                ReadFixture::ForeignReplayLocation,
                "swallowtail.opencode.v2.binding_mismatch",
                1,
            ),
            (
                ReadFixture::ForeignPreviousReplayLocation,
                "swallowtail.opencode.v2.binding_mismatch",
                1,
            ),
            (
                ReadFixture::EmptyMessagePageWithCursor,
                "swallowtail.opencode.v2.malformed",
                3,
            ),
        ] {
            let mut fixture = Fixture::new(mode);
            let attachment = fixture.probe().await;
            let listed = fixture.first_page(&attachment).await.unwrap();
            let imported = fixture.import(&attachment, &listed).await.unwrap();
            let error = attachment
                .load(fixture.replay(&imported), &fixture.services)
                .await
                .unwrap_err();
            assert_eq!(error.diagnostic().code(), code);
            assert_eq!(
                fixture
                    .server
                    .requests()
                    .iter()
                    .filter(|line| line.contains("/message?"))
                    .count(),
                pages
            );
            fixture.server.shutdown();
        }
    });
}

#[test]
fn v2_model_snapshot_drift_and_repeated_replay_cursors_fail_closed() {
    block_on(async {
        let mut drift = Fixture::new(ReadFixture::ModelSnapshotDrift);
        let attachment = drift.probe().await;
        let error = drift.models(&attachment).await.err().unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.model_snapshot_changed"
        );
        drift.server.shutdown();

        let mut repeats = Fixture::new(ReadFixture::RepeatMessageCursor);
        let attachment = repeats.probe().await;
        let listed = repeats.first_page(&attachment).await.unwrap();
        let imported = repeats.import(&attachment, &listed).await.unwrap();
        let error = attachment
            .load(repeats.replay(&imported), &repeats.services)
            .await
            .unwrap_err();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.cursor_repeated"
        );
        assert!(!format!("{error:?}").contains("message+opaque"));
        repeats.server.shutdown();

        let mut oversized = Fixture::new(ReadFixture::ReplayItemLimit);
        let attachment = oversized.probe().await;
        let listed = oversized.first_page(&attachment).await.unwrap();
        let imported = oversized.import(&attachment, &listed).await.unwrap();
        let error = attachment
            .load(oversized.replay(&imported), &oversized.services)
            .await
            .unwrap_err();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.v2.replay_limit_exceeded"
        );
        oversized.server.shutdown();
    });
}

fn fixture_plans(
    endpoint: &str,
    directory: &str,
) -> (
    ProviderSessionCataloguePlan,
    PreflightPlan,
    PreflightPlan,
    HostServices,
    WorkingResourceRef,
) {
    let id = ConfiguredInstanceId::new("opencode-v2-fixture").unwrap();
    let host_id = ExecutionHostId::new("opencode-v2-host").unwrap();
    let target = InstanceTargetRef::new("opencode-v2-target").unwrap();
    let resource = WorkingResourceRef::new("opencode-v2-resource").unwrap();
    let audience = EndpointAudience::new("opencode-v2-audience").unwrap();
    let credential = CredentialRef::new("opencode-v2-delegated").unwrap();
    let access_id = AccessProfileId::new("opencode-v2-access").unwrap();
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
    let host = Arc::new(
        LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_endpoint(
                EndpointRef::from_instance_target(&target),
                audience.clone(),
                endpoint,
            )
            .approve_delegated_credential(credential, audience)
            .approve_working_resource(resource.clone(), directory)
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
        InterfaceCompatibilityClaimId::new("opencode-v2-fixture").unwrap(),
        binding.axis().clone(),
        InterfaceVersionScheme::Semantic,
        InterfaceNewerVersionPosture::QualifiedOnly,
        [InterfaceVersionSegment::exact(
            binding.version().clone(),
            InterfaceBehaviorRevision::new("fixture-read").unwrap(),
            InterfaceSupportStatus::Maintained,
        )],
        [],
    )
    .unwrap();
    let driver = crate::opencode_http_descriptor().with_interface_compatibility(claim);
    let working = crate::prepared::working_resource_capability(ResourceAccess::Read);
    let catalogue_requirements = [
        CapabilityRequirement::new(Capability::ProviderSessionCatalogue, []),
        working.clone(),
    ];
    let import_requirements = [
        CapabilityRequirement::new(Capability::ProviderSessionImport, []),
        CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
        CapabilityRequirement::new(Capability::LoadSession, []),
        CapabilityRequirement::new(Capability::Resume, []),
        working.clone(),
    ];
    let history_requirements = [
        CapabilityRequirement::new(
            Capability::ProviderSessionHistory,
            [
                CapabilityConstraint::ReplayMaximumItems(3),
                CapabilityConstraint::ReplayMaximumBytes(128),
            ],
        ),
        CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
        working,
    ];
    let capabilities = CapabilityProfile::new(
        catalogue_requirements
            .iter()
            .cloned()
            .chain(import_requirements.iter().cloned())
            .chain(history_requirements.iter().cloned()),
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
        policy_id: InstancePolicyId::new("read").unwrap(),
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
    );
    let requirements = |shape, role| {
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
    let catalogue = preflight(
        &context,
        &requirements(
            OperationShape::ProviderSessionCatalogue,
            DriverRole::ProviderSessionCatalogue,
        )
        .with_capabilities(catalogue_requirements),
    )
    .unwrap();
    let model_context = context.with_model_route(&route);
    let import = preflight(
        &model_context,
        &requirements(
            OperationShape::ProviderSessionImport,
            DriverRole::ProviderSessionImport,
        )
        .with_capabilities(import_requirements)
        .require_model_route()
        .with_session_access_policy(SessionAccessPolicy::ambient_harness(ResourceAccess::Read))
        .with_session_provider_state_policy(
            SessionProviderStatePolicy::DurableProviderSessionPreserved,
        ),
    )
    .unwrap();
    let history = preflight(
        &model_context,
        &requirements(
            OperationShape::ProviderSessionHistory,
            DriverRole::ProviderSessionHistory,
        )
        .with_capabilities(history_requirements)
        .require_model_route()
        .with_session_access_policy(SessionAccessPolicy::ambient_harness(ResourceAccess::Read))
        .with_session_provider_state_policy(
            SessionProviderStatePolicy::DurableProviderSessionPreserved,
        ),
    )
    .unwrap();
    let bounds = ProviderSessionCatalogueBounds::new(
        NonZeroU32::new(2).unwrap(),
        NonZeroU32::new(10).unwrap(),
        NonZeroU32::new(128).unwrap(),
        NonZeroU32::new(128).unwrap(),
        NonZeroU32::new(128).unwrap(),
    )
    .unwrap();
    let catalogue = ProviderSessionCataloguePlan::new(
        catalogue,
        ProviderSessionCatalogueAgreement::new(
            ProviderSessionCatalogueId::new("fixture-catalogue").unwrap(),
            ProviderSessionCatalogueScope::working_resource(resource.clone()),
            bounds,
            None,
        ),
    )
    .unwrap();
    (catalogue, import, history, services, resource)
}

fn scope(name: &str) -> ScopeId {
    ScopeId::new(format!("opencode-v2-fixture.{name}")).unwrap()
}

fn request(name: &str) -> RequestId {
    RequestId::new(format!("opencode-v2-fixture.{name}")).unwrap()
}

#[test]
fn v2_delegate_sends_no_auth_header_to_the_fixture_gateway() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};
    use swallowtail_transport_http::{HttpRequest, HttpTransport, Method};

    let mut backend =
        FixtureServer::start(StreamFixture::OpenCodeV2Read(ReadFixture::RequireBasic));
    let (plan, _, _, direct, _) = fixture_plans(backend.endpoint(), DIRECTORY);
    let error = block_on(Attachment::probe(
        plan.preflight().clone(),
        scope("direct"),
        &direct,
        ReadControl::default(),
    ))
    .err()
    .expect("an approved network target alone cannot authenticate");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.opencode.v2.delegated_access_denied"
    );

    let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
    gateway.set_nonblocking(true).unwrap();
    let address = format!("http://{}", gateway.local_addr().unwrap());
    let upstream = backend.endpoint().to_owned();
    let worker = std::thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(5);
        let mut client = loop {
            match gateway.accept() {
                Ok((client, _)) => break client,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until =>
                {
                    std::thread::sleep(Duration::from_millis(1))
                }
                Err(error) => panic!("gateway did not accept the delegated probe: {error}"),
            }
        };
        client.set_nonblocking(false).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut request = BufReader::new(&client);
        let mut line = String::new();
        request.read_line(&mut line).unwrap();
        assert_eq!(line, "GET /api/info HTTP/1.1\r\n");
        loop {
            line.clear();
            assert_ne!(request.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
        }
        // The fixture gateway supplies its own synthetic upstream credential.
        let response = HttpTransport::new()
            .execute_blocking(
                &upstream,
                HttpRequest::new(Method::Get, "/api/info")
                    .with_transfer_timeout(Duration::from_secs(2))
                    .with_header("authorization", "Basic b3BlbmNvZGU6Zml4dHVyZQ=="),
                &Arc::new(AtomicBool::new(false)),
            )
            .expect("host gateway forwards the probe");
        assert_eq!(response.status, 200);
        write!(
            client,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            response.body.len()
        )
        .unwrap();
        client.write_all(&response.body).unwrap();
    });
    let (plan, _, _, delegated, _) = fixture_plans(&address, DIRECTORY);
    let probe = block_on(Attachment::probe(
        plan.preflight().clone(),
        scope("gateway"),
        &delegated,
        ReadControl::default(),
    ));
    worker.join().unwrap();
    assert!(probe.is_ok());
    assert_eq!(backend.requests(), ["GET /api/info HTTP/1.1"; 2]);
    backend.shutdown();
}
