//! Exact official Codex app-server protocol 0.174.0 and 0.179.0 citations,
//! delta ledger, missing-proof register, and production integration points.
//!
//! TEST-ONLY EVIDENCE MODULE: this module changes no public API, no defaults,
//! and no production runtime behavior. All citations pin exact official
//! `openai/codex` release tags and commits inspected offline.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct OfficialReleaseCitation {
    pub(super) version: &'static str,
    pub(super) github_tag: &'static str,
    pub(super) tag_object_sha: &'static str,
    pub(super) commit_sha: &'static str,
}

pub(super) const CODEX_PROTOCOL_0_174_0: OfficialReleaseCitation = OfficialReleaseCitation {
    version: "0.174.0",
    github_tag: "rust-v0.174.0",
    tag_object_sha: "1aa9d8b4d3737552402b954ea6cd8a83e8307605",
    commit_sha: "2d42293d1d32079068f1e4ed8aa70fdbf146ec01",
};

pub(super) const CODEX_PROTOCOL_0_179_0: OfficialReleaseCitation = OfficialReleaseCitation {
    version: "0.179.0",
    github_tag: "rust-v0.179.0",
    tag_object_sha: "d87013953bd3d917a546894a1c92ad5926d7f200",
    commit_sha: "def35dcf1e9d26e96d542cbe87d9db15d088cb6b",
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ProtocolDeltaStatus {
    IdenticalBetween0174And0179,
    AdditiveIn0179,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ProtocolSurfaceCitation {
    pub(super) rpc_or_type: &'static str,
    pub(super) source_path: &'static str,
    pub(super) delta: ProtocolDeltaStatus,
    pub(super) summary: &'static str,
}

/// Exact official `openai/codex` source citations backing the typed test
/// contract and synthetic JSON-RPC envelopes in this module.
pub(super) const PROTOCOL_CITATIONS: &[ProtocolSurfaceCitation] = &[
    ProtocolSurfaceCitation {
        rpc_or_type: "account/read (GetAccountParams, GetAccountResponse, Account, WorkspaceRouting)",
        source_path: "codex-rs/app-server-protocol/src/protocol/v2/account.rs",
        delta: ProtocolDeltaStatus::AdditiveIn0179,
        summary: "GetAccountResponse exposes account (apiKey|chatgpt|amazonBedrock|gcp), optional userId, requiresOpenaiAuth, and experimental workspaceRouting.chatgptAccountId; 0.179.0 adds SpendControlUnit, supportsChatgptAccountSwitching, and GetAccountRateLimitsParams.threadId without altering GetAccountResponse wire fields.",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "account/read server assembly and AccountUpdatedNotification emission",
        source_path: "codex-rs/app-server/src/request_processors/account_processor/workspace_routing.rs",
        delta: ProtocolDeltaStatus::AdditiveIn0179,
        summary: "account/read populates userId, account (with workspaceName for ChatGPT), requiresOpenaiAuth, and optional workspaceRouting; emits account/updated with reason=workspaceRoutingReady once background routing resolves for the same owner generation. 0.179.0 adds discovery_override to WorkspaceRoutingKey.",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "account/updated (AccountUpdatedNotification, AccountUpdateReason, AuthMode)",
        source_path: "codex-rs/app-server-protocol/src/protocol/common.rs",
        delta: ProtocolDeltaStatus::AdditiveIn0179,
        summary: "Server notification method \"account/updated\" carries authMode (apikey|chatgpt|chatgptAuthTokens|headers|agentIdentity|personalAccessToken|bedrockApiKey|bedrockAccessKeys), planType, and optional reason (workspaceRoutingReady|unknown).",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "config/read (ConfigReadParams, ConfigReadResponse, Config.model_provider)",
        source_path: "codex-rs/app-server-protocol/src/protocol/v2/config.rs",
        delta: ProtocolDeltaStatus::AdditiveIn0179,
        summary: "Returns effective config (snake_case fields including model, model_provider, model_reasoning_effort, forced_chatgpt_workspace_id, forced_login_method) plus origins and optional layers; 0.179.0 adds OtelExporter::Gateway and hook includeWorkspaceRoots.",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "model/list and model/rerouted (ModelListResponse, Model, ModelReroutedNotification)",
        source_path: "codex-rs/app-server-protocol/src/protocol/v2/model.rs",
        delta: ProtocolDeltaStatus::IdenticalBetween0174And0179,
        summary: "Byte-identical between 0.174.0 and 0.179.0. model/list reports catalog membership, hidden flag, supportedReasoningEfforts, availabilityNux, and upgrade metadata; model/rerouted reports threadId, turnId, fromModel, toModel, and reason (highRiskCyberActivity).",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "thread/start and thread/resume effective model/provider/effort",
        source_path: "codex-rs/app-server-protocol/src/protocol/v2/thread.rs",
        delta: ProtocolDeltaStatus::AdditiveIn0179,
        summary: "ThreadStartResponse and ThreadResumeResponse both return effective model, modelProvider, and reasoningEffort alongside thread.id.",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "Server-side thread resume account check exemption",
        source_path: "codex-rs/app-server/src/request_processors/thread_resume_account.rs",
        delta: ProtocolDeltaStatus::IdenticalBetween0174And0179,
        summary: "Byte-identical between 0.174.0 and 0.179.0. Server enforces CliResumeAccountCheck ONLY for client_name in {\"codex-tui\", \"codex_exec\"}; Swallowtail is exempt and must enforce client-side account and effective-model resume drift checks.",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "TurnError and CodexErrorInfo (quota, spend, and entitlement failures)",
        source_path: "codex-rs/app-server-protocol/src/protocol/v2/shared.rs",
        delta: ProtocolDeltaStatus::AdditiveIn0179,
        summary: "CodexErrorInfo distinguishes usageLimitExceeded, rateLimitExceeded, sessionBudgetExceeded, apiKeySpendLimitExceeded, projectSpendLimitExceeded, organizationSpendLimitExceeded, modelNotFound, unauthorized, policyCapacityUnavailable, cyberPolicy, inferenceHookDenied; 0.179.0 adds gatewaySpendLimitExceeded.",
    },
    ProtocolSurfaceCitation {
        rpc_or_type: "ErrorNotification and TurnCompletedNotification",
        source_path: "codex-rs/app-server-protocol/src/protocol/v2/notification.rs",
        delta: ProtocolDeltaStatus::IdenticalBetween0174And0179,
        summary: "Byte-identical between 0.174.0 and 0.179.0. error notification carries error (TurnError), willRetry, threadId, and turnId; turn/completed carries threadId and turn (id, status, error).",
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ProductionIntegrationPoint {
    pub(super) file_path: &'static str,
    pub(super) current_gap: &'static str,
    pub(super) required_opt_in_behavior: &'static str,
}

/// Concrete production integration points in `swallowtail-adapter-codex` where
/// the future trusted prepared opt-in will wire these checks (NOT modified by
/// this test-only suite).
pub(super) const PRODUCTION_INTEGRATION_POINTS: &[ProductionIntegrationPoint] = &[
    ProductionIntegrationPoint {
        file_path: "crates/swallowtail-adapter-codex/src/prepared.rs",
        current_gap: "CodexPreparationInput carries caller-supplied AccessProfile and PreparedAccessEvidence only; it has no opt-in trusted ChatGPT account policy or pinned account fingerprint.",
        required_opt_in_behavior: "Add explicit opt-in trusted ChatGPT account/model selection policy without changing default preparation behavior.",
    },
    ProductionIntegrationPoint {
        file_path: "crates/swallowtail-adapter-codex/src/app_server/session_role.rs",
        current_gap: "open_session, load_session, and resume_session jump straight from initialize to thread/start or thread/resume without reading config/read, account/read, or model/list.",
        required_opt_in_behavior: "When the trusted opt-in is enabled, run config/read -> account/read -> model/list preflight before thread/start or thread/resume and fail closed before any prompt effect.",
    },
    ProductionIntegrationPoint {
        file_path: "crates/swallowtail-adapter-codex/src/session_open.rs",
        current_gap: "PendingSessionOpen::finish validates only thread.id and history bounds; it ignores response.model, response.modelProvider, and response.reasoningEffort.",
        required_opt_in_behavior: "Verify effective model, modelProvider, and reasoningEffort in ThreadStartResponse/ThreadResumeResponse against the requested selection and fail closed on substitution or resume drift.",
    },
    ProductionIntegrationPoint {
        file_path: "crates/swallowtail-adapter-codex/src/rpc/pump.rs",
        current_gap: "Between turns, non-lifecycle notifications (including account/updated) are silently dropped.",
        required_opt_in_behavior: "Retain account/updated observations on RpcConnection so inter-turn account switches invalidate the session before the next turn/start.",
    },
    ProductionIntegrationPoint {
        file_path: "crates/swallowtail-adapter-codex/src/turn_state/notifications.rs",
        current_gap: "ActiveTurn::handle_notification falls through to ProgressSnapshot for model/rerouted and account/updated, and collapses all TurnError.codexErrorInfo variants into generic turn_failed/provider_error.",
        required_opt_in_behavior: "Record model/rerouted as a terminal failure (never presenting rerouted output as requested and never retrying with a fallback), track mid-turn account/updated switches, and surface typed quota/entitlement diagnostics.",
    },
    ProductionIntegrationPoint {
        file_path: "crates/swallowtail-adapter-codex/src/session/interactive.rs",
        current_gap: "CodexSessionHandle::start_turn does not re-verify account stability after an inter-turn account/updated notification.",
        required_opt_in_behavior: "Re-check account/read or fail closed before dispatching turn/start whenever an account/updated notification invalidated the pinned identity.",
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct MissingProofItem {
    pub(super) id: &'static str,
    pub(super) gap: &'static str,
    pub(super) why_offline_fixture_cannot_prove_it: &'static str,
}

/// Explicit inventory of proof that this offline fixture suite CANNOT provide.
pub(super) const MISSING_PROOF_ITEMS: &[MissingProofItem] = &[
    MissingProofItem {
        id: "MP-01",
        gap: "Real backend entitlement and quota behavior for gpt-6.3-astra on a live ChatGPT subscription",
        why_offline_fixture_cannot_prove_it: "Requires live authenticated OpenAI backend responses; offline fixtures only prove client classification of documented wire envelopes.",
    },
    MissingProofItem {
        id: "MP-02",
        gap: "Whether real Codex 0.174.0/0.179.0 always populates GetAccountResponse.userId on every cached ChatGPT login without experimentalApi",
        why_offline_fixture_cannot_prove_it: "userId is Option<String> and workspaceRouting is gated behind experimental(\"account/read.workspaceRouting\"); live binary observation with a real cached login is required to confirm non-null prevalence.",
    },
    MissingProofItem {
        id: "MP-03",
        gap: "Whether real Codex 0.174.0/0.179.0 emits model/rerouted for capacity/entitlement fallback beyond ModelRerouteReason::HighRiskCyberActivity",
        why_offline_fixture_cannot_prove_it: "Official v2/model.rs currently defines only HighRiskCyberActivity; any future server-side reroute reason or silent substitution outside model/rerouted requires live observation.",
    },
    MissingProofItem {
        id: "MP-04",
        gap: "Production CodexAppServerDriver wiring of the trusted prepared opt-in",
        why_offline_fixture_cannot_prove_it: "This task is scoped to an isolated test-only fixture suite with no public API or default changes; production wiring belongs to a follow-up implementation task.",
    },
];
