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
    METHOD_GET_AUTH_STATUS, METHOD_MODEL_LIST, METHOD_THREAD_RESUME, METHOD_THREAD_START,
    METHOD_TURN_START, WireAuthMode, WireCodexErrorInfo, WirePlanType,
    account_read_api_key_envelope, account_read_bedrock_envelope, account_read_chatgpt_envelope,
    account_read_gcp_envelope, account_read_unauthenticated_envelope, account_updated_notification,
    config_read_envelope, error_notification, get_auth_status_envelope,
    item_completed_agent_message, model_entry_json, model_list_envelope,
    model_rerouted_notification, thread_effective_envelope, turn_completed_notification,
    turn_failed_notification, turn_interrupted_notification, turn_start_response_envelope,
};
use serde_json::json;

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

fn managed_chatgpt_auth_status() -> Option<serde_json::Value> {
    Some(get_auth_status_envelope(
        Some(WireAuthMode::Chatgpt),
        Some(true),
    ))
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
        c.source_path == "codex-rs/model-provider/src/provider.rs"
            && c.summary.contains("ChatgptAuthTokens")
    }));
    assert!(PROTOCOL_CITATIONS.iter().any(|c| {
        c.source_path == "codex-rs/app-server-protocol/src/protocol/v1.rs"
            && c.rpc_or_type.contains("getAuthStatus")
    }));
    assert!(PROTOCOL_CITATIONS.iter().any(|c| {
        c.source_path == "codex-rs/protocol/src/account.rs" && c.summary.contains("SciPlus")
    }));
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

    assert!(MISSING_PROOF_ITEMS.len() >= 6);
    assert!(
        MISSING_PROOF_ITEMS
            .iter()
            .any(|item| item.id == "MP-06" && item.gap.contains("same-account continuity"))
    );
    assert!(MISSING_PROOF_ITEMS.iter().all(|item| {
        !item.id.is_empty()
            && !item.gap.is_empty()
            && !item.why_offline_fixture_cannot_prove_it.is_empty()
    }));
}

// ---------------------------------------------------------------------------
// 2. Cached ChatGPT account identity, auth-mode proof, PII redaction, and
//    outbound request assertions
// ---------------------------------------------------------------------------

#[test]
fn cached_chatgpt_account_proves_stable_non_pii_identity_and_outbound_request_policy() {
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
        managed_chatgpt_auth_status(),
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
    server.push_turn(
        turn_start_response_envelope("turn-1"),
        vec![
            item_completed_agent_message("thr-chatgpt-ok", "turn-1", "Verified Astra output"),
            turn_completed_notification("thr-chatgpt-ok", "turn-1"),
        ],
    );

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("verified cached ChatGPT account with authMethod=chatgpt opens cleanly");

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
    assert_eq!(output.turn_id, "turn-1");
    assert_eq!(output.effective_model, ASTRA_MODEL_ID);
    assert_eq!(output.text, "Verified Astra output");

    assert_eq!(
        server.dispatched_methods(),
        vec![
            METHOD_CONFIG_READ,
            METHOD_GET_AUTH_STATUS,
            METHOD_ACCOUNT_READ,
            METHOD_MODEL_LIST,
            METHOD_THREAD_START,
            METHOD_TURN_START,
        ]
    );

    // Verify outbound request payloads enforce no token collection, no refresh,
    // no fallback flag, and exact turn-level model/effort binding.
    let requests = server.dispatched_requests();
    assert_eq!(requests[1].params["includeToken"], json!(false));
    assert_eq!(requests[1].params["refreshToken"], json!(false));
    assert_eq!(requests[2].params["refreshToken"], json!(false));
    assert_eq!(requests[4].params["model"], json!(ASTRA_MODEL_ID));
    assert_eq!(
        requests[4].params["modelProvider"],
        json!(DEFAULT_OPENAI_PROVIDER)
    );
    assert!(
        requests[4]
            .params
            .get("allowProviderModelFallback")
            .is_none()
    );
    assert_eq!(requests[5].params["threadId"], json!("thr-chatgpt-ok"));
    assert_eq!(requests[5].params["model"], json!(ASTRA_MODEL_ID));
    assert_eq!(requests[5].params["effort"], json!("high"));
}

