//! Isolated `app_server_suite` evidence tests for the proposed trusted
//! prepared ChatGPT account and `gpt-6.3-astra` selection opt-in.
//!
//! Scope boundaries:
//! - Offline executable fixture suite only; zero live provider traffic, zero
//!   user state or credentials read, zero login or paid calls.
//! - Zero public API or default behavior changes in `swallowtail-adapter-codex`.
//! - Derived from exact official `openai/codex` protocol 0.174.0 and 0.179.0
//!   with explicit source citations, missing-proof register, and production
//!   integration points.
//! - Completely isolated from shared fake files (`tests/support/app_server.rs`,
//!   owned by #433) and selection/currentness files (owned by #432).

#[path = "app_server_chatgpt_astra_evidence/astra.rs"]
mod astra;
#[path = "app_server_chatgpt_astra_evidence/citations.rs"]
mod citations;
#[path = "app_server_chatgpt_astra_evidence/harness.rs"]
mod harness;
#[path = "app_server_chatgpt_astra_evidence/identity.rs"]
mod identity;
#[path = "app_server_chatgpt_astra_evidence/protocol.rs"]
mod protocol;

use astra::{AstraPreflightError, AstraSelectionRequest, AstraTurnFailure};
use citations::{
    CODEX_PROTOCOL_0_174_0, CODEX_PROTOCOL_0_179_0, MISSING_PROOF_ITEMS,
    PRODUCTION_INTEGRATION_POINTS, PROTOCOL_CITATIONS,
};
use harness::{ScriptedEvidenceServer, SimulatedTrustedSession, SimulationError};
use identity::{AccountGateError, StableAccountFingerprint, TrustedChatgptPolicy};
use protocol::{
    ASTRA_MODEL_ID, DEFAULT_OPENAI_PROVIDER, METHOD_ACCOUNT_READ, METHOD_CONFIG_READ,
    METHOD_MODEL_LIST, METHOD_THREAD_RESUME, METHOD_THREAD_START, METHOD_TURN_START,
    WireCodexErrorInfo, WirePlanType, account_read_api_key_envelope, account_read_bedrock_envelope,
    account_read_chatgpt_envelope, account_read_unauthenticated_envelope,
    account_updated_notification, config_read_envelope, error_notification,
    item_completed_agent_message, model_entry_json, model_list_envelope,
    model_rerouted_notification, thread_effective_envelope, turn_completed_notification,
    turn_failed_notification,
};

fn astra_catalog() -> serde_json::Value {
    model_list_envelope(vec![
        model_entry_json(
            ASTRA_MODEL_ID,
            &["low", "medium", "high"],
            "medium",
            false,
            None,
        ),
        model_entry_json(
            "gpt-5.3-codex",
            &["low", "medium", "high"],
            "medium",
            false,
            None,
        ),
    ])
}

fn astra_selection_high() -> AstraSelectionRequest {
    AstraSelectionRequest::new(ASTRA_MODEL_ID, Some("high"))
}

// ---------------------------------------------------------------------------
// 1. Official protocol 0.174.0 & 0.179.0 citations, missing proof, and
//    production integration points
// ---------------------------------------------------------------------------

