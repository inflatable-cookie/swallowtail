//! One consumer-owned authoring flow against a scripted app-server. The discovery
//! connection is separate because the prepared facade does not expose its RPC pump.

use super::{Fixture, deadline, refused, selection};
use crate::chatgpt_preflight::TrustedChatgptGate;
use crate::workspace_discovery::WorkspaceDiscovery;
use crate::workspace_discovery::approved_references::{self, Manifest, Refusal, SELECTIONS};
use crate::{
    CODEX_CLI_AXIS, CodexChatgptPreflightOutcome, CodexChatgptPreflightRequest,
    CodexModelSelection, CodexPreflightBlocker, CodexPreparationInput, CodexPreparationProbe,
    CodexPreparedDriver, CodexPreparedIntegration, CodexSessionProfileInput,
    codex_chatgpt_subscription_access_profile, prepare_codex, rpc::RpcConnection,
};
use futures_executor::block_on;
use futures_util::{StreamExt, join};
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::sync::Arc;
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, InstanceRevision, InterfaceVersionAxis, ModelId, ModelRouteId,
    ModelRouteRevision, RuntimeReadiness, SupportAuthority,
};
use swallowtail_runtime::{
    CallbackFailureKind, CallbackPayload, CallbackRequest, CallbackRequestKind, CallbackResponse,
    CallbackResult, CancellationAcknowledgement, CleanupOutcome, DiscoveryCancellation,
    EnvironmentRef, ExecutableRef, HostServices, InstalledExecutableTarget,
    InteractiveSessionDriver, InteractiveSessionHandle, OperationContent, PreparedAccessEvidence,
    RequestId, RuntimeEvent, RuntimeEventKind, RuntimeTurnId, SchemaDocument, ScopeId,
    SessionCleanupRequest, SessionOptions, TerminalOutcome, TerminalStatus, ToolDeclaration,
    TurnRequest,
};
use swallowtail_testkit::{FakeTaskService, ScriptedProcess, ScriptedProcessService};

#[path = "native_authoring.rs"]
mod native_authoring;
#[path = "authoring_peer.rs"]
mod peer;
#[path = "post_resume_editing.rs"]
mod post_resume_editing;

const MODEL: &str = "fixture-selected-model";
const THREAD: &str = "fixture-authoring-thread";
const TOOL: &str = "author_draft";
const DRAFT: &str = "draft.md";
const INITIAL: &str = "# Draft\n";
const GUIDE: approved_references::Selection = SELECTIONS[1];