#[test]
fn external_chatgpt_auth_tokens_or_unproven_auth_mode_fails_closed_before_prompt() {
    // Both 0.174.0 and 0.179.0 project ChatgptAuthTokens, AgentIdentity, and
    // PersonalAccessToken into Account::Chatgpt on account/read. Without
    // independent authMethod == "chatgpt", the gate MUST fail closed.
    for (label, auth_status, expected_mode) in [
        (
            "external_chatgptAuthTokens",
            Some(get_auth_status_envelope(
                Some(WireAuthMode::ChatgptAuthTokens),
                Some(true),
            )),
            Some(WireAuthMode::ChatgptAuthTokens),
        ),
        (
            "programmatic_agentIdentity",
            Some(get_auth_status_envelope(
                Some(WireAuthMode::AgentIdentity),
                Some(true),
            )),
            Some(WireAuthMode::AgentIdentity),
        ),
        (
            "unproven_null_auth_method",
            Some(get_auth_status_envelope(None, Some(true))),
            None,
        ),
        ("unproven_no_auth_status_response", None, None),
    ] {
        let mut server = ScriptedEvidenceServer::new(
            config_read_envelope(
                Some(DEFAULT_OPENAI_PROVIDER),
                Some(ASTRA_MODEL_ID),
                Some("high"),
            ),
            auth_status,
            account_read_chatgpt_envelope(
                Some("user_01J_INDISTINGUISHABLE"),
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
                DEFAULT_OPENAI_PROVIDER,
                Some("high"),
            ),
        );

        let err = SimulatedTrustedSession::open(
            &mut server,
            &TrustedChatgptPolicy::cached_chatgpt_only(),
            &astra_selection_high(),
        )
        .expect_err("external or unproven auth mode must fail closed");

        assert_eq!(
            err,
            SimulationError::Account(AccountGateError::UnprovenOrExternalAuthMode {
                observed_mode: expected_mode,
            }),
            "case {label}"
        );
        assert!(
            !server.has_prompt_effect(),
            "zero prompt dispatch on {label}"
        );
        assert_eq!(
            server.dispatched_methods(),
            vec![
                METHOD_CONFIG_READ,
                METHOD_GET_AUTH_STATUS,
                METHOD_ACCOUNT_READ,
            ],
            "must stop before model/list, thread/start, and turn/start on {label}"
        );
    }
}

#[test]
fn api_key_and_unauthenticated_accounts_fail_closed_before_prompt() {
    for (label, auth_status, account_envelope, expected_error) in [
        (
            "apiKey",
            Some(get_auth_status_envelope(
                Some(WireAuthMode::ApiKey),
                Some(true),
            )),
            account_read_api_key_envelope(true),
            AccountGateError::NonChatgptAuthMode {
                observed_kind: "apiKey",
            },
        ),
        (
            "unauthenticated",
            Some(get_auth_status_envelope(None, Some(true))),
            account_read_unauthenticated_envelope(true),
            AccountGateError::Unauthenticated,
        ),
    ] {
        let mut server = ScriptedEvidenceServer::new(
            config_read_envelope(None, Some(ASTRA_MODEL_ID), Some("high")),
            auth_status,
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
            vec![
                METHOD_CONFIG_READ,
                METHOD_GET_AUTH_STATUS,
                METHOD_ACCOUNT_READ,
            ],
            "must stop before model/list, thread/start, and turn/start on {label}"
        );
    }
}

#[test]
fn third_party_provider_bedrock_and_gcp_fail_closed_before_prompt() {
    // Case A: Third-party model_provider in effective config even if cached ChatGPT exists.
    let mut custom_provider_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some("azure-foundry-proxy"),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
        vec![
            METHOD_CONFIG_READ,
            METHOD_GET_AUTH_STATUS,
            METHOD_ACCOUNT_READ,
        ]
    );

    // Case B: Amazon Bedrock account with requiresOpenaiAuth=false.
    let mut bedrock_server = ScriptedEvidenceServer::new(
        config_read_envelope(Some("amazon-bedrock"), Some(ASTRA_MODEL_ID), Some("high")),
        Some(get_auth_status_envelope(
            Some(WireAuthMode::BedrockApiKey),
            Some(false),
        )),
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

    // Case C: GCP account with requiresOpenaiAuth=false and model_provider="gcp".
    let mut gcp_provider_server = ScriptedEvidenceServer::new(
        config_read_envelope(Some("gcp"), Some(ASTRA_MODEL_ID), Some("high")),
        Some(get_auth_status_envelope(None, Some(false))),
        account_read_gcp_envelope(false),
        astra_catalog(),
        thread_effective_envelope("thr-never", ASTRA_MODEL_ID, "gcp", Some("high")),
    );
    let err = SimulatedTrustedSession::open(
        &mut gcp_provider_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("gcp provider must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::ThirdPartyOrNonOpenAiProvider {
            effective_provider: "gcp".to_owned(),
            requires_openai_auth: false,
        })
    );
    assert!(!gcp_provider_server.has_prompt_effect());

    // Case D: GCP account variant even under default provider / requiresOpenaiAuth=true.
    let mut gcp_account_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        Some(get_auth_status_envelope(None, Some(true))),
        account_read_gcp_envelope(true),
        astra_catalog(),
        thread_effective_envelope(
            "thr-never",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    let err = SimulatedTrustedSession::open(
        &mut gcp_account_server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err("gcp account variant must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::NonChatgptAuthMode {
            observed_kind: "gcp",
        })
    );
    assert!(!gcp_account_server.has_prompt_effect());
}