#[test]
fn official_protocol_citations_missing_proof_and_integration_points_are_pinned() {
    assert_eq!(CODEX_PROTOCOL_0_174_0.version, "0.174.0");
    assert_eq!(CODEX_PROTOCOL_0_174_0.github_tag, "rust-v0.174.0");
    assert_eq!(
        CODEX_PROTOCOL_0_174_0.commit_sha,
        "2d42293d1d32079068f1e4ed8aa70fdbf146ec01"
    );

    assert_eq!(CODEX_PROTOCOL_0_179_0.version, "0.179.0");
    assert_eq!(CODEX_PROTOCOL_0_179_0.github_tag, "rust-v0.179.0");
    assert_eq!(
        CODEX_PROTOCOL_0_179_0.commit_sha,
        "def35dcf1e9d26e96d542cbe87d9db15d088cb6b"
    );

    assert!(PROTOCOL_CITATIONS.iter().any(|c| {
        c.source_path == "codex-rs/app-server-protocol/src/protocol/v2/account.rs"
            && c.rpc_or_type.contains("account/read")
    }));
    assert!(PROTOCOL_CITATIONS.iter().any(|c| {
        c.source_path == "codex-rs/app-server-protocol/src/protocol/v2/model.rs"
            && c.rpc_or_type.contains("model/rerouted")
    }));
    assert!(PROTOCOL_CITATIONS.iter().any(|c| {
        c.source_path == "codex-rs/app-server/src/request_processors/thread_resume_account.rs"
    }));
    assert!(PROTOCOL_CITATIONS.iter().any(|c| {
        c.source_path == "codex-rs/app-server-protocol/src/protocol/v2/shared.rs"
            && c.summary.contains("gatewaySpendLimitExceeded")
    }));

    assert!(PRODUCTION_INTEGRATION_POINTS.len() >= 6);
    assert!(
        PRODUCTION_INTEGRATION_POINTS
            .iter()
            .any(|p| p.file_path.ends_with("src/session_open.rs"))
    );
    assert!(
        PRODUCTION_INTEGRATION_POINTS
            .iter()
            .any(|p| p.file_path.ends_with("src/turn_state/notifications.rs"))
    );
    assert!(
        PRODUCTION_INTEGRATION_POINTS
            .iter()
            .any(|p| p.file_path.ends_with("src/rpc/pump.rs"))
    );

    assert!(MISSING_PROOF_ITEMS.len() >= 4);
    assert!(MISSING_PROOF_ITEMS.iter().all(|item| {
        !item.id.is_empty()
            && !item.gap.is_empty()
            && !item.why_offline_fixture_cannot_prove_it.is_empty()
    }));
}

// ---------------------------------------------------------------------------
// 2. Cached ChatGPT account identity, PII redaction, and fail-closed preflight
// ---------------------------------------------------------------------------

#[test]
fn cached_chatgpt_account_proves_stable_non_pii_identity_without_credentials() {
    let sensitive_email = "alice.sensitive@example.com";
    let sensitive_workspace = "Confidential Corp Workspace";
    let user_id = "user_01J_STABLE_ID";
    let workspace_id = "org_01J_WORKSPACE_ID";

    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some(user_id),
            Some(sensitive_email),
            WirePlanType::Team,
            Some(sensitive_workspace),
            Some(workspace_id),
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-chatgpt-ok",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    server.push_turn_notifications(vec![
        item_completed_agent_message("thr-chatgpt-ok", "turn-1", "Verified Astra output"),
        turn_completed_notification("thr-chatgpt-ok", "turn-1"),
    ]);

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("verified cached ChatGPT account with workspaceRouting opens cleanly");

    assert!(session.identity.fingerprint.has_workspace_binding());
    assert!(!session.catalog_evidence.proves_entitlement_or_execution);

    // Fingerprint is invariant to mutable PII (email / workspaceName) and
    // never leaks email, workspaceName, or raw user_id in its redacted form.
    let expected = StableAccountFingerprint::derive(user_id, Some(workspace_id));
    assert_eq!(session.identity.fingerprint, expected);
    let redacted = session.identity.fingerprint.as_redacted_token();
    assert!(redacted.starts_with("sha256:"));
    assert!(!redacted.contains(sensitive_email));
    assert!(!redacted.contains(sensitive_workspace));
    assert!(!redacted.contains(user_id));
    assert!(!redacted.contains(workspace_id));

    let debug_dump = format!("{:?}", session.identity);
    assert!(!debug_dump.contains(sensitive_email));
    assert!(!debug_dump.contains(sensitive_workspace));
    assert!(!debug_dump.contains(user_id));
    assert!(!debug_dump.contains(workspace_id));

    let output = session
        .run_turn(&mut server, "Check repository")
        .expect("verified session executes turn");
    assert_eq!(output.effective_model, ASTRA_MODEL_ID);
    assert_eq!(output.text, "Verified Astra output");
    assert_eq!(
        server.dispatched_methods(),
        &[
            METHOD_CONFIG_READ,
            METHOD_ACCOUNT_READ,
            METHOD_MODEL_LIST,
            METHOD_THREAD_START,
            METHOD_TURN_START,
        ]
    );
}

