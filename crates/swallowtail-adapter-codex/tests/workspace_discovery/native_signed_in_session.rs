use super::{
    DRAFT, Fixture, GRANT, MODEL, NEVER, THREAD, close, peer, prepare, profile_input, settle,
    success, turn_request, version_probe,
};
use crate::{
    CODEX_CLI_AXIS, CodexAccountFingerprint, CodexAccountPlan, CodexChatgptPreflightOutcome,
    CodexChatgptPreflightRequest, CodexPreflightBlocker, CodexPreparationInput,
    CodexPreparationProbe, CodexPreparedDriver, CodexPreparedIntegration,
    codex_chatgpt_subscription_access_profile, prepare_codex,
};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExternalNetworkPolicy, HarnessConfigurationPosture, HarnessIsolation,
    InstanceRevision, InterfaceVersionAxis, ModelId, ProviderRequestRepresentation, ResourceAccess,
    RuntimeReadiness, SupportAuthority,
};
use swallowtail_runtime::{
    CallbackRequestKind, CancellationAcknowledgement, CleanupOutcome, DiscoveryCancellation,
    EnvironmentRef, ExecutableRef, InstalledExecutableTarget, InteractiveSessionDriver,
    InteractiveSessionHandle, PreparedAccessEvidence, RequestId, RuntimeFailure, ScopeId,
    TerminalStatus,
};
use swallowtail_testkit::{FakeTaskService, ScriptedProcess, ScriptedProcessService};

#[path = "native_context_evidence.rs"]
mod context_evidence;
#[path = "native_signed_in_read_only.rs"]
mod read_only;

const CHECK: &str = "/usr/bin/touch checked";
const RESUME_CHECK: &str = "/usr/bin/touch resumed-checked";
const FIRST: &str = "# Signed-in native draft\n";
const REVISION: &str = "# Revised signed-in native draft\n";

fn policy() -> Value {
    json!({"granular": {
        "sandbox_approval": false, "rules": false, "skill_approval": false,
        "request_permissions": false, "mcp_elicitations": false
    }})
}

fn first_party_config() -> Value {
    json!({
        "config": {
            "model_provider": "openai",
            "chatgpt_base_url": "https://chatgpt.com/backend-api/"
        },
        "origins": {}
    })
}

fn assert_redacted(text: &str, root: &std::path::Path) {
    for detail in peer::ACCOUNT_DETAILS {
        assert!(!text.contains(detail), "raw account detail leaked: {text}");
    }
    assert!(
        !text.contains("proxy.invalid"),
        "redirected endpoint URL leaked: {text}"
    );
    let root_text = root.to_string_lossy();
    assert!(
        !text.contains(root_text.as_ref()),
        "raw checkout path leaked: {text}"
    );
}