#[test]
fn ambiguous_missing_user_id_or_workspace_and_unknown_plans_fail_closed_before_prompt() {
    // Missing userId even though email + planType are present: email is mutable PII, not stable identity.
    let mut missing_uid_server = ScriptedEvidenceServer::new(
        config_read_envelope(None, Some(ASTRA_MODEL_ID), Some("high")),
        managed_chatgpt_auth_status(),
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

    // Official workspace plans (including Business, Sci, SciPlus) AND Unknown
    // plans MUST require workspaceRouting.chatgptAccountId and fail closed
    // with zero prompt dispatch when absent.
    for (raw_plan, expected_plan) in [
        ("business", WirePlanType::Business),
        ("sci", WirePlanType::Sci),
        ("sci_plus", WirePlanType::SciPlus),
        ("future_tier_v9", WirePlanType::Unknown),
    ] {
        let mut ambiguous_workspace_server = ScriptedEvidenceServer::new(
            config_read_envelope(None, Some(ASTRA_MODEL_ID), Some("high")),
            managed_chatgpt_auth_status(),
            json!({
                "account": {
                    "type": "chatgpt",
                    "email": "alice@example.com",
                    "planType": raw_plan,
                    "workspaceName": "Workspace Display Label",
                },
                "userId": "user_01J_MULTI_WS",
                "requiresOpenaiAuth": true,
                "workspaceRouting": serde_json::Value::Null,
            }),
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
        .expect_err("workspace or unknown plan without chatgptAccountId must fail closed");
        assert_eq!(
            err,
            SimulationError::Account(AccountGateError::AmbiguousWorkspaceIdentity {
                plan_type: expected_plan,
            }),
            "raw_plan={raw_plan}"
        );
        assert!(
            !ambiguous_workspace_server.has_prompt_effect(),
            "zero prompt dispatch for raw_plan={raw_plan}"
        );
    }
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
        managed_chatgpt_auth_status(),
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
// 3. Switched/malformed account/updated and client-side resume drift
// ---------------------------------------------------------------------------

#[test]
fn account_updated_switch_invalidates_session_before_next_prompt() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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

    // Server broadcasts account/updated switching to API key.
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
fn malformed_account_updated_invalidates_session_for_subsequent_prompts() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
            "thr-malformed-update",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    // Turn 1 receives a malformed/unsupported account/updated notification mid-turn.
    server.push_turn(
        turn_start_response_envelope("turn-1"),
        vec![
            account_updated_notification(Some("unsupportedFutureAuthMode"), None, None),
            item_completed_agent_message("thr-malformed-update", "turn-1", "Should not be trusted"),
            turn_completed_notification("thr-malformed-update", "turn-1"),
        ],
    );

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("initial open succeeds");

    let turn1_err = session
        .run_turn(&mut server, "Turn 1")
        .expect_err("malformed account/updated must fail active turn");
    assert!(matches!(turn1_err, SimulationError::WireDecode(_)));
    assert_eq!(server.turn_start_count(), 1);

    // Subsequent prompt MUST fail closed BEFORE dispatching turn/start because
    // account certainty was invalidated before propagating the decode error.
    let turn2_err = session
        .run_turn(&mut server, "Turn 2 must never dispatch")
        .expect_err("next turn must fail closed after malformed account/updated");
    assert_eq!(
        turn2_err,
        SimulationError::Account(AccountGateError::AccountSwitched {
            detail: "malformed or unsupported account/updated notification invalidated account certainty",
        })
    );
    assert_eq!(
        server.turn_start_count(),
        1,
        "zero additional turn/start calls after invalidation"
    );
}

#[test]
fn interleaved_account_updated_between_auth_status_and_account_read_fails_closed() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
        account_read_chatgpt_envelope(
            Some("user_01J_EXTERNAL_AFTER_SWITCH"),
            Some("ext@example.com"),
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
    // An account switch arrives between getAuthStatus ("chatgpt") and account/read
    // (now reflecting an external token session). The gate must fail closed.
    server.push_interleaved_updates_between_auth_and_account(vec![account_updated_notification(
        Some("chatgptAuthTokens"),
        Some(WirePlanType::Pro),
        None,
    )]);

    let err = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect_err(
        "interleaved account/updated between getAuthStatus and account/read must fail closed",
    );
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::AccountSwitched {
            detail: "interleaved account/updated between getAuthStatus and account/read broke same-account continuity",
        })
    );
    assert!(!server.has_prompt_effect());
    assert_eq!(
        server.dispatched_methods(),
        vec![
            METHOD_CONFIG_READ,
            METHOD_GET_AUTH_STATUS,
            METHOD_ACCOUNT_READ,
        ]
    );
}

