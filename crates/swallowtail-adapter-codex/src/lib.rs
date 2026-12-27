//! Codex harness drivers for Swallowtail.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

// Keep the session-open unit regression on the same preflight fixtures as the
// public app-server route tests.
#[cfg(test)]
extern crate self as swallowtail_adapter_codex;

#[cfg(test)]
#[allow(
    dead_code,
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
#[path = "../tests/support/preflight.rs"]
mod preflight_fixture;

mod access;
mod addable;
mod app_server;
mod app_server_activity;
mod callback_exchange;
mod chatgpt_preflight;
mod cli_version;
mod consumer_route_projection;
mod discovery;
mod exec;
mod exec_activity;
mod exec_events;
mod exec_handle;
mod exec_input;
mod exec_pump;
mod exec_validation;
mod limits;
mod model_verbosity;
mod native_command_approval;
mod native_sign_in;
mod prepared;
mod prepared_profile;
mod process_close;
mod registered_tools;
mod rpc;
mod safe_excerpt;
mod selection;
mod session;
mod session_access;
mod session_input;
mod session_management;
mod session_open;
mod session_replay;
mod subagent_description;
mod thread_catalogue;
mod turn_state;
mod user_input;
#[cfg(unix)]
#[allow(
    dead_code,
    reason = "internal discovery for the future trusted workspace route"
)]
mod workspace_discovery;

// Run the private component with the real RPC connection in the app-server
// suite without exporting a discovery or test facade.
#[cfg(all(test, unix))]
#[path = "../tests/workspace_discovery/mod.rs"]
mod app_server_suite;

pub use access::{CODEX_CHATGPT_SUBSCRIPTION_AUDIENCE, codex_chatgpt_subscription_access_profile};
pub use addable::{
    CODEX_APP_SERVER_ADDABLE_ROUTE_ID, CODEX_APP_SERVER_BINARY_PATH_FIELD_ID,
    CODEX_APP_SERVER_ENVIRONMENT_FIELD_ID, codex_app_server_addable_route_descriptor,
};
pub use app_server::{CodexAppServerDriver, codex_app_server_descriptor};
pub use chatgpt_preflight::{
    CodexAccountFingerprint, CodexAccountPlan, CodexChatgptPreflightEvidence,
    CodexChatgptPreflightOutcome, CodexChatgptPreflightRequest, CodexModelCatalogEvidence,
    CodexPreflightBlocker, CodexPreflightCancellation, CodexPreflightRefusal,
};
pub use exec::{CodexExecDriver, codex_exec_descriptor};
pub use model_verbosity::CodexModelVerbosity;
pub use native_command_approval::{
    CODEX_NATIVE_COMMAND_DECISION_ACCEPT, CODEX_NATIVE_COMMAND_DECISION_CANCEL,
    CODEX_NATIVE_COMMAND_DECISION_DECLINE,
};
pub use native_sign_in::{CodexSignedInAuthEvidence, CodexSignedInTrustedProjectSessionHandle};
pub use prepared::{
    CodexPreparationInput, CodexPreparationProbe, CodexPreparedDriver, CodexPreparedIntegration,
    prepare_codex,
};
pub use prepared_profile::{
    CodexExecProfileInput, CodexModelSelection, CodexPreparedArchive, CodexPreparedCatalogue,
    CodexPreparedDelete, CodexPreparedEvidence, CodexPreparedExec, CodexPreparedRestore,
    CodexPreparedSession, CodexPreparedSessionCatalogue, CodexPreparedSessionFuture,
    CodexPreparedSessionHistory, CodexPreparedSessionImport, CodexPreparedSessionKind,
    CodexPreparedSessionLoadFuture, CodexPreparedSessionReconciliation,
    CodexPreparedSignedInSessionFuture, CodexPreparedSignedInTrustedProjectSession,
    CodexPreparedTrustedProjectSession, CodexSessionCatalogueInput, CodexSessionHistoryInput,
    CodexSessionManagementInput, CodexSessionProfileInput, CodexSessionReconciliationInput,
};
pub use registered_tools::{
    CODEX_REGISTERED_TOOL_NAME_SEPARATOR, CODEX_REGISTERED_TOOL_ROUTE, CodexRegisteredToolBinding,
};
pub use selection::{
    CODEX_APP_SERVER_BASELINE_VERSION, CODEX_APP_SERVER_THREAD_CATALOGUE_BASELINE_VERSION,
    CODEX_CLI_AXIS, CODEX_EXEC_BASELINE_VERSION, CODEX_LATEST_QUALIFIED_VERSION,
    codex_app_server_claim, codex_app_server_lifecycle_claim, codex_cli_binding, codex_exec_claim,
};
pub use session_access::{
    codex_approval_request_extension, codex_bounded_workspace_access_policy,
    codex_bounded_workspace_capability, codex_native_command_approval_extension,
    codex_provider_request_extensions, codex_user_input_request_extension,
};
#[cfg(unix)]
pub use workspace_discovery::{
    CodexNativeDiscoveryEvidence, CodexNativeDiscoveryRequest, CodexNativeSkillEvidence,
};