#[test]
fn api_key_and_unauthenticated_accounts_fail_closed_before_prompt() {
    for (label, account_envelope, expected_error) in [
        (
            "apiKey",
            account_read_api_key_envelope(true),
            AccountGateError::NonChatgptAuthMode {
                observed_kind: "apiKey",
            },
        ),
        (
            "unauthenticated",
            account_read_unauthenticated_envelope(true),
            AccountGateError::Unauthenticated,
        ),
    ] {
        let mut server = ScriptedEvidenceServer::new(
            config_read_envelope(None, Some(ASTRA_MODEL_ID), Some("high")),
            account_envelope,
            astra_catalog(),
            thread_effective_envelope(
                "thr-never",
                ASTRA_MODEL_ID,
                DEFAULT_OPENAI_PROVIDER,
                Some("high"),
            ),
        );

        let err = SimulatedTrustedSession::open(
            &mut server,
            &TrustedChatgptPolicy::cached_chatgpt_only(),
            &astra_selection_high(),
        )
        .expect_err("non-ChatGPT auth must fail closed");

        assert_eq!(
            err,
            SimulationError::Account(expected_error),
            "case {label}"
        );
        assert!(!server.has_prompt_effect(), "no prompt effect on {label}");
        assert_eq!(
            server.dispatched_methods(),
            &[METHOD_CONFIG_READ, METHOD_ACCOUNT_READ],
            "must stop before model/list, thread/start, and turn/start on {label}"
        );
    }
}

#[test]
fn third_party_provider_and_bedrock_fail_closed_before_prompt() {
    // Case A: Third-party model_provider in effective config even if cached ChatGPT exists.
    let mut custom_provider_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some("azure-foundry-proxy"),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_A"),
            Some("user@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-never",
            ASTRA_MODEL_ID,
            "azure-foundry-proxy",
            Some("high"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut custom_provider_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("third-party model_provider must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::ThirdPartyOrNonOpenAiProvider {
            effective_provider: "azure-foundry-proxy".to_owned(),
            requires_openai_auth: true,
        })
    );
    assert!(!custom_provider_server.has_prompt_effect());
    assert_eq!(
        custom_provider_server.dispatched_methods(),
        &[METHOD_CONFIG_READ, METHOD_ACCOUNT_READ]
    );

    // Case B: Amazon Bedrock account with requiresOpenaiAuth=false.
    let mut bedrock_server = ScriptedEvidenceServer::new(
        config_read_envelope(Some("amazon-bedrock"), Some(ASTRA_MODEL_ID), Some("high")),
        account_read_bedrock_envelope(true),
        astra_catalog(),
        thread_effective_envelope("thr-never", ASTRA_MODEL_ID, "amazon-bedrock", Some("high")),
    );
    let err = SimulatedTrustedSession::open(
        &mut bedrock_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("bedrock provider must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::ThirdPartyOrNonOpenAiProvider {
            effective_provider: "amazon-bedrock".to_owned(),
            requires_openai_auth: false,
        })
    );
    assert!(!bedrock_server.has_prompt_effect());
}

