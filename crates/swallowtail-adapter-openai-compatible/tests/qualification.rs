#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#[path = "support/pending_access.rs"]
mod pending_access;
#[path = "support/mod.rs"]
mod support;

use crate::{EndpointAuthentication, EndpointDescriptor, EndpointPreset, ModelListing};
use futures_executor::block_on;
use futures_util::StreamExt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{Facade, FakeServer, Fixture, NoTransport, Reply, fixture_credentials};
use swallowtail_core::EndpointAudience;
use swallowtail_runtime::{
    CleanupOutcome, Deadline, ModelCatalogRequest, ProviderCancellationOutcome, RequestId,
    RuntimeEventKind, TerminalStatus,
};

const TEARDOWN_BOUND: Duration = Duration::from_secs(5);

#[test]
fn qualifies_ollama_style_facade() {
    qualification(Facade::OLLAMA);
}

#[test]
fn qualifies_llama_cpp_style_facade() {
    qualification(Facade::LLAMA);
}

#[test]
fn qualifies_kimi_platform_facade() {
    qualification(Facade::KIMI);
}

#[test]
fn qualifies_alibaba_model_studio_facade() {
    qualification(Facade::ALIBABA);
}

fn qualification(facade: Facade) {
    block_on(async {
        let mut replies = vec![
            Reply::Complete,
            Reply::MismatchedModel,
            Reply::WaitForCancel,
        ];
        if facade.catalogue.is_some() {
            replies.insert(0, Reply::Catalogue);
        }
        let server = FakeServer::start(facade, replies);
        let (fixture, credentials) = if let Some(hosted) = facade.hosted {
            let credentials = Arc::new(fixture_credentials());
            let endpoint = EndpointDescriptor::new(facade.preset, hosted.base).unwrap();
            assert_eq!(endpoint.base_url(), hosted.base);
            assert_eq!(endpoint.audience().as_str(), hosted.audience);
            let endpoint = endpoint.loopback_fixture(&server.base).unwrap();
            assert_ne!(endpoint.audience().as_str(), hosted.audience);
            let fixture = support::prepare_with_credentials(
                endpoint,
                &server.base,
                Some(credentials.clone()),
            );
            (fixture, Some(credentials))
        } else {
            (
                support::prepare(facade.preset, &server.base, &server.base),
                None,
            )
        };
        let catalogue = fixture
            .chat
            .prepare_catalogue(ModelCatalogRequest::new(RequestId::new("list").unwrap()));
        let mut exchanges = 0;
        if facade.catalogue.is_some() {
            let catalogue = catalogue.expect("compatible catalogue prepares");
            assert_eq!(
                catalogue.evidence().plan().endpoint_audience(),
                fixture.chat.endpoint().audience()
            );
            let models = catalogue
                .list_models(fixture.services.clone())
                .await
                .expect("models observed");
            assert_eq!(models.len(), 1);
            assert_eq!(models[0].id().as_str(), facade.model);
            exchanges += 1;
        } else {
            assert!(
                catalogue.is_err(),
                "the caller selects the Alibaba model out of band"
            );
        }

        let run = fixture.run(facade.model, "successful", None);
        let mut handle = run.start_run(fixture.services.clone()).await.unwrap();
        let mut events = handle.take_events().unwrap();
        let mut output = String::new();
        let mut sequence = 0;
        let mut saw_usage = false;
        while let Some(event) = events.next().await {
            let event = event.unwrap();
            assert_eq!(event.sequence(), sequence);
            sequence += 1;
            match event.kind() {
                RuntimeEventKind::OutputDelta => output.push_str(event.content().unwrap().as_str()),
                RuntimeEventKind::ProviderObservation(_) => saw_usage = true,
                _ => {}
            }
        }
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert_eq!(terminal.status(), &TerminalStatus::Completed);
        assert_eq!(terminal.cleanup(), &CleanupOutcome::Clean);
        assert_eq!(terminal.output().unwrap().as_str(), facade.output);
        assert_eq!(output, facade.output);
        assert!(saw_usage);
        assert_eq!(handle.close().await, CleanupOutcome::Clean);

        exchanges += 1;
        if let Some(credentials) = &credentials {
            credentials.assert_settled(exchanges);
        }
        let run = fixture.run(facade.model, "mismatch", None);
        let mut handle = run.start_run(fixture.services.clone()).await.unwrap();
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert!(
            matches!(terminal.status(), TerminalStatus::ProviderFailed(error) if error.code().ends_with("model_mismatch"))
        );
        assert!(terminal.output().is_none());
        assert_eq!(handle.close().await, CleanupOutcome::Clean);
        exchanges += 1;
        if let Some(credentials) = &credentials {
            credentials.assert_settled(exchanges);
        }

        let run = fixture.run(facade.model, "cancelled", None);
        let mut handle = run.start_run(fixture.services.clone()).await.unwrap();
        let mut events = handle.take_events().unwrap();
        assert_eq!(
            events.next().await.unwrap().unwrap().kind(),
            &RuntimeEventKind::Started
        );
        assert_eq!(
            events.next().await.unwrap().unwrap().kind(),
            &RuntimeEventKind::OutputDelta
        );
        let now = Instant::now();
        handle.cancellation().request().await.unwrap();
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
        assert_eq!(
            terminal.provider_cancellation(),
            Some(ProviderCancellationOutcome::Unconfirmed)
        );
        assert_eq!(terminal.cleanup(), &CleanupOutcome::Clean);
        assert_eq!(handle.close().await, CleanupOutcome::Clean);
        assert!(now.elapsed() < TEARDOWN_BOUND);
        if let Some(credentials) = &credentials {
            credentials.assert_settled(exchanges + 1);
        }
        server.finish();
    });
}