#[test]
fn turn_frame_decode_error_preserves_queued_account_switch_and_blocks_next_prompt() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
            "thr-decode-then-switch",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );
    // Malformed item/completed (missing required completedAtMs) precedes an
    // account/updated switch to apiKey in the same turn batch.
    server.push_turn(
        turn_start_response_envelope("turn-1"),
        vec![
            json!({
                "jsonrpc": "2.0",
                "method": "item/completed",
                "params": {
                    "threadId": "thr-decode-then-switch",
                    "turnId": "turn-1",
                    "item": {
                        "type": "agentMessage",
                        "id": "item-bad",
                        "text": "missing completedAtMs",
                    }
                }
            }),
            account_updated_notification(Some("apikey"), None, None),
        ],
    );

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("initial open succeeds");

    let turn1_err = session
        .run_turn(&mut server, "Turn 1")
        .expect_err("malformed item/completed must fail turn 1");
    assert!(matches!(turn1_err, SimulationError::WireDecode(_)));
    assert_eq!(server.turn_start_count(), 1);

    // The queued account/updated MUST NOT have been discarded by the earlier
    // decode error: Turn 2 must fail closed with zero additional turn/start.
    let turn2_err = session
        .run_turn(&mut server, "Turn 2 must never dispatch")
        .expect_err("next turn must fail closed under observed account switch");
    assert_eq!(
        turn2_err,
        SimulationError::Account(AccountGateError::AccountSwitched {
            detail: "account/updated switched from ChatGPT to API key",
        })
    );
    assert_eq!(server.turn_start_count(), 1);
}

#[test]
fn workspace_routing_ready_notification_requires_account_read_reverification() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
    // still re-verifies via config/read + getAuthStatus + account/read before turn/start.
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
    server.push_auth_status(managed_chatgpt_auth_status());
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
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
    server.push_auth_status(managed_chatgpt_auth_status());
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
    // Assert outbound thread/resume targeted the exact threadId.
    let resume_req = server
        .dispatched_requests()
        .iter()
        .rfind(|req| req.method == METHOD_THREAD_RESUME)
        .expect("thread/resume was dispatched");
    assert_eq!(resume_req.params["threadId"], json!("thr-resume"));

    // Drift 2: Same account, but resumed thread silently drifted to gpt-5.3-codex.
    server.push_config_read(config_read_envelope(
        Some(DEFAULT_OPENAI_PROVIDER),
        Some(ASTRA_MODEL_ID),
        Some("high"),
    ));
    server.push_auth_status(managed_chatgpt_auth_status());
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
    server.push_auth_status(managed_chatgpt_auth_status());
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

    // Drift 4: Same account, provider, model, and effort, but server substitutes
    // a different thread ID in ThreadResumeResponse -> must fail closed before prompt.
    server.push_config_read(config_read_envelope(
        Some(DEFAULT_OPENAI_PROVIDER),
        Some(ASTRA_MODEL_ID),
        Some("high"),
    ));
    server.push_auth_status(managed_chatgpt_auth_status());
    server.push_account_read(account_read_chatgpt_envelope(
        Some("user_01J_A"),
        Some("a@example.com"),
        WirePlanType::Pro,
        None,
        None,
        true,
    ));
    server.push_thread_resume(thread_effective_envelope(
        "thr-substituted-other",
        ASTRA_MODEL_ID,
        DEFAULT_OPENAI_PROVIDER,
        Some("high"),
    ));
    let err = session
        .resume(&mut server, &astra_selection_high())
        .expect_err("substituted threadId on resume must fail closed");
    assert_eq!(
        err,
        SimulationError::Account(AccountGateError::ResumeDrift {
            reason: "resumed thread id did not match requested pinned thread id",
        })
    );
    assert!(!server.has_prompt_effect());
}

