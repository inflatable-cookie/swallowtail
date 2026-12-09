#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "tests assert by panicking"
)]
#![allow(missing_docs, reason = "integration-test crate, not documented API")]
#[path = "support/pending_access.rs"]
mod pending_access;
#[path = "support/mod.rs"]
mod support;

use futures_executor::block_on;
use futures_util::StreamExt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{Facade, FakeServer, Reply, fixture_credentials};
use swallowtail_adapter_openai_compatible::{EndpointDescriptor, EndpointPreset, ModelListing};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, ModelCatalogRequest, ProviderCancellationOutcome, RequestId,
    RuntimeEventKind, TerminalStatus,
};
use swallowtail_testkit::FakeCredentialService;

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
            let mut fixture =
                support::prepare_with_credentials(endpoint, hosted.base, Some(credentials.clone()));
            fixture.chat = fixture
                .chat
                .with_transport_base(&server.base)
                .expect("loopback transport base is valid");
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
fn wrong_host_grant_is_rejected_before_transport() {
    block_on(async {
        let fixture = support::prepare(
            EndpointPreset::Ollama,
            "http://127.0.0.1:1/v1",
            "http://127.0.0.1:2/v1",
        );
        let mut handle = fixture
            .run("fixture", "wrong-endpoint", None)
            .start_run(fixture.services.clone())
            .await
            .unwrap();
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert!(
            matches!(terminal.status(), TerminalStatus::HostFailed(error) if error.code().ends_with("endpoint_rejected"))
        );
        assert!(!format!("{terminal:?}").contains("127.0.0.1"));
        assert_eq!(terminal.cleanup(), &CleanupOutcome::NotApplicable);
        assert_eq!(handle.close().await, CleanupOutcome::Clean);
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
fn hosted_credential_binding_requires_exact_audience_and_awaits_release() {
    use swallowtail_core::EndpointAudience;

    block_on(async {
        for (preset, base) in [
            (EndpointPreset::KimiPlatform, "https://api.moonshot.ai/v1"),
            (
                EndpointPreset::AlibabaModelStudio,
                "https://llm-fixture.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1",
            ),
        ] {
            let descriptor = EndpointDescriptor::new(preset, base).unwrap();
            let credentials = Arc::new(
                FakeCredentialService::secret(b"private-fixture-value".to_vec())
                    .with_audience_override(EndpointAudience::new("another-workspace").unwrap()),
            );
            let fixture =
                support::prepare_with_credentials(descriptor, base, Some(credentials.clone()));
            let run = fixture.run("hosted-model", "credential-audience", None);
            let mut handle = run.start_run(fixture.services.clone()).await.unwrap();
            let terminal = handle.take_terminal_outcome().unwrap().await;
            assert!(
                matches!(terminal.status(), TerminalStatus::HostFailed(error) if error.code().ends_with("credential_rejected"))
            );
            assert!(!format!("{terminal:?}").contains("private-fixture-value"));
            credentials.assert_settled(1);
            assert_eq!(terminal.cleanup(), &CleanupOutcome::Clean);
            assert_eq!(handle.close().await, CleanupOutcome::Clean);
        }
    });
}

#[test]
fn with_transport_base_rejects_invalid_and_non_loopback_cleartext_urls() {
    let endpoint =
        EndpointDescriptor::new(EndpointPreset::KimiPlatform, "https://api.moonshot.ai/v1")
            .unwrap();
    for rejected in [
        "",
        "not a url",
        "ftp://127.0.0.1:8080/v1",
        "file:///tmp/socket",
        "http://api.moonshot.ai/v1",
        "http://192.0.2.10:8080/v1",
        "https://user:pass@api.moonshot.ai/v1",
        "http://user@127.0.0.1:8080/v1",
        "http://127.0.0.1:8080/v1?redirect=other",
        "https://api.moonshot.ai/v1?redirect=other",
        "http://127.0.0.1:8080/v1#fragment",
        "https://api.moonshot.ai/v1#fragment",
    ] {
        let fixture = support::prepare_with_credentials(
            endpoint.clone(),
            "https://api.moonshot.ai/v1",
            Some(Arc::new(fixture_credentials())),
        );
        let error = match fixture.chat.with_transport_base(rejected) {
            Ok(_) => panic!("expected with_transport_base to reject {rejected:?}"),
            Err(error) => error,
        };
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.openai_compatible.endpoint_rejected",
            "unexpected diagnostic code for {rejected:?}"
        );
    }

    for accepted in [
        "http://127.0.0.1:8080/v1",
        "http://[::1]:8080/v1",
        "https://proxy.example.com/v1",
    ] {
        let fixture = support::prepare_with_credentials(
            endpoint.clone(),
            "https://api.moonshot.ai/v1",
            Some(Arc::new(fixture_credentials())),
        );
        assert!(
            fixture.chat.with_transport_base(accepted).is_ok(),
            "expected with_transport_base to accept {accepted:?}"
        );
    }
}

#[test]
fn with_transport_base_preserves_logical_network_grant_validation() {
    block_on(async {
        let endpoint =
            EndpointDescriptor::new(EndpointPreset::KimiPlatform, "https://api.moonshot.ai/v1")
                .unwrap();
        let loopback_base = "http://127.0.0.1:9999/v1";
        let credentials = Arc::new(fixture_credentials());
        // Host approves only the loopback transport base, not the logical endpoint base.
        let mut fixture =
            support::prepare_with_credentials(endpoint, loopback_base, Some(credentials.clone()));
        fixture.chat = fixture
            .chat
            .with_transport_base(loopback_base)
            .expect("loopback transport base is valid");

        let catalogue = fixture
            .chat
            .prepare_catalogue(ModelCatalogRequest::new(RequestId::new("list").unwrap()))
            .expect("catalogue prepares");
        let catalogue_err = catalogue
            .list_models(fixture.services.clone())
            .await
            .expect_err("transport override must not bypass logical network grant validation");
        assert_eq!(
            catalogue_err.diagnostic().code(),
            "swallowtail.openai_compatible.endpoint_rejected"
        );

        let run = fixture.run("kimi-k2-0905-preview", "logical-grant-check", None);
        let mut handle = run.start_run(fixture.services.clone()).await.unwrap();
        let terminal = handle.take_terminal_outcome().unwrap().await;
        assert!(
            matches!(
                terminal.status(),
                TerminalStatus::HostFailed(error)
                    if error.code() == "swallowtail.openai_compatible.endpoint_rejected"
            ),
            "expected endpoint_rejected, got {terminal:?}"
        );
        assert_eq!(handle.close().await, CleanupOutcome::Clean);
        credentials.assert_settled(0);
    });
}