#[test]
fn signed_in_native_project_public_session_journey() {
    let fixture = Fixture::at_cwd(".");
    assert!(
        Command::new("/usr/bin/git")
            .args(["init", "--quiet", "--template="])
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .current_dir(&fixture.root)
            .status()
            .unwrap()
            .success()
    );

    let preflight_peer = peer::preflight();
    let session_peer = signed_in_journey_peer(&fixture, false);
    let resumed_peer = signed_in_journey_peer(&fixture, true);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        preflight_peer.clone(),
        session_peer.clone(),
        resumed_peer.clone(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));
    let draft = fixture.root.join(DRAFT);
    let checked = fixture.root.join("checked");
    let resumed_checked = fixture.root.join("resumed-checked");

    block_on(async {
        let integration = prepare(&services, true).await;

        // Existing unauthenticated native preparation still refuses ChatGPT profile.
        let unauth_refusal = integration
            .prepare_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap_err();
        assert_eq!(
            unauth_refusal.diagnostic().safe().code(),
            "swallowtail.codex.preparation.trusted_project_account_unverified"
        );

        // Verified MP-06 preflight remains Unverified with zero thread/turn effects.
        let preflight = integration
            .preflight_chatgpt_model(
                CodexChatgptPreflightRequest::new(
                    RequestId::new("signed-in-journey-preflight").unwrap(),
                    ModelId::new(MODEL).unwrap(),
                )
                .with_working_resource(fixture.resource.clone()),
                services.clone(),
            )
            .await
            .unwrap();
        assert!(matches!(
            preflight,
            CodexChatgptPreflightOutcome::Unverified {
                blocker: CodexPreflightBlocker::UnverifiedAuthIdentityContinuity,
                cleanup: CleanupOutcome::Clean,
                ..
            }
        ));
        assert_eq!(
            peer::methods(&preflight_peer),
            [
                "initialize",
                "initialized",
                "config/read",
                "getAuthStatus",
                "account/read",
                "model/list"
            ]
        );
        assert!(!draft.exists() && !checked.exists());

        // Opt into the ordinary signed-in native trusted project posture.
        let prepared = integration
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();
        let never_prepared = integration
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), NEVER)
            .unwrap();
        let access = prepared.request().access_policy();
        assert_eq!(access.resource_access(), Some(ResourceAccess::ReadWrite));
        assert_eq!(
            access.harness_isolation(),
            Some(HarnessIsolation::AmbientHost)
        );
        assert_eq!(access.filesystem_boundary(), None);
        assert_eq!(
            access.external_network(),
            ExternalNetworkPolicy::AmbientHost
        );
        assert_eq!(
            prepared.plan().harness_configuration_posture(),
            Some(HarnessConfigurationPosture::Ambient)
        );
        assert_eq!(
            never_prepared.request().access_policy().approval_policy(),
            NEVER
        );
        assert_eq!(
            never_prepared
                .request()
                .access_policy()
                .provider_requests()
                .exchanged_extensions()
                .len(),
            0
        );

        let mut session = prepared.open_session(services.clone()).await.unwrap();

        // Inspect truthful redacted observations and explicit unknowns before any prompt.
        let evidence = session.auth_evidence().clone();
        assert_eq!(
            evidence.execution_host_id(),
            prepared.plan().execution_host_id()
        );
        assert_eq!(evidence.instance_id(), prepared.plan().instance_id());
        assert_eq!(
            evidence.access_profile_id(),
            prepared.plan().access_profile_id()
        );
        assert_eq!(evidence.working_resource(), &fixture.resource);
        assert!(evidence.fingerprint().has_workspace_binding());
        assert_eq!(evidence.plan(), CodexAccountPlan::Team);
        assert_eq!(evidence.effective_provider(), "openai");
        assert!(!evidence.account_continuity_verified());
        assert!(!evidence.proves_entitlement_or_execution());
        assert_eq!(evidence.effective_metering(), EntitlementMetering::Unknown);
        assert_redacted(&format!("{evidence:?}"), &fixture.root);

        let binding = session.resume_binding().unwrap().clone();
        assert_eq!(binding.provider_session_ref().as_provider_value(), THREAD);

        // Cross-posture resume binding mismatch fails before process start.
        let cross_posture = never_prepared
            .resume_session(
                RequestId::new("signed-in-wrong-posture").unwrap(),
                binding.clone(),
                evidence.fingerprint().clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            cross_posture.diagnostic().code(),
            "swallowtail.codex.app_server.resume_binding_mismatch"
        );
        let read_only = integration
            .prepare_signed_in_read_only_trusted_project_session(profile_input(&fixture, false))
            .unwrap();
        let wrong_mode = read_only
            .resume_session(
                RequestId::new("signed-in-writable-binding").unwrap(),
                binding.clone(),
                evidence.fingerprint().clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            wrong_mode.diagnostic().code(),
            "swallowtail.codex.app_server.resume_binding_mismatch"
        );
        assert_eq!(processes.start_count(), 3);

        // Turn 1: direct draft using native project context.
        let draft_turn = session
            .start_turn(turn_request("draft"), services.clone())
            .await
            .unwrap();
        assert_eq!(
            settle(draft_turn).await.0.status(),
            &TerminalStatus::Completed
        );
        assert_eq!(fs::read_to_string(&draft).unwrap(), FIRST);

        // Turn 2: denied CLI command produces no side effect.
        let mut deny_turn = session
            .start_turn(turn_request("deny"), services.clone())
            .await
            .unwrap();
        let mut deny_callbacks = deny_turn.take_callbacks().unwrap();
        let mut deny_requests = deny_callbacks.take_requests().unwrap();
        let deny_req = deny_requests.next().await.unwrap().unwrap();
        assert_eq!(
            deny_req.provider_request_ref().unwrap().representation(),
            ProviderRequestRepresentation::SignedInteger
        );
        let CallbackRequestKind::Extension(body) = deny_req.kind() else {
            panic!("expected native command approval extension");
        };
        assert_eq!(
            body.namespace().as_str(),
            "codex.app-server/provider-request/native-command-approval-v1"
        );
        assert_eq!(
            serde_json::from_slice::<Value>(body.payload()).unwrap(),
            json!({
                "scope": "initialLocalCommand",
                "command": CHECK,
                "decisions": ["accept", "decline", "cancel"]
            })
        );
        let deny_answer = success(&deny_req, r#"{"decision":"decline"}"#);
        deny_callbacks
            .responder()
            .respond(deny_answer.clone())
            .await
            .unwrap();
        assert!(
            deny_callbacks
                .responder()
                .respond(deny_answer.clone())
                .await
                .is_err()
        );
        assert_eq!(
            settle(deny_turn).await.0.status(),
            &TerminalStatus::Completed
        );
        assert!(!checked.exists());

        // Turn 3: fresh approval and verification, refusing wider decisions and stale replies.
        let mut approve_turn = session
            .start_turn(turn_request("approve"), services.clone())
            .await
            .unwrap();
        let mut approve_callbacks = approve_turn.take_callbacks().unwrap();
        let mut approve_requests = approve_callbacks.take_requests().unwrap();
        let approve_req = approve_requests.next().await.unwrap().unwrap();
        assert_eq!(
            approve_req.provider_request_ref().unwrap().representation(),
            ProviderRequestRepresentation::Text
        );
        let responder = approve_callbacks.responder();
        assert!(responder.respond(deny_answer).await.is_err());
        for wider in [
            r#"{"decision":"acceptForSession"}"#,
            r#"{"decision":"accept","grantRoot":"/"}"#,
            r#"{"decision":{"acceptWithExecpolicyAmendment":[]}}"#,
        ] {
            assert!(
                responder
                    .respond(success(&approve_req, wider))
                    .await
                    .is_err()
            );
        }
        assert!(!checked.exists());
        let approve_answer = success(&approve_req, r#"{"decision":"accept"}"#);
        responder.respond(approve_answer.clone()).await.unwrap();
        assert_eq!(
            settle(approve_turn).await.0.status(),
            &TerminalStatus::Completed
        );
        assert!(checked.is_file());

        // Turn 4: revision in the same conversation.
        let revise_turn = session
            .start_turn(turn_request("revise"), services.clone())
            .await
            .unwrap();
        let (outcome, events) = settle(revise_turn).await;
        assert_eq!(outcome.status(), &TerminalStatus::Completed);
        assert!(events.iter().any(|event| matches!(
            event.kind(),
            swallowtail_runtime::RuntimeEventKind::Activity(activity)
                if activity.kind().class() == swallowtail_core::ActivityKindClass::FileChange
        )));
        assert_eq!(fs::read_to_string(&draft).unwrap(), REVISION);

        // Turn 5: interrupt while a command approval is pending expires the grant.
        let mut interrupt_turn = session
            .start_turn(turn_request("interrupt"), services.clone())
            .await
            .unwrap();
        let mut interrupt_callbacks = interrupt_turn.take_callbacks().unwrap();
        let mut interrupt_requests = interrupt_callbacks.take_requests().unwrap();
        let interrupt_req = interrupt_requests.next().await.unwrap().unwrap();
        assert_eq!(
            interrupt_turn.cancellation().request().await.unwrap(),
            CancellationAcknowledgement::Requested
        );
        assert!(
            interrupt_callbacks
                .responder()
                .respond(success(&interrupt_req, r#"{"decision":"accept"}"#))
                .await
                .is_err()
        );
        assert_eq!(
            settle(interrupt_turn).await.0.status(),
            &TerminalStatus::Cancelled
        );

        session_peer.close_output();
        close(Box::new(session), &services).await;

        // Resume with exact binding + observed account fingerprint and fresh command authority.
        let mut resumed = prepared
            .resume_session(
                RequestId::new("signed-in-resume").unwrap(),
                binding,
                evidence.fingerprint().clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .unwrap();
        assert_eq!(resumed.auth_evidence(), &evidence);

        let mut resumed_turn = resumed
            .start_turn(turn_request("resume-approve"), services.clone())
            .await
            .unwrap();
        let mut resumed_callbacks = resumed_turn.take_callbacks().unwrap();
        let mut resumed_requests = resumed_callbacks.take_requests().unwrap();
        let resumed_req = resumed_requests.next().await.unwrap().unwrap();
        // Stale approval reply from before resume cannot authorize the resumed turn.
        assert!(
            resumed_callbacks
                .responder()
                .respond(approve_answer)
                .await
                .is_err()
        );
        resumed_callbacks
            .responder()
            .respond(success(&resumed_req, r#"{"decision":"accept"}"#))
            .await
            .unwrap();
        assert_eq!(
            settle(resumed_turn).await.0.status(),
            &TerminalStatus::Completed
        );
        assert!(resumed_checked.is_file());

        resumed_peer.close_output();
        close(Box::new(resumed), &services).await;
    });

    assert_eq!(processes.start_count(), 4);
    assert_eq!(
        peer::turns(&session_peer),
        ["draft", "deny", "approve", "revise", "interrupt"]
    );
    assert_eq!(peer::turns(&resumed_peer), ["resume-approve"]);
    assert_eq!(
        peer::methods(&resumed_peer),
        [
            "initialize",
            "initialized",
            "config/read",
            "getAuthStatus",
            "account/read",
            "thread/read",
            "thread/resume",
            "config/read",
            "getAuthStatus",
            "account/read",
            "turn/start"
        ]
    );
    assert_eq!(session_peer.wait_calls(), 1);
    assert_eq!(resumed_peer.wait_calls(), 1);
    fixture.release();
}

#[test]
fn signed_in_native_preparation_refuses_wrong_profiles_options_and_defaults() {
    let fixture = Fixture::at_cwd(".");
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        version_probe(),
        version_probe(),
        ScriptedProcess::new().with_stdout(b"codex-cli 0.174.0\n".to_vec()),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));

    block_on(async {
        // LocalUnauthenticated cannot opt into signed-in native mode (no unauthenticated fallback).
        let unauth = prepare(&services, false).await;
        let err = unauth
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap_err();
        assert_eq!(
            err.diagnostic().safe().code(),
            "swallowtail.codex.preparation.signed_in_trusted_project_profile_unsupported"
        );

        // API-key profile is refused.
        let api_key_profile = AccessProfile::new(
            AccessProfileId::new("fixture.codex.api-key").unwrap(),
            CredentialMechanism::ApiKey,
            EntitlementMetering::Unknown,
            EndpointAudience::new("openai").unwrap(),
            SupportAuthority::ProviderSupported,
        );
        let api_key_status = AccessStatus::new(
            api_key_profile.id().clone(),
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            api_key_profile.support_authority(),
        );
        let api_key_integration = prepare_codex(
            CodexPreparationInput::new(
                CodexPreparedDriver::AppServer,
                ConfiguredInstanceId::new("fixture.codex.api-key").unwrap(),
                InstanceRevision::new("1").unwrap(),
                services.execution_host_id().clone(),
                InstalledExecutableTarget::new(
                    ExecutableRef::new("fixture.codex").unwrap(),
                    InterfaceVersionAxis::new(CODEX_CLI_AXIS).unwrap(),
                ),
                EnvironmentRef::new("fixture.env").unwrap(),
                api_key_profile,
                PreparedAccessEvidence::caller_asserted(api_key_status),
            ),
            CodexPreparationProbe::new(
                RequestId::new("prepare-api-key").unwrap(),
                ScopeId::new("prepare-api-key").unwrap(),
                super::super::deadline(),
                DiscoveryCancellation::new(),
            ),
            services.clone(),
        )
        .await
        .unwrap();
        let err = api_key_integration
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap_err();
        assert_eq!(
            err.diagnostic().safe().code(),
            "swallowtail.codex.preparation.signed_in_trusted_project_profile_unsupported"
        );

        // Signed-in integration refuses injected tools and default low-level open_session.
        let signed_in = prepare(&services, true).await;
        let err = signed_in
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, true), GRANT)
            .unwrap_err();
        assert_eq!(
            err.diagnostic().safe().code(),
            "swallowtail.codex.preparation.trusted_project_options_unsupported"
        );
        let prepared = signed_in
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();
        let default_driver =
            crate::CodexAppServerDriver::new(EnvironmentRef::new("fixture.env").unwrap());
        let err = default_driver
            .open_session(
                prepared.plan().clone(),
                prepared.request().clone(),
                services.clone(),
            )
            .await
            .err()
            .unwrap();
        assert_eq!(
            err.diagnostic().code(),
            "swallowtail.codex.app_server.session_access_unsupported"
        );

        // Non-0.179.0 version is refused before spawn.
        let older = prepare(&services, true).await;
        let err = older
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap_err();
        assert_eq!(
            err.diagnostic().safe().code(),
            "swallowtail.codex.preparation.turn_observation_version_unsupported"
        );
    });

    assert_eq!(processes.start_count(), 4);
    fixture.release();
}

