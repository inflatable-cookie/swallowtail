#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "examples abbreviate error handling"
)]
#![allow(
    missing_docs,
    reason = "examples are illustrative programs, not documented API"
)]

//! Compile-checked companion to `docs/guides/quickstart.md`.
//!
//! Each function mirrors one numbered section of that guide. The functions
//! are referenced from `main` and never run provider work: building this
//! example is the executable proof that the published user path compiles.

use futures_util::StreamExt as _;
use std::path::PathBuf;
use swallowtail_adapter_codex::{
    CODEX_CLI_AXIS, CodexExecProfileInput, CodexModelSelection, CodexPreparationInput,
    CodexPreparationProbe, CodexPreparedDriver, CodexPreparedExec, CodexPreparedIntegration,
    codex_chatgpt_subscription_access_profile, prepare_codex,
};
use swallowtail_core::{
    AccessStatus, ConfiguredInstanceId, ExecutionHostId, ExternalNetworkPolicy,
    ExternalSearchPolicy, InstanceRevision, InterfaceVersionAxis,
};
use swallowtail_host_local::{LocalHostServices, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, DiscoveryCancellation, ExecutableRef, HostServices,
    InstalledExecutableTarget, OperationContent, PreparationFailure, PreparedAccessEvidence,
    RequestId, RunHandle, RuntimeFailure, ScopeId, TerminalOutcome, WorkingResourceRef,
};

/// Section 3: approve the executable to the local host and build services.
fn approve_codex(
    limits: LocalProcessLimits,
    execution_host_id: ExecutionHostId,
    executable_ref: ExecutableRef,
    executable_path: PathBuf,
) -> (LocalHostServices, InstalledExecutableTarget) {
    let codex_axis = InterfaceVersionAxis::new(CODEX_CLI_AXIS).expect("version axis is valid");
    let (builder, target) = LocalProcessHost::builder(limits).approve_installed_executable(
        executable_ref,
        codex_axis,
        executable_path,
    );
    let local = builder.build_services(execution_host_id);
    (local, target)
}

/// Section 4: prepare the Codex integration for one structured exec run.
async fn prepare_structured_codex(
    host: ExecutionHostId,
    services: HostServices,
    target: InstalledExecutableTarget,
    environment: swallowtail_runtime::EnvironmentRef,
    access_status: AccessStatus,
    deadline: Deadline,
) -> Result<CodexPreparedIntegration, PreparationFailure> {
    let access_profile =
        codex_chatgpt_subscription_access_profile(access_status.profile_id().clone());
    let input = CodexPreparationInput::new(
        CodexPreparedDriver::StructuredExec,
        ConfiguredInstanceId::new("codex.local").expect("instance id is valid"),
        InstanceRevision::new("1").expect("instance revision is valid"),
        host,
        target,
        environment,
        access_profile,
        PreparedAccessEvidence::caller_asserted(access_status),
    );
    let probe = CodexPreparationProbe::new(
        RequestId::new("codex-prepare").expect("request id is valid"),
        ScopeId::new("codex-prepare").expect("scope id is valid"),
        deadline,
        DiscoveryCancellation::new(),
    );
    prepare_codex(input, probe, services).await
}

/// Section 5, first half: prepare one bounded structured exec operation.
fn prepare_offline_exec(
    prepared: &CodexPreparedIntegration,
    model: CodexModelSelection,
    working_resource: WorkingResourceRef,
) -> Result<CodexPreparedExec, PreparationFailure> {
    prepared.prepare_structured_exec(CodexExecProfileInput::new(
        RequestId::new("codex-exec").expect("request id is valid"),
        OperationContent::new("consumer-owned prompt").expect("prompt is valid"),
        model,
        working_resource,
        ExternalNetworkPolicy::Denied,
        ExternalSearchPolicy::Disabled,
    ))
}

/// Section 5, second half: start the prepared run.
async fn start_exec(
    exec: &CodexPreparedExec,
    services: HostServices,
) -> Result<Box<dyn RunHandle>, RuntimeFailure> {
    exec.start_run(services).await
}

/// Section 6: drain events and the terminal outcome concurrently, then
/// close. `close` resolves to a [`CleanupOutcome`], not a `Result`, so the
/// caller retains terminal status and cleanup truth as separate values.
async fn drain_and_close(mut handle: Box<dyn RunHandle>) -> (TerminalOutcome, CleanupOutcome) {
    let mut events = handle.take_events().expect("event stream");
    let terminal = handle.take_terminal_outcome().expect("terminal outcome");
    let ((), terminal) = futures_util::join!(
        async { while let Some(_event) = events.next().await {} },
        terminal,
    );
    let cleanup = handle.close().await;
    (terminal, cleanup)
}

fn main() {
    let _ = approve_codex;
    let _ = prepare_structured_codex;
    let _ = prepare_offline_exec;
    let _ = start_exec;
    let _ = drain_and_close;
}
