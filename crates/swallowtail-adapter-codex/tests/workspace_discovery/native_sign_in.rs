use super::{
    DRAFT, Fixture, GRANT, MODEL, close, peer, prepare, profile_input, scripted_peer, version_probe,
};
use futures_executor::block_on;
use serde_json::{Value, json};
use std::sync::Arc;
use swallowtail_core::{CredentialMechanism, EntitlementMetering, ModelId};
use swallowtail_runtime::{CleanupOutcome, HostServices, RequestId, RuntimeFailure};
use swallowtail_testkit::{FakeTaskService, ScriptedProcess, ScriptedProcessService};

use crate::{
    CodexAccountPlan, CodexChatgptPreflightOutcome, CodexChatgptPreflightRequest,
    CodexPreflightBlocker,
};

pub(super) async fn observe_managed_sign_in(
    fixture: &Fixture,
    services: &HostServices,
    processes: &ScriptedProcessService,
    signed_in: &ScriptedProcess,
) {
    let integration = prepare(services, true).await;
    let profile = integration.access_profile();
    assert_eq!(
        profile.credential_mechanism(),
        &CredentialMechanism::InteractiveOauth
    );
    assert_eq!(
        profile.entitlement_metering(),
        &EntitlementMetering::SubscriptionAllowance
    );
    let refusal = integration
        .prepare_trusted_project_session(profile_input(fixture, false), GRANT)
        .unwrap_err();
    assert_eq!(
        refusal.diagnostic().safe().code(),
        "swallowtail.codex.preparation.trusted_project_account_unverified"
    );
    assert_eq!(processes.start_count(), 1); // Version probe only.
    assert!(peer::methods(signed_in).is_empty());

    let outcome = integration
        .preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("native-sign-in-preflight").unwrap(),
                ModelId::new(MODEL).unwrap(),
            )
            .with_working_resource(fixture.resource.clone()),
            services.clone(),
        )
        .await
        .unwrap();
    assert_redacted(&format!("{outcome:?}"));
    let CodexChatgptPreflightOutcome::Unverified {
        blocker: CodexPreflightBlocker::UnverifiedAuthIdentityContinuity,
        evidence,
        cleanup: CleanupOutcome::Clean,
    } = outcome
    else {
        panic!("managed sign-in observations must yield a clean MP-06 Unverified outcome");
    };
    assert_eq!(evidence.effective_provider(), "openai");
    assert_eq!(evidence.plan(), CodexAccountPlan::Team);
    assert!(evidence.fingerprint().has_workspace_binding());
    assert_eq!(evidence.catalog().model_id().as_str(), MODEL);
    assert!(!evidence.catalog().proves_entitlement_or_execution());
    assert_eq!(
        peer::methods(signed_in),
        [
            "initialize",
            "initialized",
            "config/read",
            "getAuthStatus",
            "account/read",
            "model/list"
        ]
    );
    assert!(signed_in.stdin_closed());
    assert_eq!(signed_in.wait_calls(), 1);
    assert_eq!(processes.start_count(), 2);
}

#[test]
fn prepared_native_project_refuses_managed_sign_in_on_open_and_exact_resume() {
    let fixture = Fixture::at_cwd(".");
    let seed = scripted_peer(&fixture, false, None);
    let open = refuse_at_auth(peer::chatgpt_account(), None, false);
    let resume = refuse_at_auth(peer::chatgpt_account(), None, false);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        seed.clone(),
        open.clone(),
        resume.clone(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));
    block_on(async {
        let integration = prepare(&services, false).await;
        let prepared = integration
            .prepare_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();
        let session = prepared.open_session(services.clone()).await.unwrap();
        let binding = session.resume_binding().unwrap().clone();
        assert_eq!(
            binding.provider_session_ref().as_provider_value(),
            super::THREAD
        );
        seed.close_output();
        close(session, &services).await;

        let error = prepared.open_session(services.clone()).await.err().unwrap();
        assert_refused(&error, &open, false);
        let error = prepared
            .resume_session(
                RequestId::new("native-signed-in-resume").unwrap(),
                binding,
                services,
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_refused(&error, &resume, false);
    });
    assert_eq!(processes.start_count(), 4);
    assert!(peer::turns(&seed).is_empty());
    assert!(!fixture.root.join(DRAFT).exists() && !fixture.root.join("checked").exists());
    fixture.release();
}