#[test]
fn signed_in_native_open_refuses_missing_mixed_masked_and_redirected_auth() {
    let cases: Vec<(Value, Value, Value, &'static str)> = vec![
        // Missing auth (unauthenticated).
        (
            first_party_config(),
            peer::auth_status(None),
            peer::unauthenticated_account(),
            "swallowtail.codex.preflight.unauthenticated",
        ),
        // Mixed: ChatGPT account with API key authMethod.
        (
            first_party_config(),
            peer::auth_status(Some("apikey")),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.conflicting_auth_evidence",
        ),
        // Mixed: ChatGPT account with external token authMethod.
        (
            first_party_config(),
            peer::auth_status(Some("chatgptAuthTokens")),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.external_token_auth",
        ),
        // Mixed: null account with headers authMethod.
        (
            first_party_config(),
            peer::auth_status(Some("headers")),
            peer::unauthenticated_account(),
            "swallowtail.codex.preflight.external_token_auth",
        ),
        // Mixed: ChatGPT account with omitted authMethod.
        (
            first_party_config(),
            peer::auth_status(None),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.conflicting_auth_evidence",
        ),
        // API key auth.
        (
            first_party_config(),
            peer::auth_status(Some("apikey")),
            json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true}),
            "swallowtail.codex.preflight.api_key_auth",
        ),
        // Masked getAuthStatus: requiresOpenaiAuth=false.
        (
            first_party_config(),
            json!({"authMethod": "chatgpt", "authToken": null, "requiresOpenaiAuth": false}),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.conflicting_auth_evidence",
        ),
        // Masked getAuthStatus: omitted requiresOpenaiAuth.
        (
            first_party_config(),
            json!({"authMethod": "chatgpt", "authToken": null}),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.conflicting_auth_evidence",
        ),
        // Masked account/read: requiresOpenaiAuth=false.
        (
            first_party_config(),
            peer::auth_status(Some("chatgpt")),
            json!({
                "account": {"type": "chatgpt", "planType": "team"},
                "userId": peer::ACCOUNT_DETAILS[1],
                "requiresOpenaiAuth": false
            }),
            "swallowtail.codex.preflight.non_openai_provider",
        ),
        // Missing userId.
        (
            first_party_config(),
            peer::auth_status(Some("chatgpt")),
            json!({
                "account": {"type": "chatgpt", "email": peer::ACCOUNT_DETAILS[0], "planType": "plus"},
                "userId": null,
                "requiresOpenaiAuth": true
            }),
            "swallowtail.codex.preflight.missing_account_identity",
        ),
        // Ambiguous workspace plan without workspaceRouting.chatgptAccountId.
        (
            first_party_config(),
            peer::auth_status(Some("chatgpt")),
            json!({
                "account": {"type": "chatgpt", "email": peer::ACCOUNT_DETAILS[0], "planType": "team"},
                "userId": peer::ACCOUNT_DETAILS[1],
                "requiresOpenaiAuth": true,
                "workspaceRouting": null
            }),
            "swallowtail.codex.preflight.ambiguous_workspace_identity",
        ),
        // Wrong model_provider in config/read.
        (
            json!({"config": {"model_provider": "azure"}, "origins": {}}),
            peer::auth_status(Some("chatgpt")),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.non_openai_provider",
        ),
        // Redirected openai_base_url.
        (
            json!({"config": {"model_provider": "openai", "openai_base_url": "https://proxy.invalid/v1"}, "origins": {}}),
            peer::auth_status(Some("chatgpt")),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.redirected_provider_endpoint",
        ),
        // Redirected chatgpt_base_url.
        (
            json!({"config": {"model_provider": "openai", "chatgpt_base_url": "https://proxy.invalid/backend-api/"}, "origins": {}}),
            peer::auth_status(Some("chatgpt")),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.redirected_provider_endpoint",
        ),
        // Redirected model_providers.openai.base_url.
        (
            json!({"config": {"model_provider": "openai", "model_providers": {"openai": {"base_url": "https://proxy.invalid/v1"}}}, "origins": {}}),
            peer::auth_status(Some("chatgpt")),
            peer::chatgpt_account(),
            "swallowtail.codex.preflight.redirected_provider_endpoint",
        ),
    ];

    for (config, status, account, expected_code) in cases {
        let fixture = Fixture::at_cwd(".");
        let root = fixture.root.clone();
        let peer_proc = peer::scripted(move |request, process| {
            let result = match request["method"].as_str() {
                Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
                Some("initialized") => return,
                Some("config/read") => {
                    assert_eq!(
                        request["params"],
                        json!({"includeLayers": false, "cwd": root})
                    );
                    config.clone()
                }
                Some("getAuthStatus") => {
                    assert_eq!(
                        request["params"],
                        json!({"includeToken": false, "refreshToken": false})
                    );
                    status.clone()
                }
                Some("account/read") => {
                    assert_eq!(request["params"], json!({"refreshToken": false}));
                    account.clone()
                }
                other => panic!("open should have refused before {other:?}"),
            };
            peer::reply(process, request, result);
        });
        let processes = Arc::new(ScriptedProcessService::with_processes([
            version_probe(),
            peer_proc.clone(),
        ]));
        let services = fixture
            .services
            .clone()
            .with_process(processes.clone())
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let integration = prepare(&services, true).await;
            let prepared = integration
                .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
                .unwrap();
            let error = prepared.open_session(services).await.err().unwrap();
            assert_eq!(error.diagnostic().code(), expected_code);
            assert_redacted(&format!("{error:?}"), &fixture.root);
            assert_eq!(error.cleanup(), Some(&CleanupOutcome::Clean));
        });
        assert_eq!(peer_proc.force_stop_calls(), 1);
        assert_eq!(peer_proc.wait_calls(), 1);
        assert!(peer::turns(&peer_proc).is_empty());
        fixture.release();
    }
}