#[test]
fn ambiguous_missing_user_id_or_missing_workspace_id_fails_closed_before_prompt() {
    // Missing userId even though email + planType are present: email is mutable PII, not stable identity.
    let mut missing_uid_server = ScriptedEvidenceServer::new(
        config_read_envelope(None, Some(ASTRA_MODEL_ID), Some("high")),
        account_read_chatgpt_envelope(
            None,
            Some("alice@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-never",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut missing_uid_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("missing userId must fail closed as insufficient identity");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::InsufficientAccountIdentity)
    );
    assert!(!missing_uid_server.has_prompt_effect());

    // Workspace-scoped plan (Business/Enterprise/Team) without workspaceRouting.chatgptAccountId
    // is ambiguous across workspaces -> fail closed before prompt.
    let mut ambiguous_workspace_server = ScriptedEvidenceServer::new(
        config_read_envelope(None, Some(ASTRA_MODEL_ID), Some("high")),
        account_read_chatgpt_envelope(
            Some("user_01J_MULTI_WS"),
            Some("alice@example.com"),
            WirePlanType::Business,
            Some("Workspace Display Label"),
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-never",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut ambiguous_workspace_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("workspace plan without chatgptAccountId must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::AmbiguousWorkspaceIdentity {
            plan_type: WirePlanType::Business,
        })
    );
    assert!(!ambiguous_workspace_server.has_prompt_effect());
}

#[test]
fn wrong_pinned_account_fails_closed_without_leaking_pii() {
    let expected = StableAccountFingerprint::derive("user_01J_EXPECTED", Some("org_EXPECTED"));
    let observed_email = "wrong.person@example.com";
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_OTHER"),
            Some(observed_email),
            WirePlanType::Enterprise,
            Some("Wrong Workspace"),
            Some("org_OTHER"),
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-never",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );

    let err = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::pinned(expected.clone()),
        &astra_selection_high(),
    )
    .expect_err("wrong pinned account must fail closed");

    let SimulationError::Account(account_err) = err else {
        panic!("expected AccountGateError, got {err:?}");
    };
    assert_eq!(
        account_err.safe_diagnostic_code(),
        "sim.codex.account.wrong_account"
    );
    let summary = account_err.safe_diagnostic_summary();
    assert!(summary.contains(&expected.as_redacted_token()));
    assert!(!summary.contains(observed_email));
    assert!(!summary.contains("Wrong Workspace"));
    assert!(!summary.contains("user_01J_OTHER"));
    assert!(!server.has_prompt_effect());
}

// ---------------------------------------------------------------------------
// 3. Switched account via account/updated and client-side resume drift
// ---------------------------------------------------------------------------

#[test]
fn account_updated_switch_invalidates_session_before_next_prompt() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_ORIG"),
            Some("orig@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-switch",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("initial open succeeds");

    // Server broadcasts account/updated switching to API key (or logout / another account).
    session
        .on_account_updated(&account_updated_notification(Some("apikey"), None, None))
        .expect("notification decodes");

    let err = session
        .run_turn(&mut server, "Do not execute under switched account")
        .expect_err("switched account must fail closed before turn/start");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::AccountSwitched {
            detail: "account/updated switched from ChatGPT to API key",
        })
    );
    assert!(!server.has_prompt_effect());
}

#[test]
fn workspace_routing_ready_notification_requires_account_read_reverification() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_SAME"),
            Some("same@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-routing",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("initial open succeeds");

    // WorkspaceRoutingReady notifies same-owner routing completion, but our gate
    // still re-verifies via config/read + account/read before allowing turn/start.
    session
        .on_account_updated(&account_updated_notification(
            Some("chatgpt"),
            Some(WirePlanType::Pro),
            Some("workspaceRoutingReady"),
        ))
        .expect("notification decodes");

    // Simulate that the re-read unexpectedly reveals a different userId.
    server.push_config_read(config_read_envelope(
        Some(DEFAULT_OPENAI_PROVIDER),
        Some(ASTRA_MODEL_ID),
        Some("high"),
    ));
    server.push_account_read(account_read_chatgpt_envelope(
        Some("user_01J_DRIFTED"),
        Some("other@example.com"),
        WirePlanType::Pro,
        None,
        None,
        true,
    ));

    let err = session
        .run_turn(&mut server, "Must not run after identity drift")
        .expect_err("re-read mismatch after workspaceRoutingReady must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::AccountSwitched {
            detail: "post-routing account/read fingerprint diverged from pinned account",
        })
    );
    assert!(!server.has_prompt_effect());
}