#[test]
fn prepared_authoring_journey_preserves_the_reviewed_edit_at_adoption_boundaries() {
    let fixture = Fixture::at_cwd(".");
    let git = Command::new("/usr/bin/git")
        .args(["init", "--quiet", "--template="])
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .current_dir(&fixture.root)
        .output()
        .unwrap();
    assert!(git.status.success(), "{:?}", git.stderr);
    assert!(fixture.root.join(".git/HEAD").is_file());
    approved_references::seed(&fixture.root).unwrap();
    let descriptor = fixture.target.join("SKILL.md");
    let passive_skill = fs::read_to_string(&descriptor).unwrap();
    fs::write(
        &descriptor,
        format!("{passive_skill}\n[Guide]({})\n", GUIDE.literal),
    )
    .unwrap();
    let draft = fixture.root.join(DRAFT);
    fs::write(&draft, INITIAL).unwrap();

    let trusted_probe = peer::preflight();
    let trusted_open = peer::preflight();
    let (authoring, opened_thread) = peer::authoring(&fixture, false);
    let (resumed, resumed_thread) = peer::authoring(&fixture, true);
    let processes = Arc::new(ScriptedProcessService::with_processes([
        version_probe(),
        trusted_probe.clone(),
        trusted_open.clone(),
        version_probe(),
        authoring.clone(),
        resumed.clone(),
    ]));
    let services = fixture
        .services
        .clone()
        .with_process(processes.clone())
        .with_task(Arc::new(FakeTaskService::threaded()));

    let discovery_peer = Arc::new(fixture.peer(fixture.config_reply(), fixture.list_reply(), None));
    let discovery_rpc = RpcConnection::new(discovery_peer.clone(), services.clone());
    block_on(async {
        prove_trusted_refusal(&fixture, &services, &trusted_probe, &trusted_open).await;
        assert_eq!(fs::read_to_string(&draft).unwrap(), INITIAL);

        // This is a separate local, non-trusted fixture instance and access profile.
        let integration = prepare(&services, false).await;
        let bounded = integration
            .prepare_bounded_workspace_session(profile_input(&fixture, true))
            .err()
            .unwrap();
        assert_eq!(
            bounded.diagnostic().safe().code(),
            "swallowtail.preflight_rejected"
        );
        assert_eq!(
            bounded.diagnostic().safe().message(),
            "Bounded writable sessions cannot declare consumer tools"
        );
        assert_eq!(processes.start_count(), 4);
        let prepared = integration
            .prepare_read_only_session(profile_input(&fixture, true))
            .unwrap();
        let discovery_pump = discovery_rpc.clone();
        let journey = async {
            discovery_rpc.initialize(true).await.unwrap();
            let skills = selection(&[]);
            let mut wrong = fixture.binding(&skills);
            wrong.root = fixture.root.parent().unwrap();
            let before = discovery_peer.written_stdin();
            refused(
                WorkspaceDiscovery::discover(&discovery_rpc, wrong, deadline()).await,
                "path",
            );
            assert_eq!(discovery_peer.written_stdin(), before);
            let discovery =
                WorkspaceDiscovery::discover(&discovery_rpc, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();

            let mut session = prepared.open_session(services.clone()).await.unwrap();
            let binding = session.resume_binding().unwrap().clone();
            assert_eq!(binding.provider_session_ref().as_provider_value(), THREAD);
            let thread = opened_thread.get().unwrap();
            let mut wrong_thread = thread.clone();
            wrong_thread["cwd"] = json!(fixture.root.parent().unwrap());
            refused(
                discovery.revalidate(deadline(), Some(&wrong_thread)).await,
                "instructions",
            );
            let mut manifest =
                Manifest::approve(&discovery, super::SKILL, &[GUIDE], deadline()).unwrap();
            let receipt = manifest
                .read(&discovery, &fixture.lease, GUIDE.literal, Some(thread))
                .await
                .unwrap();
            assert_eq!(receipt, approved_references::expected_receipts()[1]);
            assert!(matches!(
                manifest
                    .read(&discovery, &fixture.lease, GUIDE.literal, Some(thread))
                    .await,
                Err(Refusal::Unapproved)
            ));
            let citation = receipt.text.lines().next().unwrap();
            let first = format!("# Draft\n\nSource: {citation}\n");
            let revised = format!("{first}\nReviewed by the fixture consumer.\n");

            let stale = author(&fixture, &mut *session, &services, "draft", &first, None).await;
            assert_eq!(fs::read_to_string(&draft).unwrap(), first);
            discovery
                .revalidate(deadline(), Some(thread))
                .await
                .unwrap();
            author(
                &fixture,
                &mut *session,
                &services,
                "revise",
                &revised,
                Some(stale),
            )
            .await;
            assert_eq!(fs::read_to_string(&draft).unwrap(), revised);

            deny_and_interrupt(&mut *session, &services, &draft, &revised).await;
            assert_eq!(fs::read_to_string(&draft).unwrap(), revised);
            observe_failed_turn(
                &mut *session,
                &services,
                "reroute",
                "swallowtail.codex.app_server.model_rerouted",
            )
            .await;
            assert_eq!(fs::read_to_string(&draft).unwrap(), revised);
            observe_failed_turn(
                &mut *session,
                &services,
                "account",
                "swallowtail.codex.app_server.account_invalidated",
            )
            .await;
            let blocked = session
                .start_turn(turn_request("after-account-change"), services.clone())
                .await
                .err()
                .unwrap();
            assert_eq!(
                blocked.diagnostic().code(),
                "swallowtail.codex.preflight.account_changed"
            );
            // The scripted process cannot observe stdin EOF as a native child
            // would. End its output explicitly so close can join the pump.
            authoring.close_output();
            close(session, &services).await;
            assert_eq!(
                peer::turns(&authoring),
                ["draft", "revise", "deny", "interrupt", "reroute", "account"]
            );
            assert_eq!(fs::read_to_string(&draft).unwrap(), revised);

            // Resume the binding actually returned by this session. Keeping its
            // tools is refused before launch; removing the declarations permits a
            // tool-free attachment, which still cannot service a requested edit.
            let launches = processes.start_count();
            let refusal = prepared
                .resume_session(
                    RequestId::new("resume-with-tools").unwrap(),
                    binding.clone(),
                    services.clone(),
                )
                .err()
                .unwrap();
            assert_eq!(
                refusal.diagnostic().safe().code(),
                "swallowtail.codex.preparation.resume_tools_unsupported"
            );
            assert_eq!(processes.start_count(), launches);
            assert!(resumed.written_stdin().is_empty());
            discovery
                .revalidate(deadline(), Some(thread))
                .await
                .unwrap();
            let tool_free = integration
                .prepare_read_only_session(profile_input(&fixture, false))
                .unwrap();
            let mut attached = tool_free
                .resume_session(
                    RequestId::new("resume-tool-free").unwrap(),
                    binding,
                    services.clone(),
                )
                .unwrap()
                .await
                .unwrap();
            assert_eq!(
                attached.provider_session_ref().unwrap().as_provider_value(),
                THREAD
            );
            discovery
                .revalidate(deadline(), Some(resumed_thread.get().unwrap()))
                .await
                .unwrap();
            let mut turn = attached
                .start_turn(turn_request("revise-after-resume"), services.clone())
                .await
                .unwrap();
            assert!(turn.take_callbacks().is_none());
            let (end, _) = settle(turn).await;
            assert!(
                matches!(
                    end.status(), TerminalStatus::RuntimeFailed(diagnostic)
                    if diagnostic.code() == "swallowtail.codex.app_server.callback_tool_undeclared"
                ),
                "{:?}",
                end.status()
            );
            assert!(end.output().is_none());
            close(attached, &services).await;
            assert_eq!(fs::read_to_string(&draft).unwrap(), revised);
            assert_eq!(peer::turns(&resumed), ["revise-after-resume"]);

            // Process and snapshot ownership are separate. Invalidate the
            // discovery connection through its own wire, then refuse reuse.
            discovery_peer.push_stdout(b"{\"method\":\"skills/changed\",\"params\":{}}\n".to_vec());
            discovery_rpc
                .request("config/read", json!({"cwd": fixture.root}))
                .await
                .unwrap();
            refused(
                discovery.revalidate(deadline(), Some(thread)).await,
                "stale",
            );
            discovery_peer.close_output();
        };
        join!(journey, discovery_pump.pump());
    });

    assert_eq!(discovery_rpc.cleanup_outcome(), CleanupOutcome::Clean);
    let launches = processes.started_requests();
    assert_eq!(launches.len(), 6);
    for request in &launches {
        assert_eq!(request.executable().as_host_value(), "fixture-codex");
    }
    for request in &launches[4..] {
        assert_eq!(request.working_resource(), Some(&fixture.resource));
    }
    assert_eq!(authoring.wait_calls(), 1);
    assert_eq!(resumed.wait_calls(), 1);
    fixture.release();
}

async fn prove_trusted_refusal(
    fixture: &Fixture,
    services: &HostServices,
    probe: &ScriptedProcess,
    open: &ScriptedProcess,
) {
    let integration = prepare(services, true).await;
    let native_refusal = integration
        .prepare_trusted_project_session(
            profile_input(fixture, false),
            swallowtail_core::ProviderApprovalPolicy::ConsumerMediated,
        )
        .unwrap_err();
    assert_eq!(
        native_refusal.diagnostic().safe().code(),
        "swallowtail.codex.preparation.trusted_project_account_unverified"
    );

    let outcome = integration
        .preflight_chatgpt_model(
            CodexChatgptPreflightRequest::new(
                RequestId::new("trusted-preflight").unwrap(),
                ModelId::new(MODEL).unwrap(),
            )
            .with_working_resource(fixture.resource.clone()),
            services.clone(),
        )
        .await
        .unwrap();
    let blocker = CodexPreflightBlocker::UnverifiedAuthIdentityContinuity;
    let CodexChatgptPreflightOutcome::Unverified {
        blocker: observed,
        evidence,
        cleanup: CleanupOutcome::Clean,
    } = outcome
    else {
        panic!("expected clean Unverified preflight, got {outcome:?}")
    };
    assert_eq!(observed, blocker);
    assert!(!evidence.catalog().proves_entitlement_or_execution());

    let prepared = integration
        .prepare_bounded_workspace_session(profile_input(fixture, false))
        .unwrap();
    let driver = prepared
        .low_level_driver()
        .with_trusted_chatgpt_gate(TrustedChatgptGate::new(
            Some(evidence.fingerprint().clone()),
            None,
        ));
    let refusal = driver
        .open_session(
            prepared.plan().clone(),
            prepared.request().clone(),
            services.clone(),
        )
        .await
        .err()
        .unwrap();
    assert_eq!(refusal.diagnostic().code(), blocker.diagnostic_code());
    assert_eq!(refusal.cleanup(), Some(&CleanupOutcome::Clean));
    for process in [probe, open] {
        assert_eq!(
            peer::methods(process),
            [
                "initialize",
                "initialized",
                "config/read",
                "getAuthStatus",
                "account/read",
                "model/list"
            ]
        );
        assert_eq!(process.wait_calls(), 1);
    }
}

fn version_probe() -> ScriptedProcess {
    ScriptedProcess::new().with_stdout(b"codex-cli 0.179.0\n".to_vec())
}

async fn prepare(services: &HostServices, trusted: bool) -> CodexPreparedIntegration {
    prepare_target(
        services,
        trusted,
        InstalledExecutableTarget::new(
            ExecutableRef::new("fixture-codex").unwrap(),
            InterfaceVersionAxis::new(CODEX_CLI_AXIS).unwrap(),
        ),
        deadline(),
    )
    .await
}

pub(in crate::app_server_suite) async fn prepare_target(
    services: &HostServices,
    trusted: bool,
    target: InstalledExecutableTarget,
    probe_deadline: swallowtail_runtime::Deadline,
) -> CodexPreparedIntegration {
    let (name, profile) = if trusted {
        let profile = codex_chatgpt_subscription_access_profile(
            AccessProfileId::new("fixture.subscription").unwrap(),
        );
        ("fixture.trusted", profile)
    } else {
        let profile = AccessProfile::new(
            AccessProfileId::new("fixture.local").unwrap(),
            CredentialMechanism::LocalUnauthenticated,
            EntitlementMetering::LocalCompute,
            EndpointAudience::new("fixture-peer").unwrap(),
            SupportAuthority::IntegrationMaintainerSupported,
        );
        ("fixture.authoring", profile)
    };
    let status = AccessStatus::new(
        profile.id().clone(),
        // Prepared Codex requires caller-asserted Ready for this scripted profile.
        CredentialState::Ready,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        profile.support_authority(),
    );
    prepare_codex(
        CodexPreparationInput::new(
            CodexPreparedDriver::AppServer,
            ConfiguredInstanceId::new(name).unwrap(),
            InstanceRevision::new("1").unwrap(),
            services.execution_host_id().clone(),
            target,
            EnvironmentRef::new("fixture-isolated-stdio").unwrap(),
            profile,
            PreparedAccessEvidence::caller_asserted(status),
        ),
        CodexPreparationProbe::new(
            RequestId::new(name).unwrap(),
            ScopeId::new(name).unwrap(),
            probe_deadline,
            DiscoveryCancellation::new(),
        ),
        services.clone(),
    )
    .await
    .unwrap()
}

fn profile_input(fixture: &Fixture, with_tool: bool) -> CodexSessionProfileInput {
    let mut options = SessionOptions::default();
    if with_tool {
        let schema = br#"{"type":"object","properties":{"operation":{"enum":["inspect","edit"]}},"required":["operation"],"additionalProperties":false}"#;
        options = options.with_tools([ToolDeclaration::new(
            TOOL,
            SchemaDocument::inline(schema.to_vec(), 1024).unwrap(),
            "application/schema+json",
            "json-schema-2020-12",
        )
        .unwrap()]);
    }
    CodexSessionProfileInput::new(
        RequestId::new("authoring-open").unwrap(),
        CodexModelSelection::new(
            ModelRouteId::new("fixture.authoring").unwrap(),
            ModelRouteRevision::new("1").unwrap(),
            ModelId::new(MODEL).unwrap(),
        ),
        fixture.resource.clone(),
        None,
        options,
    )
    .with_strict_turn_observation()
}

fn turn_request(prompt: &str) -> TurnRequest {
    TurnRequest::new(
        RuntimeTurnId::new(prompt).unwrap(),
        OperationContent::new(prompt).unwrap(),
    )
}

async fn close(session: Box<dyn InteractiveSessionHandle>, services: &HostServices) {
    assert_eq!(
        session
            .close(SessionCleanupRequest::new(deadline()), services.clone())
            .await,
        CleanupOutcome::Clean
    );
}

async fn settle(
    mut turn: Box<dyn swallowtail_runtime::TurnHandle>,
) -> (TerminalOutcome, Vec<RuntimeEvent>) {
    let events = turn.take_events().unwrap();
    let terminal = turn.take_terminal_outcome().unwrap();
    let (outcome, events) = join!(terminal, events.collect::<Vec<_>>());
    assert_eq!(turn.close().await, CleanupOutcome::NotApplicable);
    (
        outcome,
        events.into_iter().collect::<Result<_, _>>().unwrap(),
    )
}

fn check_callback(request: &CallbackRequest, turn: &str, operation: &str) {
    assert_eq!(request.turn_id().unwrap().as_str(), turn);
    let CallbackRequestKind::ToolCall {
        tool_name,
        arguments,
    } = request.kind()
    else {
        panic!("expected a consumer tool request")
    };
    assert_eq!(tool_name, TOOL);
    assert_eq!(
        serde_json::from_slice::<Value>(arguments.as_bytes()).unwrap(),
        json!({"operation": operation})
    );
}

fn success(request: &CallbackRequest, text: &str) -> CallbackResponse {
    CallbackResponse::for_request(
        request,
        CallbackResult::Success(CallbackPayload::new(text.as_bytes().to_vec(), 128).unwrap()),
    )
}

async fn author(
    fixture: &Fixture,
    session: &mut dyn InteractiveSessionHandle,
    services: &HostServices,
    prompt: &str,
    content: &str,
    stale: Option<CallbackResponse>,
) -> CallbackResponse {
    let mut turn = session
        .start_turn(turn_request(prompt), services.clone())
        .await
        .unwrap();
    let mut callbacks = turn.take_callbacks().unwrap();
    let mut requests = callbacks.take_requests().unwrap();
    let responder = callbacks.responder();
    let maintain_draft = async {
        if prompt == "draft" {
            let request = requests.next().await.unwrap().unwrap();
            check_callback(&request, prompt, "inspect");
            // Neither argv nor cwd comes from the scripted provider.
            let result = Command::new("/usr/bin/wc")
                .args(["-c", DRAFT])
                .env_clear()
                .current_dir(&fixture.root)
                .output()
                .unwrap();
            assert!(result.status.success());
            let stdout = std::str::from_utf8(&result.stdout).unwrap();
            assert_eq!(
                stdout
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .parse::<usize>()
                    .unwrap(),
                INITIAL.len()
            );
            responder
                .respond(success(&request, stdout.trim()))
                .await
                .unwrap();
        }
        let request = requests.next().await.unwrap().unwrap();
        check_callback(&request, prompt, "edit");
        if let Some(stale) = stale {
            assert_eq!(
                responder
                    .respond(stale)
                    .await
                    .unwrap_err()
                    .diagnostic()
                    .code(),
                "swallowtail.codex.app_server.callback_unknown_or_duplicate"
            );
        }
        fs::write(fixture.root.join(DRAFT), content).unwrap();
        let response = success(&request, "draft written");
        responder.respond(response.clone()).await.unwrap();
        assert!(requests.next().await.is_none());
        response
    };
    let ((outcome, events), response) = join!(settle(turn), maintain_draft);
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(
        outcome.output().unwrap().as_str(),
        "Draft ready for review."
    );
    assert!(events.iter().any(
        |event| matches!(event.kind(), RuntimeEventKind::Activity(activity)
        if matches!(activity.kind(), swallowtail_runtime::ActivityKind::Plan))
    ));
    assert!(
        events
            .iter()
            .any(|event| event.kind() == &RuntimeEventKind::OutputDelta
                && event.content().unwrap().as_str() == "Working draft")
    );
    response
}

async fn deny_and_interrupt(
    session: &mut dyn InteractiveSessionHandle,
    services: &HostServices,
    draft: &std::path::Path,
    reviewed: &str,
) {
    let mut denied = session
        .start_turn(turn_request("deny"), services.clone())
        .await
        .unwrap();
    let mut callbacks = denied.take_callbacks().unwrap();
    let mut requests = callbacks.take_requests().unwrap();
    let decline = async {
        let request = requests.next().await.unwrap().unwrap();
        check_callback(&request, "deny", "edit");
        callbacks
            .responder()
            .respond(CallbackResponse::for_request(
                &request,
                CallbackResult::Failure {
                    kind: CallbackFailureKind::Unsupported,
                    detail: None,
                },
            ))
            .await
            .unwrap();
        assert!(requests.next().await.is_none());
    };
    let ((outcome, _), ()) = join!(settle(denied), decline);
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    assert_eq!(outcome.output().unwrap().as_str(), "Edit declined.");
    assert_eq!(fs::read_to_string(draft).unwrap(), reviewed);

    let mut interrupted = session
        .start_turn(turn_request("interrupt"), services.clone())
        .await
        .unwrap();
    let mut callbacks = interrupted.take_callbacks().unwrap();
    let mut requests = callbacks.take_requests().unwrap();
    let request = requests.next().await.unwrap().unwrap();
    check_callback(&request, "interrupt", "edit");
    assert_eq!(
        interrupted.cancellation().request().await.unwrap(),
        CancellationAcknowledgement::Requested
    );
    let ((outcome, _), abandoned) = join!(settle(interrupted), requests.next());
    assert!(abandoned.is_none());
    assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
    assert!(outcome.output().is_none());
    let late = callbacks
        .responder()
        .respond(success(&request, "late edit"))
        .await
        .unwrap_err();
    assert_eq!(
        late.diagnostic().code(),
        "swallowtail.codex.app_server.callback_closed"
    );
}

async fn observe_failed_turn(
    session: &mut dyn InteractiveSessionHandle,
    services: &HostServices,
    prompt: &str,
    code: &str,
) {
    let mut turn = session
        .start_turn(turn_request(prompt), services.clone())
        .await
        .unwrap();
    let mut callbacks = turn.take_callbacks().unwrap();
    let mut requests = callbacks.take_requests().unwrap();
    let ((outcome, events), request) = join!(settle(turn), requests.next());
    assert!(request.is_none());
    assert!(
        matches!(outcome.status(), TerminalStatus::ProviderFailed(diagnostic) if diagnostic.code() == code)
    );
    assert!(outcome.output().is_none());
    assert!(
        events
            .iter()
            .any(|event| event.kind() == &RuntimeEventKind::OutputDelta
                && event.content().unwrap().as_str() == "Working draft")
    );
    assert!(!events.iter().any(|event| {
        event.kind() == &RuntimeEventKind::OutputAvailable
            || event
                .content()
                .is_some_and(|content| content.as_str().contains("Substitute"))
    }));
}