#[test]
fn signed_in_native_open_and_resume_refuse_wrong_provider_model_root_and_account_drift() {
    for variant in ["provider", "model", "root"] {
        let fixture = Fixture::at_cwd(".");
        let root = fixture.root.clone();
        let peer_proc = peer::scripted(move |request, process| {
            let result = match request["method"].as_str() {
                Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
                Some("initialized") => return,
                Some("config/read") => first_party_config(),
                Some("getAuthStatus") => peer::auth_status(Some("chatgpt")),
                Some("account/read") => peer::chatgpt_account(),
                Some("thread/start") => {
                    let mut reply = thread_reply(&root);
                    match variant {
                        "provider" => reply["modelProvider"] = json!("azure"),
                        "model" => reply["model"] = json!("substitute-model"),
                        "root" => reply["cwd"] = json!(root.join("other")),
                        _ => unreachable!(),
                    }
                    reply
                }
                other => panic!("unexpected RPC {other:?}"),
            };
            peer::reply(process, request, result);
        });
        let services = fixture
            .services
            .clone()
            .with_process(Arc::new(ScriptedProcessService::with_processes([
                version_probe(),
                peer_proc.clone(),
            ])))
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let integration = prepare(&services, true).await;
            let prepared = integration
                .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
                .unwrap();
            let error = prepared.open_session(services).await.err().unwrap();
            let expected = match variant {
                "provider" => "swallowtail.codex.preflight.resume_drift",
                "model" => "swallowtail.codex.app_server.effective_model_drift",
                "root" => "swallowtail.codex.app_server.trusted_project_policy_drift",
                _ => unreachable!(),
            };
            assert_eq!(error.diagnostic().code(), expected);
            assert_redacted(&format!("{error:?}"), &fixture.root);
            assert_eq!(error.cleanup(), Some(&CleanupOutcome::Clean));
        });
        assert_eq!(peer_proc.force_stop_calls(), 1);
        assert_eq!(peer_proc.wait_calls(), 1);
        fixture.release();
    }

    // Resume refuses account/workspace drift before thread/read and thread/resume,
    // and refuses retained root mismatch before thread/resume.
    let fixture = Fixture::at_cwd(".");
    let seed = signed_in_journey_peer(&fixture, false);
    let root_for_drift = fixture.root.clone();
    let drifted_account_peer = peer::scripted(move |request, process| {
        let result = match request["method"].as_str() {
            Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
            Some("initialized") => return,
            Some("config/read") => {
                assert_eq!(request["params"]["cwd"], json!(root_for_drift));
                first_party_config()
            }
            Some("getAuthStatus") => peer::auth_status(Some("chatgpt")),
            Some("account/read") => {
                let mut other = peer::chatgpt_account();
                other["workspaceRouting"]["chatgptAccountId"] = json!("different-workspace-id");
                other
            }
            other => panic!("resume with drifted workspace should stop before {other:?}"),
        };
        peer::reply(process, request, result);
    });
    let root_for_relocated = fixture.root.clone();
    let relocated_peer = peer::scripted(move |request, process| {
        let result = match request["method"].as_str() {
            Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
            Some("initialized") => return,
            Some("config/read") => first_party_config(),
            Some("getAuthStatus") => peer::auth_status(Some("chatgpt")),
            Some("account/read") => peer::chatgpt_account(),
            Some("thread/read") => {
                json!({"thread": {"id": THREAD, "cwd": root_for_relocated.join("relocated")}})
            }
            other => panic!("resume with relocated root should stop before {other:?}"),
        };
        peer::reply(process, request, result);
    });
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        seed.clone(),
        drifted_account_peer.clone(),
        relocated_peer.clone(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));
    block_on(async {
        let integration = prepare(&services, true).await;
        let prepared = integration
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();
        let session = prepared.open_session(services.clone()).await.unwrap();
        let binding = session.resume_binding().unwrap().clone();
        let fingerprint: CodexAccountFingerprint = session.auth_evidence().fingerprint().clone();
        seed.close_output();
        close(Box::new(session), &services).await;

        let drift_err = prepared
            .resume_session(
                RequestId::new("resume-workspace-drift").unwrap(),
                binding.clone(),
                fingerprint.clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            drift_err.diagnostic().code(),
            "swallowtail.codex.preflight.account_mismatch"
        );
        assert_redacted(&format!("{drift_err:?}"), &fixture.root);
        assert_eq!(drift_err.cleanup(), Some(&CleanupOutcome::Clean));
        assert_eq!(
            peer::methods(&drifted_account_peer),
            [
                "initialize",
                "initialized",
                "config/read",
                "getAuthStatus",
                "account/read"
            ]
        );

        let root_err = prepared
            .resume_session(
                RequestId::new("resume-root-drift").unwrap(),
                binding,
                fingerprint,
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            root_err.diagnostic().code(),
            "swallowtail.codex.app_server.trusted_project_retained_root_mismatch"
        );
        assert_redacted(&format!("{root_err:?}"), &fixture.root);
        assert_eq!(root_err.cleanup(), Some(&CleanupOutcome::Clean));
        assert_eq!(
            peer::methods(&relocated_peer),
            [
                "initialize",
                "initialized",
                "config/read",
                "getAuthStatus",
                "account/read",
                "thread/read"
            ]
        );
    });
    assert_eq!(drifted_account_peer.force_stop_calls(), 1);
    assert_eq!(drifted_account_peer.wait_calls(), 1);
    assert_eq!(relocated_peer.force_stop_calls(), 1);
    assert_eq!(relocated_peer.wait_calls(), 1);
    fixture.release();
}

