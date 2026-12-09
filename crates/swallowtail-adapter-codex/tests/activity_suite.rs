#[path = "legacy_corpus_support/mod.rs"]
mod legacy_corpus_support;
#[allow(
    unused_imports,
    reason = "shared test support: each test target compiles it and uses a subset"
)]
use crate::support;

#[path = "compatibility_corpus.rs"]
mod compatibility_corpus;
#[path = "legacy_app_server_corpus.rs"]
mod legacy_app_server_corpus;
#[path = "legacy_exec_corpus.rs"]
mod legacy_exec_corpus;
#[path = "lifecycle_compatibility_corpus.rs"]
mod lifecycle_compatibility_corpus;
#[path = "session_continuity_corpus.rs"]
mod session_continuity_corpus;