#[test]
fn prepared_native_project_refuses_conflicting_masked_and_changed_auth() {
    for (account, status, update) in [
        (
            peer::unauthenticated_account(),
            Some(peer::auth_status(Some("chatgpt"))),
            false,
        ),
        // Pinned Headers auth also projects to a null account.
        (
            peer::unauthenticated_account(),
            Some(peer::auth_status(Some("headers"))),
            false,
        ),
        (
            peer::unauthenticated_account(),
            Some(json!({"authToken": null, "requiresOpenaiAuth": true})),
            false,
        ),
        (
            peer::unauthenticated_account(),
            Some(json!({"authMethod": null, "authToken": null, "requiresOpenaiAuth": false})),
            false,
        ),
        (
            peer::unauthenticated_account(),
            Some(json!({"authMethod": null, "authToken": null})),
            false,
        ),
        (
            json!({"account": {"type": "gcp"}, "requiresOpenaiAuth": true}),
            None,
            false,
        ),
        // Both replies are otherwise admissible, but the pump observes a change.
        (
            peer::unauthenticated_account(),
            Some(peer::auth_status(None)),
            true,
        ),
    ] {
        let fixture = Fixture::at_cwd(".");
        let expects_status = status.is_some();
        let native = refuse_at_auth(account, status, update);
        let processes = Arc::new(ScriptedProcessService::with_processes([
            version_probe(),
            native.clone(),
        ]));
        let services = fixture
            .services
            .clone()
            .with_process(processes.clone())
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let integration = prepare(&services, false).await;
            let prepared = integration
                .prepare_trusted_project_session(profile_input(&fixture, false), GRANT)
                .unwrap();
            let error = prepared.open_session(services).await.err().unwrap();
            assert_refused(&error, &native, expects_status);
        });
        assert_eq!(processes.start_count(), 2);
        assert!(!fixture.root.join(DRAFT).exists() && !fixture.root.join("checked").exists());
        fixture.release();
    }
}

fn refuse_at_auth(account: Value, status: Option<Value>, update: bool) -> ScriptedProcess {
    peer::scripted(move |request, process| {
        let result = match request["method"].as_str() {
            Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
            Some("initialized") => return,
            Some("account/read") => {
                assert_eq!(request["params"], json!({"refreshToken": false}));
                account.clone()
            }
            Some("getAuthStatus") => {
                assert_eq!(
                    request["params"],
                    json!({"includeToken": false, "refreshToken": false})
                );
                if update {
                    peer::push(
                        process,
                        json!({"method": "account/updated", "params": {
                            "authMode": "chatgpt", "planType": "team", "reason": "workspaceRoutingReady"
                        }}),
                    );
                }
                status
                    .clone()
                    .expect("account/read must already refuse this fixture")
            }
            _ => panic!("native launch sent an RPC beyond the account gate"),
        };
        peer::reply(process, request, result);
    })
}

fn assert_refused(error: &RuntimeFailure, process: &ScriptedProcess, expects_status: bool) {
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.codex.app_server.trusted_project_account_unverified"
    );
    assert_redacted(&format!("{error:?}"));
    assert_eq!(error.cleanup(), Some(&CleanupOutcome::Clean));
    let mut expected = vec!["initialize", "initialized", "account/read"];
    if expects_status {
        expected.push("getAuthStatus");
    }
    assert_eq!(peer::methods(process), expected);
    assert_eq!(process.force_stop_calls(), 1);
    assert_eq!(process.wait_calls(), 1);
}

fn assert_redacted(debug: &str) {
    for detail in peer::ACCOUNT_DETAILS {
        assert!(!debug.contains(detail), "raw account detail leaked");
    }
}