#[test]
fn signed_in_native_dispatch_refuses_pre_turn_drift_and_expires_pending_grants_on_drift() {
    // Part 1: Pre-turn dispatch recheck catches silent config/auth/account drift before turn/start.
    for drift_kind in ["endpoint", "auth_mode", "account", "plan"] {
        let fixture = Fixture::at_cwd(".");
        let root = fixture.root.clone();
        let reads = Arc::new(AtomicUsize::new(0));
        let reads_for_peer = Arc::clone(&reads);
        let peer_proc = peer::scripted(move |request, process| {
            let result = match request["method"].as_str() {
                Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
                Some("initialized") => return,
                Some("config/read") => {
                    let count = reads_for_peer.fetch_add(1, Ordering::SeqCst);
                    if count > 0 && drift_kind == "endpoint" {
                        json!({"config": {"model_provider": "openai", "openai_base_url": "https://proxy.invalid/v1"}, "origins": {}})
                    } else {
                        first_party_config()
                    }
                }
                Some("getAuthStatus") => {
                    if reads_for_peer.load(Ordering::SeqCst) > 1 && drift_kind == "auth_mode" {
                        peer::auth_status(Some("apikey"))
                    } else {
                        peer::auth_status(Some("chatgpt"))
                    }
                }
                Some("account/read") => {
                    if reads_for_peer.load(Ordering::SeqCst) > 1 {
                        let mut acc = peer::chatgpt_account();
                        match drift_kind {
                            "account" => acc["userId"] = json!("different-person"),
                            "plan" => acc["account"]["planType"] = json!("enterprise"),
                            _ => {}
                        }
                        acc
                    } else {
                        peer::chatgpt_account()
                    }
                }
                Some("thread/start") => thread_reply(&root),
                Some("turn/start") => panic!("turn/start must not run after {drift_kind} drift"),
                other => panic!("unexpected RPC {other:?}"),
            };
            peer::reply(process, request, result);
        });
        let services = fixture
            .services
            .clone()
            .with_process(Arc::new(ScriptedProcessService::with_processes([
                version_probe(),
                peer_proc.clone(),
            ])))
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let integration = prepare(&services, true).await;
            let prepared = integration
                .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
                .unwrap();
            let mut session = prepared.open_session(services.clone()).await.unwrap();
            let err: RuntimeFailure = session
                .start_turn(turn_request("blocked"), services.clone())
                .await
                .err()
                .unwrap();
            let expected = match drift_kind {
                "endpoint" => "swallowtail.codex.preflight.redirected_provider_endpoint",
                "auth_mode" => "swallowtail.codex.preflight.conflicting_auth_evidence",
                "account" => "swallowtail.codex.preflight.account_mismatch",
                "plan" => "swallowtail.codex.preflight.account_changed",
                _ => unreachable!(),
            };
            assert_eq!(err.diagnostic().code(), expected);
            assert_redacted(&format!("{err:?}"), &fixture.root);
            peer_proc.close_output();
            close(Box::new(session), &services).await;
        });
        assert!(peer::turns(&peer_proc).is_empty());
        assert_eq!(peer_proc.wait_calls(), 1);
        fixture.release();
    }

    // Part 2: Drift while a command approval is pending (account/updated or model/rerouted)
    // expires the pending grant immediately, rejects it on the wire, withholds output,
    // and blocks subsequent turns on account invalidation.
    for pending_drift in ["account_switch", "routing_ready", "model_rerouted"] {
        let fixture = Fixture::at_cwd(".");
        let root = fixture.root.clone();
        let saw_rejected_approval = Arc::new(AtomicBool::new(false));
        let saw_rejected_for_peer = Arc::clone(&saw_rejected_approval);
        let peer_proc = peer::scripted(move |request, process| match request["method"].as_str() {
            Some("initialize") => peer::reply(
                process,
                request,
                json!({"userAgent": "codex-app-server/0.179.0"}),
            ),
            Some("initialized") => {}
            Some("config/read") => peer::reply(process, request, first_party_config()),
            Some("getAuthStatus") => {
                peer::reply(process, request, peer::auth_status(Some("chatgpt")))
            }
            Some("account/read") => peer::reply(process, request, peer::chatgpt_account()),
            Some("thread/start") => peer::reply(process, request, thread_reply(&root)),
            Some("turn/start") => {
                let turn = request["params"]["input"][0]["text"].as_str().unwrap();
                peer::reply(process, request, json!({"turn": {"id": turn}}));
                peer::push(
                    process,
                    json!({
                        "id": "pending-approval-1",
                        "method": "item/commandExecution/requestApproval",
                        "params": {
                            "threadId": THREAD,
                            "turnId": turn,
                            "itemId": "native-check",
                            "startedAtMs": 1,
                            "kind": "command",
                            "command": CHECK,
                            "cwd": root,
                            "environmentId": "local",
                            "availableDecisions": ["accept", "decline", "cancel"]
                        }
                    }),
                );
            }
            None => {
                assert_eq!(request["id"], json!("pending-approval-1"));
                assert!(
                    request.get("error").is_some(),
                    "expired pending approval must be rejected, never accepted: {request}"
                );
                saw_rejected_for_peer.store(true, Ordering::SeqCst);
                peer::finish(process, "pending-drift", "Unconfirmed output");
            }
            other => panic!("unexpected RPC {other:?}"),
        });
        let services = fixture
            .services
            .clone()
            .with_process(Arc::new(ScriptedProcessService::with_processes([
                version_probe(),
                peer_proc.clone(),
            ])))
            .with_task(Arc::new(FakeTaskService::threaded()));
        block_on(async {
            let integration = prepare(&services, true).await;
            let prepared = integration
                .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
                .unwrap();
            let mut session = prepared.open_session(services.clone()).await.unwrap();
            let mut turn = session
                .start_turn(turn_request("pending-drift"), services.clone())
                .await
                .unwrap();
            let mut callbacks = turn.take_callbacks().unwrap();
            let mut requests = callbacks.take_requests().unwrap();
            let req = requests.next().await.unwrap().unwrap();

            // Inject drift while the approval is pending.
            match pending_drift {
                "account_switch" => peer::push(
                    &peer_proc,
                    json!({
                        "method": "account/updated",
                        "params": {"authMode": "apikey", "planType": null, "reason": "authModeChanged"}
                    }),
                ),
                "routing_ready" => peer::push(
                    &peer_proc,
                    json!({
                        "method": "account/updated",
                        "params": {"authMode": "chatgpt", "planType": "team", "reason": "workspaceRoutingReady"}
                    }),
                ),
                "model_rerouted" => peer::push(
                    &peer_proc,
                    json!({
                        "method": "model/rerouted",
                        "params": {
                            "threadId": THREAD,
                            "turnId": "pending-drift",
                            "fromModel": MODEL,
                            "toModel": "substitute-model",
                            "reason": "highRiskCyberActivity"
                        }
                    }),
                ),
                _ => unreachable!(),
            }

            // Wait for the callback stream to close (proving immediate abandonment).
            assert!(requests.next().await.is_none());
            // Consumer's late accept must fail because the grant expired on drift.
            assert!(
                callbacks
                    .responder()
                    .respond(success(&req, r#"{"decision":"accept"}"#))
                    .await
                    .is_err()
            );

            let (outcome, _) = settle(turn).await;
            assert!(
                matches!(outcome.status(), TerminalStatus::ProviderFailed(_)),
                "expected ProviderFailed after {pending_drift}, got {:?}",
                outcome.status()
            );
            assert!(outcome.output().is_none());
            assert!(saw_rejected_approval.load(Ordering::SeqCst));
            assert!(!fixture.root.join("checked").exists());

            if pending_drift == "account_switch" {
                let next_err = session
                    .start_turn(turn_request("after-invalidation"), services.clone())
                    .await
                    .err()
                    .unwrap();
                assert_eq!(
                    next_err.diagnostic().code(),
                    "swallowtail.codex.preflight.account_changed"
                );
            }

            peer_proc.close_output();
            close(Box::new(session), &services).await;
        });
        assert_eq!(peer_proc.wait_calls(), 1);
        fixture.release();
    }
}

async fn prepare_with_instance_and_profile(
    services: &swallowtail_runtime::HostServices,
    instance_id: &str,
    profile: AccessProfile,
) -> CodexPreparedIntegration {
    let status = AccessStatus::new(
        profile.id().clone(),
        CredentialState::Ready,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        profile.support_authority(),
    );
    prepare_codex(
        CodexPreparationInput::new(
            CodexPreparedDriver::AppServer,
            ConfiguredInstanceId::new(instance_id).unwrap(),
            InstanceRevision::new("1").unwrap(),
            services.execution_host_id().clone(),
            InstalledExecutableTarget::new(
                ExecutableRef::new("fixture.codex").unwrap(),
                InterfaceVersionAxis::new(CODEX_CLI_AXIS).unwrap(),
            ),
            EnvironmentRef::new("fixture-isolated-stdio").unwrap(),
            profile,
            PreparedAccessEvidence::caller_asserted(status),
        ),
        CodexPreparationProbe::new(
            RequestId::new("prepare-cross-profile").unwrap(),
            ScopeId::new("prepare-cross-profile").unwrap(),
            super::super::deadline(),
            DiscoveryCancellation::new(),
        ),
        services.clone(),
    )
    .await
    .unwrap()
}

#[test]
fn signed_in_native_resume_refuses_unauthenticated_and_cross_profile_bindings() {
    let fixture = Fixture::at_cwd(".");
    let unauth_seed = super::scripted_peer(&fixture, false, None);
    let signed_in_seed = signed_in_journey_peer(&fixture, false);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        unauth_seed.clone(),
        version_probe(),
        signed_in_seed.clone(),
        version_probe(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));

    block_on(async {
        let shared_instance = "fixture.shared-instance";
        let unauth_profile = AccessProfile::new(
            AccessProfileId::new("fixture.local-unauth").unwrap(),
            CredentialMechanism::LocalUnauthenticated,
            EntitlementMetering::LocalCompute,
            EndpointAudience::new("fixture-peer").unwrap(),
            SupportAuthority::IntegrationMaintainerSupported,
        );
        let unauth_integration =
            prepare_with_instance_and_profile(&services, shared_instance, unauth_profile).await;
        let unauth_prepared = unauth_integration
            .prepare_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();
        let unauth_session = unauth_prepared
            .open_session(services.clone())
            .await
            .unwrap();
        let unauth_binding = unauth_session.resume_binding().unwrap().clone();
        unauth_seed.close_output();
        close(unauth_session, &services).await;

        let profile_a = codex_chatgpt_subscription_access_profile(
            AccessProfileId::new("fixture.chatgpt.profile-a").unwrap(),
        );
        let integration_a =
            prepare_with_instance_and_profile(&services, shared_instance, profile_a).await;
        let prepared_a = integration_a
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();
        let session_a = prepared_a.open_session(services.clone()).await.unwrap();
        let binding_a = session_a.resume_binding().unwrap().clone();
        let fingerprint = session_a.auth_evidence().fingerprint().clone();
        signed_in_seed.close_output();
        close(Box::new(session_a), &services).await;

        let profile_b = codex_chatgpt_subscription_access_profile(
            AccessProfileId::new("fixture.chatgpt.profile-b").unwrap(),
        );
        let integration_b =
            prepare_with_instance_and_profile(&services, shared_instance, profile_b).await;
        let prepared_b = integration_b
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();

        assert_eq!(processes.start_count(), 5);

        // Resuming a LocalUnauthenticated binding (same instance/host/model/resource/policy)
        // on the signed-in path must fail closed before process start.
        let unauth_err = prepared_a
            .resume_session(
                RequestId::new("resume-from-unauth").unwrap(),
                unauth_binding,
                fingerprint.clone(),
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            unauth_err.diagnostic().code(),
            "swallowtail.codex.app_server.resume_binding_mismatch"
        );
        assert_eq!(processes.start_count(), 5);

        // Resuming a binding issued under a different AccessProfileId (same instance/host/
        // model/resource/policy) must also fail closed before process start.
        let cross_profile_err = prepared_b
            .resume_session(
                RequestId::new("resume-from-profile-a").unwrap(),
                binding_a,
                fingerprint,
                services.clone(),
            )
            .unwrap()
            .await
            .err()
            .unwrap();
        assert_eq!(
            cross_profile_err.diagnostic().code(),
            "swallowtail.codex.app_server.resume_binding_mismatch"
        );
        assert_eq!(processes.start_count(), 5);
    });

    fixture.release();
}