#[test]
fn disconnect_fails_closed() {
    block_on(async {
        let facade = Facade::LLAMA;
        let server = FakeServer::start(facade, vec![Reply::Disconnect]);
        let fixture = support::prepare(facade.preset, &server.base, &server.base);
        let run = fixture.run(facade.model, "disconnect", None);
        let mut handle = run.start_run(fixture.services.clone()).await.unwrap();
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert!(
            matches!(terminal.status(), TerminalStatus::ProviderFailed(error) if error.code().ends_with("stream_disconnected"))
        );
        assert!(terminal.output().is_none());
        assert_eq!(handle.close().await, CleanupOutcome::Clean);
        server.finish();
    });
}

#[test]
fn malformed_sse_delivers_output_before_terminal_failure_and_join() {
    block_on(async {
        let facade = Facade::LLAMA;
        let server = FakeServer::start(facade, vec![Reply::MalformedAfterOutput]);
        let fixture = support::prepare(facade.preset, &server.base, &server.base);
        let run = fixture.run(facade.model, "malformed", None);
        let mut handle = run.start_run(fixture.services.clone()).await.unwrap();
        let mut events = handle.take_events().unwrap();
        assert_eq!(
            events.next().await.unwrap().unwrap().kind(),
            &RuntimeEventKind::Started
        );
        let mut output = String::new();
        while let Some(event) = events.next().await {
            let event = event.unwrap();
            if event.kind() == &RuntimeEventKind::OutputDelta {
                output.push_str(event.content().unwrap().as_str());
            }
        }
        assert_eq!(output, facade.output);
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert!(
            matches!(terminal.status(), TerminalStatus::ProviderFailed(error) if error.code().ends_with("stream_rejected"))
        );
        assert!(terminal.output().is_none());
        assert_eq!(terminal.cleanup(), &CleanupOutcome::Clean);
        assert_eq!(handle.close().await, CleanupOutcome::Clean);
        server.finish();
    });
}