#[test]
fn resume_drift_fails_closed_on_account_or_model_or_effort_change() {
    // Open under user_A + gpt-6.3-astra + high.
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_A"),
            Some("a@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-resume",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    let session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("initial open succeeds");

    // Drift 1: Different ChatGPT account on resume (official thread_resume_account.rs
    // exempts Swallowtail's client name, so client-side check MUST catch it).
    server.push_config_read(config_read_envelope(
        Some(DEFAULT_OPENAI_PROVIDER),
        Some(ASTRA_MODEL_ID),
        Some("high"),
    ));
    server.push_account_read(account_read_chatgpt_envelope(
        Some("user_01J_B"),
        Some("b@example.com"),
        WirePlanType::Pro,
        None,
        None,
        true,
    ));
    server.push_thread_resume(thread_effective_envelope(
        "thr-resume",
        ASTRA_MODEL_ID,
        DEFAULT_OPENAI_PROVIDER,
        Some("high"),
    ));
    let err = session
        .resume(&mut server, &astra_selection_high())
        .expect_err("account drift on resume must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::ResumeDrift {
            reason: "resumed under a different ChatGPT account or workspace fingerprint",
        })
    );
    assert!(!server.has_prompt_effect());

    // Drift 2: Same account, but resumed thread silently drifted to gpt-5.3-codex.
    server.push_config_read(config_read_envelope(
        Some(DEFAULT_OPENAI_PROVIDER),
        Some(ASTRA_MODEL_ID),
        Some("high"),
    ));
    server.push_account_read(account_read_chatgpt_envelope(
        Some("user_01J_A"),
        Some("a@example.com"),
        WirePlanType::Pro,
        None,
        None,
        true,
    ));
    server.push_thread_resume(thread_effective_envelope(
        "thr-resume",
        "gpt-5.3-codex",
        DEFAULT_OPENAI_PROVIDER,
        Some("high"),
    ));
    let err = session
        .resume(&mut server, &astra_selection_high())
        .expect_err("model drift on resume must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::ResumeDrift {
            reason: "resumed thread effective model drifted from pinned selection",
        })
    );
    assert!(!server.has_prompt_effect());

    // Drift 3: Same account and model, but reasoning effort downgraded from high -> medium.
    server.push_config_read(config_read_envelope(
        Some(DEFAULT_OPENAI_PROVIDER),
        Some(ASTRA_MODEL_ID),
        Some("high"),
    ));
    server.push_account_read(account_read_chatgpt_envelope(
        Some("user_01J_A"),
        Some("a@example.com"),
        WirePlanType::Pro,
        None,
        None,
        true,
    ));
    server.push_thread_resume(thread_effective_envelope(
        "thr-resume",
        ASTRA_MODEL_ID,
        DEFAULT_OPENAI_PROVIDER,
        Some("medium"),
    ));
    let err = session
        .resume(&mut server, &astra_selection_high())
        .expect_err("effort drift on resume must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::ResumeDrift {
            reason: "resumed thread effective reasoningEffort drifted from pinned selection",
        })
    );
    assert!(!server.has_prompt_effect());
    assert!(
        server
            .dispatched_methods()
            .contains(&METHOD_THREAD_RESUME.to_owned())
    );
}

// ---------------------------------------------------------------------------
// 4. gpt-6.3-astra catalog membership vs effective model/effort, reroute,
//    and quota/entitlement failures (never retry with fallback)
// ---------------------------------------------------------------------------