#[test]
fn signed_in_native_workspace_routing_ready_reverification_and_bound() {
    // Part 1: Startup workspaceRoutingReady during open retries and succeeds when identity
    // matches, and a follow-up turn after a mid-turn workspaceRoutingReady re-verifies and
    // completes cleanly.
    let fixture = Fixture::at_cwd(".");
    let root = fixture.root.clone();
    let account_reads = Arc::new(AtomicUsize::new(0));
    let account_reads_for_peer = Arc::clone(&account_reads);
    let routing_peer = peer::scripted(move |request, process| match request["method"].as_str() {
        Some("initialize") => peer::reply(
            process,
            request,
            json!({"userAgent": "codex-app-server/0.179.0"}),
        ),
        Some("initialized") => {}
        Some("config/read") => peer::reply(process, request, first_party_config()),
        Some("getAuthStatus") => peer::reply(process, request, peer::auth_status(Some("chatgpt"))),
        Some("account/read") => {
            let n = account_reads_for_peer.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                peer::push(
                    process,
                    json!({
                        "method": "account/updated",
                        "params": {"authMode": "chatgpt", "planType": "team", "reason": "workspaceRoutingReady"}
                    }),
                );
            }
            peer::reply(process, request, peer::chatgpt_account());
        }
        Some("thread/start") => peer::reply(process, request, thread_reply(&root)),
        Some("turn/start") => {
            let turn = request["params"]["input"][0]["text"].as_str().unwrap();
            peer::reply(process, request, json!({"turn": {"id": turn}}));
            if turn == "first-routing-ready" {
                peer::push(
                    process,
                    json!({
                        "method": "account/updated",
                        "params": {"authMode": "chatgpt", "planType": "team", "reason": "workspaceRoutingReady"}
                    }),
                );
                peer::finish(process, turn, "Unconfirmed output");
            } else {
                peer::finish(process, turn, "Confirmed after re-verification.");
            }
        }
        other => panic!("unexpected RPC {other:?}"),
    });

    // Part 2: Repeated workspaceRoutingReady exceeding MAX_ROUTING_READY_REVERIFICATIONS
    // fails closed with account_changed before thread/start.
    let exhausted_peer = peer::scripted(move |request, process| {
        let result = match request["method"].as_str() {
            Some("initialize") => json!({"userAgent": "codex-app-server/0.179.0"}),
            Some("initialized") => return,
            Some("config/read") => first_party_config(),
            Some("getAuthStatus") => peer::auth_status(Some("chatgpt")),
            Some("account/read") => {
                peer::push(
                    process,
                    json!({
                        "method": "account/updated",
                        "params": {"authMode": "chatgpt", "planType": "team", "reason": "workspaceRoutingReady"}
                    }),
                );
                peer::chatgpt_account()
            }
            other => panic!("exhausted routing re-verification should stop before {other:?}"),
        };
        peer::reply(process, request, result);
    });

    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        routing_peer.clone(),
        exhausted_peer.clone(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));

    block_on(async {
        let integration = prepare(&services, true).await;
        let prepared = integration
            .prepare_signed_in_trusted_project_session(profile_input(&fixture, false), GRANT)
            .unwrap();

        let mut session = prepared.open_session(services.clone()).await.unwrap();
        assert_eq!(account_reads.load(Ordering::SeqCst), 2);

        let first = session
            .start_turn(turn_request("first-routing-ready"), services.clone())
            .await
            .unwrap();
        let (first_outcome, _) = settle(first).await;
        assert!(matches!(
            first_outcome.status(),
            TerminalStatus::ProviderFailed(_)
        ));
        assert!(first_outcome.output().is_none());

        // Follow-up turn re-verifies via config/read + getAuthStatus + account/read
        // and succeeds once the same bound account/plan is confirmed.
        let second = session
            .start_turn(turn_request("after-routing-ready"), services.clone())
            .await
            .unwrap();
        let (second_outcome, _) = settle(second).await;
        assert_eq!(second_outcome.status(), &TerminalStatus::Completed);
        assert_eq!(
            second_outcome.output().unwrap().as_str(),
            "Confirmed after re-verification."
        );
        routing_peer.close_output();
        close(Box::new(session), &services).await;

        let exhausted_err = prepared.open_session(services).await.err().unwrap();
        assert_eq!(
            exhausted_err.diagnostic().code(),
            "swallowtail.codex.preflight.account_changed"
        );
        assert_redacted(&format!("{exhausted_err:?}"), &fixture.root);
        assert_eq!(exhausted_err.cleanup(), Some(&CleanupOutcome::Clean));
    });

    assert_eq!(routing_peer.wait_calls(), 1);
    assert_eq!(exhausted_peer.force_stop_calls(), 1);
    assert_eq!(exhausted_peer.wait_calls(), 1);
    assert!(peer::turns(&exhausted_peer).is_empty());
    fixture.release();
}