#[test]
fn active_run_deadline_joins_the_socket() {
    block_on(async {
        let facade = Facade::OLLAMA;
        let server = FakeServer::start(facade, vec![Reply::WaitForCancel]);
        let fixture = support::prepare(facade.preset, &server.base, &server.base);
        let deadline = Deadline::at(
            fixture
                .services
                .time()
                .unwrap()
                .now()
                .saturating_add_duration(Duration::from_millis(150)),
        );
        let mut handle = fixture
            .run(facade.model, "deadline", Some(deadline))
            .start_run(fixture.services.clone())
            .await
            .unwrap();
        let mut events = handle.take_events().unwrap();
        assert_eq!(
            events.next().await.unwrap().unwrap().kind(),
            &RuntimeEventKind::Started
        );
        assert_eq!(
            events.next().await.unwrap().unwrap().kind(),
            &RuntimeEventKind::OutputDelta
        );
        let now = Instant::now();
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert_eq!(terminal.status(), &TerminalStatus::TimedOut);
        assert_eq!(terminal.cleanup(), &CleanupOutcome::Clean);
        assert_eq!(handle.close().await, CleanupOutcome::Clean);
        assert!(now.elapsed() < TEARDOWN_BOUND);
        server.finish();
    });
}

#[test]
fn hosted_presets_bind_paths_and_audiences() {
    let kimi = EndpointDescriptor::new(EndpointPreset::KimiPlatform, "https://api.moonshot.ai/v1/")
        .unwrap();
    assert_eq!(kimi.audience().as_str(), "api.moonshot.ai");
    assert_eq!(kimi.model_listing(), ModelListing::Compatible);
    for url in [
        "https://api.moonshot.ai.evil.test/v1",
        "http://api.moonshot.ai/v1",
        "https://api.moonshot.ai/v1?redirect=other",
        "https://api.moonshot.ai:8443/v1",
    ] {
        assert!(EndpointDescriptor::new(EndpointPreset::KimiPlatform, url).is_err());
    }
    let alibaba = EndpointDescriptor::new(
        EndpointPreset::AlibabaModelStudio,
        "https://llm-fixture.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1",
    )
    .unwrap();
    assert_eq!(
        alibaba.audience().as_str(),
        "llm-fixture.ap-southeast-1.maas.aliyuncs.com"
    );
    assert_eq!(alibaba.model_listing(), ModelListing::Unavailable);
    assert!(
        EndpointDescriptor::new(
            EndpointPreset::AlibabaModelStudio,
            "https://llm-fixture.ap-southeast-1.maas.aliyuncs.com/v1"
        )
        .is_err()
    );
}

#[test]
fn production_descriptors_reject_cleartext_bearer_endpoints() {
    assert!(
        EndpointDescriptor::custom(
            "http://127.0.0.1:8080/v1",
            EndpointAudience::new("fixture.loopback").unwrap(),
            EndpointAuthentication::BearerApiKey,
            ModelListing::Compatible,
        )
        .is_err()
    );
}

#[test]
fn hosted_credential_binding_requires_exact_audience_and_awaits_release() {
    block_on(async {
        for (facade, base) in [
            (Facade::KIMI, "http://127.0.0.1:8080/v1"),
            (Facade::ALIBABA, "http://127.0.0.1:8080/compatible-mode/v1"),
        ] {
            let endpoint = EndpointDescriptor::new(facade.preset, facade.hosted.unwrap().base)
                .unwrap()
                .loopback_fixture(base)
                .unwrap();
            let credentials = Arc::new(
                fixture_credentials()
                    .with_audience_override(EndpointAudience::new("another-workspace").unwrap()),
            );
            let fixture =
                support::prepare_with_credentials(endpoint, base, Some(credentials.clone()));
            assert_access_rejected(
                fixture,
                facade.model,
                "swallowtail.openai_compatible.credential_rejected",
                &CleanupOutcome::Clean,
            )
            .await;
            credentials.assert_settled(if facade.catalogue.is_some() { 2 } else { 1 });
        }
    });
}

