//! OpenCode attached HTTP/SSE harness integration for Swallowtail.
//!
//! `opencode.http` is the attached HTTP/SSE family. OpenCode 2 native ACP
//! (`opencode.acp`) lives in `swallowtail-adapter-acp`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod access;
mod activity;
mod consumer_route_projection;
mod driver;
mod failure;
mod http_v2;
mod managed;
pub use managed::{OpenCodeOwnedPreparedSession, OpenCodeOwnedTarget, prepare_opencode_owned};
mod prepared;
mod prepared_profile;
mod selection;
mod transport;

pub use driver::{OpenCodeHttpDriver, opencode_http_descriptor};
pub use prepared::{
    OpenCodePreparationInput, OpenCodePreparationProbe, OpenCodePreparedIntegration,
    OpenCodePreparedServerObservation, prepare_opencode_attached,
};
pub use prepared_profile::{
    OpenCodeCatalogueProfileInput, OpenCodeModelSelection, OpenCodePreparedCatalogue,
    OpenCodePreparedDelete, OpenCodePreparedEvidence, OpenCodePreparedRun,
    OpenCodePreparedRunFuture, OpenCodePreparedSession, OpenCodePreparedSessionCatalogue,
    OpenCodePreparedSessionFuture, OpenCodePreparedSessionHistory, OpenCodePreparedSessionImport,
    OpenCodePreparedSessionLoadFuture, OpenCodePreparedSessionReconciliation,
    OpenCodeRunProfileInput, OpenCodeSessionCatalogueInput, OpenCodeSessionHistoryInput,
    OpenCodeSessionManagementInput, OpenCodeSessionProfileInput,
    OpenCodeSessionReconciliationInput,
};
pub use selection::{
    OPENCODE_BASELINE_VERSION, OPENCODE_LATEST_QUALIFIED_VERSION, OPENCODE_SERVER_AXIS,
    opencode_http_claim, opencode_server_binding,
};
