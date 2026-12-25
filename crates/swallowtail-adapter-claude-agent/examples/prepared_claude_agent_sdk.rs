#![allow(
    dead_code,
    reason = "call-shape example: the functions are compile-checked and main is intentionally empty"
)]

//! Claude Agent SDK sidecar route: the application provisions the exact
//! approved Node runtime, the source-tagged sidecar entry point, the exact
//! `@anthropic-ai/claude-agent-sdk` package with its peer dependencies, and
//! the exact platform package that carries the native `claude` binary, all
//! through a host-approved interpreted-script launch recipe. The approved
//! environment carries the SDK module, the native binary, and the shipped
//! manifest (`CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE`,
//! `CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY`,
//! `CLAUDE_AGENT_SDK_SIDECAR_MANIFEST`). Swallowtail never installs, vendors,
//! updates, repairs, or redistributes any of them.
//!
//! The user runs the official Claude login out of band. Swallowtail never
//! holds the subscription credential: it leases a delegated reference, and
//! the native binary authenticates itself.
//!
//! Close is the interesting part. The upstream SDK offers no joined stop, so
//! the sidecar joins its own retained native handle to a declared bound and
//! the host makes the declared descendant termination attempt. Every stage sits
//! inside the caller's single `SessionCleanupRequest` deadline. Close reports
//! `Clean` only where the host attests `OwnedTreeEmpty`; on ordinary macOS a
//! confirmed root-only completion is the accepted `Degraded` posture, and an
//! observed surviving descendant or unconfirmed root exit is `Failed`.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "examples abbreviate error handling"
)]

use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkApiKeySource, ClaudeAgentSdkAuthEvidence, ClaudeAgentSdkPackageNativePair,
    ClaudeAgentSdkPermissionMode, ClaudeAgentSdkPreparedSession, ClaudeAgentSdkSessionHandle,
    ClaudeAgentSdkSessionPreparation, ClaudeAgentSdkSessionProfile, ClaudeAgentSdkTool,
    prepare_claude_agent_sdk_session,
};
use swallowtail_runtime::{
    CallbackResponse, CleanupOutcome, HostServices, InteractiveSessionHandle, OperationContent,
    PreparationFailure, RuntimeFailure, RuntimeTurnId, SessionCleanupRequest, SessionOptions,
    TerminalOutcome, TurnRequest,
};

fn prepare_session(
    input: ClaudeAgentSdkSessionPreparation,
) -> Result<ClaudeAgentSdkPreparedSession, PreparationFailure> {
    // This layer admits no session options: model, effort, thinking, resume,
    // and fork are later layers.
    prepare_claude_agent_sdk_session(input, SessionOptions::default())
}

fn prepare_trusted_project_session(
    input: ClaudeAgentSdkSessionPreparation,
) -> Result<ClaudeAgentSdkPreparedSession, PreparationFailure> {
    let pair = ClaudeAgentSdkPackageNativePair::from_package_version("0.3.337")
        .expect("qualified SDK 0.3.337 / native 2.1.337 pair");
    let profile = ClaudeAgentSdkSessionProfile::new(
        [
            ClaudeAgentSdkTool::Read,
            ClaudeAgentSdkTool::Glob,
            ClaudeAgentSdkTool::Grep,
            ClaudeAgentSdkTool::Edit,
            ClaudeAgentSdkTool::Write,
            ClaudeAgentSdkTool::MultiEdit,
            ClaudeAgentSdkTool::Bash,
        ],
        ClaudeAgentSdkPermissionMode::AcceptEdits,
    )?;
    prepare_claude_agent_sdk_session(
        input
            .with_package_native_pair(pair)
            .with_session_profile(profile)
            .with_trusted_project(),
        SessionOptions::default(),
    )
}

/// Opens a session and closes it unprompted when the launch named an API-key source.
/// Billing stays unknown on the session this returns, so an application that
/// shows billing must say so.
async fn open_unless_key_source_named(
    prepared: &ClaudeAgentSdkPreparedSession,
    services: HostServices,
    cleanup: SessionCleanupRequest,
) -> Result<Result<ClaudeAgentSdkSessionHandle, ClaudeAgentSdkAuthEvidence>, RuntimeFailure> {
    let session = prepared.open_route_session(services.clone()).await?;
    let evidence = session.auth_evidence();
    if evidence.api_key_source() == ClaudeAgentSdkApiKeySource::Named {
        let _ = Box::new(session).close(cleanup, services).await;
        return Ok(Err(evidence));
    }
    Ok(Ok(session))
}

async fn open_and_prompt(
    prepared: &ClaudeAgentSdkPreparedSession,
    services: HostServices,
    turn_id: RuntimeTurnId,
    content: OperationContent,
    cleanup: SessionCleanupRequest,
) -> Result<(TerminalOutcome, CleanupOutcome), RuntimeFailure> {
    let services_for_cleanup = services.clone();
    let mut session = prepared.open_session(services.clone()).await?;
    let mut turn = session
        .start_turn(TurnRequest::new(turn_id, content), services)
        .await?;
    // Read-only tool admission is the consumer's decision, delivered through
    // the turn's bounded callback exchange.
    let _admission = turn.take_callbacks();
    let outcome = turn
        .take_terminal_outcome()
        .expect("sidecar turns expose one terminal outcome")
        .await;
    let _ = turn.close().await;
    Ok((outcome, session.close(cleanup, services_for_cleanup).await))
}

async fn admit_tool_use(
    exchange: &swallowtail_runtime::CallbackExchange,
    response: CallbackResponse,
) -> Result<(), RuntimeFailure> {
    exchange.responder().respond(response).await
}

fn main() {}