#[test]
fn unapproved_destination_is_rejected_before_credential_or_transport() {
    block_on(async {
        let facade = Facade::KIMI;
        let selected = "http://127.0.0.1:8080/v1";
        let endpoint = EndpointDescriptor::new(facade.preset, facade.hosted.unwrap().base)
            .unwrap()
            .loopback_fixture(selected)
            .unwrap();
        for approved in [
            "http://127.0.0.2:8080/v1",
            "http://127.0.0.1:8081/v1",
            "http://127.0.0.1:8080/other",
        ] {
            let credentials = Arc::new(fixture_credentials());
            let fixture = support::prepare_with_credentials(
                endpoint.clone(),
                approved,
                Some(credentials.clone()),
            );
            assert_access_rejected(
                fixture,
                facade.model,
                "swallowtail.openai_compatible.endpoint_rejected",
                &CleanupOutcome::NotApplicable,
            )
            .await;
            credentials.assert_settled(0);
        }
    });
}

async fn assert_access_rejected(
    fixture: Fixture,
    model: &str,
    code: &str,
    cleanup: &CleanupOutcome,
) {
    let services = fixture
        .services
        .clone()
        .with_blocking_work(Arc::new(NoTransport));
    if fixture.chat.endpoint().model_listing() == ModelListing::Compatible {
        let error = fixture
            .chat
            .prepare_catalogue(ModelCatalogRequest::new(RequestId::new("list").unwrap()))
            .unwrap()
            .list_models(services.clone())
            .await
            .unwrap_err();
        assert_eq!(error.diagnostic().code(), code);
    }

    let mut handle = fixture
        .run(model, "rejected-access", None)
        .start_run(services)
        .await
        .unwrap();
    let terminal = handle.take_terminal_outcome().unwrap().await;
    assert!(
        matches!(terminal.status(), TerminalStatus::HostFailed(error) if error.code() == code),
        "expected {code}, got {terminal:?}"
    );
    assert_eq!(terminal.cleanup(), cleanup);
    assert_eq!(handle.close().await, CleanupOutcome::Clean);
}

#[test]
fn prepared_operations_keep_the_api_base_out_of_debug() {
    let base = Facade::KIMI.hosted.unwrap().base;
    let endpoint = EndpointDescriptor::new(EndpointPreset::KimiPlatform, base).unwrap();
    let fixture =
        support::prepare_with_credentials(endpoint, base, Some(Arc::new(fixture_credentials())));
    let catalogue = fixture
        .chat
        .prepare_catalogue(ModelCatalogRequest::new(RequestId::new("list").unwrap()))
        .unwrap();
    let run = fixture.run(Facade::KIMI.model, "debug", None);
    assert!(!format!("{:?}", fixture.chat).contains(base));
    assert!(!format!("{catalogue:?}").contains(base));
    assert!(!format!("{run:?}").contains(base));
}

#[test]
fn semantic_event_overflow_terminates_as_runtime_failed_with_joined_cleanup() {
    block_on(async {
        let server = FakeServer::start(
            Facade::OLLAMA,
            vec![
                Reply::SemanticOverflowOnDelta,
                Reply::SemanticOverflowOnOutputAvailable,
            ],
        );
        let fixture = support::prepare(Facade::OLLAMA.preset, &server.base, &server.base);
        for name in ["overflow-delta", "overflow-output-available"] {
            let mut handle = fixture
                .run(Facade::OLLAMA.model, name, None)
                .start_run(fixture.services.clone())
                .await
                .unwrap();
            let events = handle.take_events().unwrap();
            let terminal = handle.take_terminal_outcome().unwrap();
            let observed = swallowtail_testkit::assert_semantic_event_overflow_conformance(
                events,
                terminal,
                handle.close(),
                64,
            )
            .await;
            assert!(matches!(
                observed.terminal().status(),
                TerminalStatus::RuntimeFailed(diagnostic)
                    if diagnostic.code() == "swallowtail.event_buffer_rejected"
            ));
            assert_eq!(observed.terminal().cleanup(), &CleanupOutcome::Clean);
        }
        server.finish();
    });
}