#[test]
fn astra_catalog_membership_does_not_mask_effective_model_or_effort_substitution() {
    // Catalog lists gpt-6.3-astra with high effort, but thread/start silently
    // substitutes gpt-5.3-codex -> must fail closed BEFORE turn/start.
    let mut sub_model_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_A"),
            Some("a@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-sub-model",
            "gpt-5.3-codex",
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut sub_model_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("silent model substitution on thread/start must fail closed");
    assert_eq!(
        err,
        SimulationError::AstraPreflight(AstraPreflightError::EffectiveModelSubstituted {
            requested_model: ASTRA_MODEL_ID.to_owned(),
            effective_model: "gpt-5.3-codex".to_owned(),
        })
    );
    assert!(!sub_model_server.has_prompt_effect());

    // Catalog lists gpt-6.3-astra with high effort, but thread/start binds medium.
    let mut sub_effort_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_A"),
            Some("a@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-sub-effort",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("medium"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut sub_effort_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("effort downgrade on thread/start must fail closed");
    assert_eq!(
        err,
        SimulationError::AstraPreflight(AstraPreflightError::EffectiveEffortMismatch {
            requested_effort: "high".to_owned(),
            effective_effort: Some("medium".to_owned()),
        })
    );
    assert!(!sub_effort_server.has_prompt_effect());
}

#[test]
fn model_rerouted_never_presents_rerouted_output_as_requested_or_retries_fallback() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_A"),
            Some("a@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        astra_catalog(),
        thread_effective_envelope(
            "thr-reroute",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    server.push_turn_notifications(vec![
        model_rerouted_notification(
            "thr-reroute",
            "turn-1",
            ASTRA_MODEL_ID,
            "gpt-5.3-codex",
            "highRiskCyberActivity",
        ),
        item_completed_agent_message(
            "thr-reroute",
            "turn-1",
            "Output generated by fallback model",
        ),
        turn_completed_notification("thr-reroute", "turn-1"),
    ]);

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("preflight succeeds before turn");

    let err = session
        .run_turn(&mut server, "Analyze repository")
        .expect_err("rerouted turn must NEVER succeed with fallback output");
    assert_eq!(
        err,
        SimulationError::AstraTurn(AstraTurnFailure::ModelRerouted {
            from_model: ASTRA_MODEL_ID.to_owned(),
            to_model: "gpt-5.3-codex".to_owned(),
            reason: "highRiskCyberActivity".to_owned(),
        })
    );
    // Exactly one turn/start attempt: never retry with a fallback model.
    assert_eq!(server.turn_start_count(), 1);
}

#[test]
fn quota_and_entitlement_failures_classify_distinctly_without_fallback_retry() {
    let cases = [
        (
            "usageLimitExceeded",
            AstraTurnFailure::QuotaOrSpendExceeded {
                code: WireCodexErrorInfo::UsageLimitExceeded,
            },
            false,
        ),
        (
            "rateLimitExceeded",
            AstraTurnFailure::QuotaOrSpendExceeded {
                code: WireCodexErrorInfo::RateLimitExceeded,
            },
            true,
        ),
        (
            // Added in official protocol 0.179.0 (v2/shared.rs).
            "gatewaySpendLimitExceeded",
            AstraTurnFailure::QuotaOrSpendExceeded {
                code: WireCodexErrorInfo::GatewaySpendLimitExceeded,
            },
            false,
        ),
        (
            "modelNotFound",
            AstraTurnFailure::EntitlementOrAccessDenied {
                code: WireCodexErrorInfo::ModelNotFound,
            },
            false,
        ),
        (
            "unauthorized",
            AstraTurnFailure::EntitlementOrAccessDenied {
                code: WireCodexErrorInfo::Unauthorized,
            },
            true,
        ),
        (
            "policyCapacityUnavailable",
            AstraTurnFailure::EntitlementOrAccessDenied {
                code: WireCodexErrorInfo::PolicyCapacityUnavailable,
            },
            false,
        ),
    ];

    for (wire_code, expected_failure, via_error_notification) in cases {
        let mut server = ScriptedEvidenceServer::new(
            config_read_envelope(
                Some(DEFAULT_OPENAI_PROVIDER),
                Some(ASTRA_MODEL_ID),
                Some("high"),
            ),
            account_read_chatgpt_envelope(
                Some("user_01J_A"),
                Some("a@example.com"),
                WirePlanType::Pro,
                None,
                None,
                true,
            ),
            astra_catalog(),
            thread_effective_envelope(
                "thr-fail",
                ASTRA_MODEL_ID,
                DEFAULT_OPENAI_PROVIDER,
                Some("high"),
            ),
        );
        let notifications = if via_error_notification {
            vec![error_notification(
                "thr-fail",
                "turn-1",
                wire_code,
                "Synthetic provider failure",
                false,
            )]
        } else {
            vec![turn_failed_notification(
                "thr-fail",
                "turn-1",
                wire_code,
                "Synthetic provider failure",
            )]
        };
        server.push_turn_notifications(notifications);

        let mut session = SimulatedTrustedSession::open(
            &mut server,
            &TrustedChatgptPolicy::cached_chatgpt_only(),
            &astra_selection_high(),
        )
        .expect("catalog membership alone does not prevent runtime quota/entitlement failure");
        assert!(!session.catalog_evidence.proves_entitlement_or_execution);

        let err = session
            .run_turn(&mut server, "Execute Astra turn")
            .expect_err("quota/entitlement failure must fail closed");
        assert_eq!(
            err,
            SimulationError::AstraTurn(expected_failure),
            "wire_code={wire_code}"
        );
        assert_eq!(
            server.turn_start_count(),
            1,
            "must never retry with fallback on {wire_code}"
        );
    }
}

#[test]
fn missing_astra_or_unsupported_effort_in_catalog_fails_closed_before_thread_or_prompt() {
    // Catalog omits gpt-6.3-astra entirely.
    let mut missing_model_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_A"),
            Some("a@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        model_list_envelope(vec![model_entry_json(
            "gpt-5.3-codex",
            &["low", "medium", "high"],
            "medium",
            false,
            None,
        )]),
        thread_effective_envelope(
            "thr-never",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut missing_model_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("absent gpt-6.3-astra in model/list must fail closed");
    assert_eq!(
        err,
        SimulationError::AstraPreflight(AstraPreflightError::NotListedInCatalog {
            requested_model: ASTRA_MODEL_ID.to_owned(),
        })
    );
    assert!(!missing_model_server.has_prompt_effect());
    assert_eq!(
        missing_model_server.dispatched_methods(),
        &[METHOD_CONFIG_READ, METHOD_ACCOUNT_READ, METHOD_MODEL_LIST]
    );

    // Catalog lists gpt-6.3-astra, but without requested reasoning effort "high".
    let mut unsupported_effort_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        account_read_chatgpt_envelope(
            Some("user_01J_A"),
            Some("a@example.com"),
            WirePlanType::Pro,
            None,
            None,
            true,
        ),
        model_list_envelope(vec![model_entry_json(
            ASTRA_MODEL_ID,
            &["low", "medium"],
            "medium",
            false,
            Some("Upgrade for high effort"),
        )]),
        thread_effective_envelope(
            "thr-never",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut unsupported_effort_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("unsupported reasoning effort in model/list must fail closed");
    assert_eq!(
        err,
        SimulationError::AstraPreflight(AstraPreflightError::RequestedEffortUnsupportedByCatalog {
            requested_model: ASTRA_MODEL_ID.to_owned(),
            requested_effort: "high".to_owned(),
        })
    );
    assert!(!unsupported_effort_server.has_prompt_effect());
    assert_eq!(
        unsupported_effort_server.dispatched_methods(),
        &[METHOD_CONFIG_READ, METHOD_ACCOUNT_READ, METHOD_MODEL_LIST]
    );
}

#[test]
fn fingerprint_is_invariant_to_mutable_pii_and_sensitive_to_user_or_workspace_change() {
    let personal_a = StableAccountFingerprint::derive("user_01J_A", None);
    let personal_b = StableAccountFingerprint::derive("user_01J_B", None);
    let ws_1 = StableAccountFingerprint::derive("user_01J_A", Some("org_1"));
    let ws_2 = StableAccountFingerprint::derive("user_01J_A", Some("org_2"));

    assert_ne!(personal_a, personal_b);
    assert_ne!(personal_a, ws_1);
    assert_ne!(ws_1, ws_2);
    assert!(!personal_a.has_workspace_binding());
    assert!(ws_1.has_workspace_binding());
}