// ---------------------------------------------------------------------------
// 4. gpt-6.3-astra catalog membership vs effective model/effort, active-turn
//    binding, reroute, and quota/entitlement failures (never retry fallback)
// ---------------------------------------------------------------------------

#[test]
fn astra_catalog_membership_does_not_mask_effective_model_or_effort_substitution() {
    let mut sub_model_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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

    let mut sub_effort_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
        managed_chatgpt_auth_status(),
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
    server.push_turn(
        turn_start_response_envelope("turn-1"),
        vec![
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
        ],
    );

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
    assert_eq!(server.turn_start_count(), 1);
}

#[test]
fn active_turn_binding_isolates_mixed_turns_and_rejects_interrupted_or_missing_completion() {
    let mut server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
            "thr-bind",
            ASTRA_MODEL_ID,
            DEFAULT_OPENAI_PROVIDER,
            Some("high"),
        ),
    );

    // Turn 1: Mixed-turn notifications — unrelated turn text and unrelated reroute
    // must NOT contaminate or fail the active turn ("turn-active").
    server.push_turn(
        turn_start_response_envelope("turn-active"),
        vec![
            model_rerouted_notification(
                "thr-bind",
                "turn-other",
                ASTRA_MODEL_ID,
                "gpt-5.3-codex",
                "highRiskCyberActivity",
            ),
            item_completed_agent_message("thr-bind", "turn-other", "UNRELATED TURN TEXT"),
            item_completed_agent_message("thr-other", "turn-active", "UNRELATED THREAD TEXT"),
            item_completed_agent_message("thr-bind", "turn-active", "Exact active turn output"),
            turn_completed_notification("thr-bind", "turn-active"),
        ],
    );

    // Turn 2: Active turn finishes with status="interrupted" -> must fail closed.
    server.push_turn(
        turn_start_response_envelope("turn-interrupted"),
        vec![
            item_completed_agent_message("thr-bind", "turn-interrupted", "Partial output"),
            turn_interrupted_notification("thr-bind", "turn-interrupted"),
        ],
    );

    // Turn 3: Active turn never receives matching turn/completed (only an
    // unrelated turn completes) -> must fail closed, never releasing output.
    server.push_turn(
        turn_start_response_envelope("turn-missing-complete"),
        vec![
            item_completed_agent_message("thr-bind", "turn-missing-complete", "Unconfirmed output"),
            turn_completed_notification("thr-bind", "turn-other"),
        ],
    );

    let mut session = SimulatedTrustedSession::open(
        &mut server,
        &TrustedChatgptPolicy::cached_chatgpt_only(),
        &astra_selection_high(),
    )
    .expect("open succeeds");

    let out1 = session
        .run_turn(&mut server, "Turn 1")
        .expect("matching completed turn succeeds cleanly");
    assert_eq!(out1.turn_id, "turn-active");
    assert_eq!(out1.text, "Exact active turn output");

    let err2 = session
        .run_turn(&mut server, "Turn 2")
        .expect_err("interrupted turn must fail closed");
    assert_eq!(
        err2,
        SimulationError::AstraTurn(AstraTurnFailure::TurnInterrupted)
    );

    let err3 = session
        .run_turn(&mut server, "Turn 3")
        .expect_err("missing matching turn/completed must fail closed");
    assert_eq!(
        err3,
        SimulationError::AstraTurn(AstraTurnFailure::TurnMissingCompletion)
    );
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
            managed_chatgpt_auth_status(),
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
        server.push_turn(turn_start_response_envelope("turn-1"), notifications);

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
    let mut missing_model_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
        vec![
            METHOD_CONFIG_READ,
            METHOD_GET_AUTH_STATUS,
            METHOD_ACCOUNT_READ,
            METHOD_MODEL_LIST,
        ]
    );

    let mut unsupported_effort_server = ScriptedEvidenceServer::new(
        config_read_envelope(
            Some(DEFAULT_OPENAI_PROVIDER),
            Some(ASTRA_MODEL_ID),
            Some("high"),
        ),
        managed_chatgpt_auth_status(),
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
        vec![
            METHOD_CONFIG_READ,
            METHOD_GET_AUTH_STATUS,
            METHOD_ACCOUNT_READ,
            METHOD_MODEL_LIST,
        ]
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