fn thread_reply(root: &std::path::Path) -> Value {
    json!({
        "thread": {"id": THREAD},
        "cwd": root,
        "runtimeWorkspaceRoots": [root],
        "instructionSources": [root.join("AGENTS.md")],
        "model": MODEL,
        "modelProvider": "openai",
        "approvalPolicy": policy(),
        "approvalsReviewer": "user",
        "sandbox": {
            "type": "workspaceWrite",
            "writableRoots": [],
            "networkAccess": false,
            "excludeSlashTmp": true,
            "excludeTmpdirEnvVar": true
        }
    })
}

fn signed_in_journey_peer(fixture: &Fixture, resume: bool) -> ScriptedProcess {
    let root = fixture.root.clone();
    peer::scripted(move |request, process| {
        let params = &request["params"];
        match request["method"].as_str() {
            Some("initialize") => {
                assert_eq!(params["capabilities"]["experimentalApi"], true);
                peer::reply(
                    process,
                    request,
                    json!({"userAgent": "codex-app-server/0.179.0"}),
                );
            }
            Some("initialized") => {}
            Some("config/read") => {
                assert_eq!(params, &json!({"includeLayers": false, "cwd": root}));
                peer::reply(process, request, first_party_config());
            }
            Some("getAuthStatus") => {
                assert_eq!(
                    params,
                    &json!({"includeToken": false, "refreshToken": false})
                );
                peer::reply(process, request, peer::auth_status(Some("chatgpt")));
            }
            Some("account/read") => {
                assert_eq!(params, &json!({"refreshToken": false}));
                peer::reply(process, request, peer::chatgpt_account());
            }
            Some("thread/read") => {
                assert!(resume);
                assert_eq!(params, &json!({"threadId": THREAD, "includeTurns": false}));
                peer::reply(
                    process,
                    request,
                    json!({"thread": {"id": THREAD, "cwd": root}}),
                );
            }
            Some("thread/start" | "thread/resume") => {
                assert_eq!(params["approvalPolicy"], policy());
                assert_eq!(params["approvalsReviewer"], "user");
                assert_eq!(params["sandbox"], "workspace-write");
                assert_eq!(params["cwd"], json!(root));
                assert_eq!(params["runtimeWorkspaceRoots"], json!([root]));
                assert!(params.get("dynamicTools").is_none());
                assert!(params.get("developerInstructions").is_none());
                assert!(params.get("selectedSkillBundle").is_none());
                assert!(params.get("permissions").is_none());
                assert_eq!(params["config"]["web_search"], "disabled");
                if resume {
                    assert_eq!(request["method"], "thread/resume");
                    assert_eq!(params["threadId"], THREAD);
                    assert_eq!(params["excludeTurns"], true);
                } else {
                    assert_eq!(request["method"], "thread/start");
                }
                peer::reply(process, request, thread_reply(&root));
            }
            Some("turn/start") => {
                assert_eq!(params["threadId"], THREAD);
                assert_eq!(
                    params["environments"],
                    json!([{"environmentId": "local", "cwd": root, "runtimeWorkspaceRoots": [root]}])
                );
                assert_eq!(params["sandboxPolicy"]["writableRoots"], json!([root]));
                let turn = params["input"][0]["text"].as_str().unwrap();
                peer::reply(process, request, json!({"turn": {"id": turn}}));
                match turn {
                    "draft" | "revise" => {
                        assert!(root.join("AGENTS.md").is_file());
                        assert!(
                            root.join(".agents/skills/fixture-authoring/SKILL.md")
                                .is_file()
                        );
                        let text = if turn == "draft" { FIRST } else { REVISION };
                        fs::write(root.join(DRAFT), text).unwrap();
                        peer::push(
                            process,
                            json!({
                                "method": "item/completed",
                                "params": {"threadId": THREAD, "turnId": turn, "item": {
                                    "id": "draft-change", "type": "fileChange", "status": "completed",
                                    "changes": [{"path": DRAFT, "kind": "update", "diff": "@@ -1 +1 @@"}]
                                }}
                            }),
                        );
                        peer::finish(process, turn, text);
                    }
                    "deny" | "approve" | "interrupt" | "resume-approve" => {
                        let (id, command) = match turn {
                            "deny" => (json!(17), CHECK),
                            "approve" => (json!("17"), CHECK),
                            "interrupt" => (json!("signed-in-interrupt"), CHECK),
                            "resume-approve" => (json!("signed-in-resumed-check"), RESUME_CHECK),
                            _ => unreachable!(),
                        };
                        peer::push(
                            process,
                            json!({
                                "id": id,
                                "method": "item/commandExecution/requestApproval",
                                "params": {
                                    "threadId": THREAD,
                                    "turnId": turn,
                                    "itemId": format!("item-{turn}"),
                                    "startedAtMs": 1,
                                    "kind": "command",
                                    "command": command,
                                    "cwd": root,
                                    "environmentId": "local",
                                    "availableDecisions": ["accept", "decline", "cancel"]
                                }
                            }),
                        );
                    }
                    other => panic!("unexpected signed-in turn {other}"),
                }
            }
            Some("turn/interrupt") => {
                assert_eq!(params["turnId"], "interrupt");
                peer::reply(process, request, json!({}));
                peer::terminal(process, "interrupt", "interrupted");
            }
            None => match &request["id"] {
                id if *id == 17 => {
                    assert_eq!(request["result"], json!({"decision": "decline"}));
                    assert!(!root.join("checked").exists());
                    peer::finish(process, "deny", "Check declined.");
                }
                id if *id == "17" => {
                    assert_eq!(request["result"], json!({"decision": "accept"}));
                    assert!(
                        Command::new("/usr/bin/touch")
                            .arg("checked")
                            .env_clear()
                            .current_dir(&root)
                            .status()
                            .unwrap()
                            .success()
                    );
                    peer::finish(process, "approve", "Check verified.");
                }
                id if *id == "signed-in-resumed-check" => {
                    assert_eq!(request["result"], json!({"decision": "accept"}));
                    assert!(
                        Command::new("/usr/bin/touch")
                            .arg("resumed-checked")
                            .env_clear()
                            .current_dir(&root)
                            .status()
                            .unwrap()
                            .success()
                    );
                    peer::finish(process, "resume-approve", "Resumed check verified.");
                }
                id if *id == "signed-in-interrupt" => {
                    assert!(request.get("error").is_some());
                }
                other => panic!("unexpected approval response {other}"),
            },
            other => panic!("unexpected signed-in native RPC {other:?}"),
        }
    })
}
