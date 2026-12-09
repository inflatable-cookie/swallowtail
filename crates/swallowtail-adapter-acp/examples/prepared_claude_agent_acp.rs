#![allow(
    dead_code,
    reason = "call-shape example: the functions are compile-checked and main is intentionally empty"
)]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "examples abbreviate error handling"
)]
#![allow(
    missing_docs,
    reason = "examples are illustrative programs, not documented API"
)]

use swallowtail_adapter_acp::{
    AcpPreparationInput, AcpPreparationProbe, AcpPreparedIntegration, AcpPreparedSession,
    AcpSessionProfileInput, CLAUDE_AGENT, prepare_acp,
};
use swallowtail_runtime::{
    CleanupOutcome, HostServices, InteractiveSessionHandle, OperationContent, PreparationFailure,
    PreparedWorkingStateRestoration, RuntimeFailure, RuntimeTurnId, SessionCleanupRequest,
    TerminalOutcome, TurnRequest,
};

async fn prepare_installation(
    input: AcpPreparationInput,
    probe: AcpPreparationProbe,
    services: HostServices,
) -> Result<AcpPreparedIntegration, PreparationFailure> {
    prepare_acp(&CLAUDE_AGENT, input, probe, services).await
}

fn prepare_session(
    integration: &AcpPreparedIntegration,
    input: AcpSessionProfileInput,
) -> Result<AcpPreparedSession, PreparationFailure> {
    integration.prepare_session(input)
}

async fn open_and_prompt(
    prepared: &AcpPreparedSession,
    services: HostServices,
    cleanup: SessionCleanupRequest,
    turn_id: RuntimeTurnId,
    content: OperationContent,
) -> Result<(TerminalOutcome, CleanupOutcome), RuntimeFailure> {
    let mut session = prepared.open_session(services.clone()).await?;
    let mut turn = session
        .start_turn(TurnRequest::new(turn_id, content), services.clone())
        .await?;
    let outcome = turn
        .take_terminal_outcome()
        .expect("Claude Agent ACP turns expose one terminal outcome")
        .await;
    let _ = turn.close().await;
    Ok((outcome, session.close(cleanup, services).await))
}

fn prepare_attachment_recovery(
    prepared: &AcpPreparedSession,
    interrupted_turn_id: RuntimeTurnId,
) -> PreparedWorkingStateRestoration {
    prepared.prepare_working_state_restoration(interrupted_turn_id)
}

fn bind_http_mcp(
    input: AcpSessionProfileInput,
    server: swallowtail_adapter_acp::AcpMcpPlacement,
) -> AcpSessionProfileInput {
    input.with_http_mcp_placement(server)
}

fn _session_handle(_: Box<dyn InteractiveSessionHandle>) {}

fn main() {}
