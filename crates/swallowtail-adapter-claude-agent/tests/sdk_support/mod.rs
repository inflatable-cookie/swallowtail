// Every integration binary compiles this module tree but uses only a subset;
// unused-fixture lints fire per binary, not per module.
#[allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
mod cancel;
#[allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
mod capture;
#[allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
mod host;
#[allow(
    dead_code,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
mod selection;

#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) use cancel::{drop_within, poll_once};
#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) use capture::{
    SDK_RESULT_FIELD_NAMES, SanitizedCaptureJournal, SanitizedHarnessRecord, SanitizedWireCapture,
    capture_process, captured_services, captured_services_with_journal, record_open_failure,
    record_success,
};
#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) use host::{CleanupEvent, SdkFixtureHost, SdkScenario, Stall};
#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
pub(crate) use selection::{
    cleanup_request, expired_cleanup_request, preparation, preparation_with_deadline,
    prepared_session, prepared_session_for, prepared_session_with, prepared_session_with_mcp,
    turn_request,
};
