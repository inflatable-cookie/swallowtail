use crate::CleanupOutcome;
use std::error::Error;
use std::fmt;
use swallowtail_core::{FailureClassification, SafeDiagnostic, SessionRef};

#[derive(Clone, Debug, Eq, PartialEq)]
/// Safe provider-neutral runtime failure retaining an exact diagnostic.
pub struct RuntimeFailure {
    diagnostic: SafeDiagnostic,
    provider_session_ref: Option<Box<SessionRef>>,
    cleanup: Option<Box<CleanupOutcome>>,
}

impl RuntimeFailure {
    #[must_use]
    /// Creates a runtime failure from a redacted safe diagnostic.
    pub const fn new(diagnostic: SafeDiagnostic) -> Self {
        Self {
            diagnostic,
            provider_session_ref: None,
            cleanup: None,
        }
    }

    #[must_use]
    /// Returns the exact safe diagnostic and optional portable classification.
    pub const fn diagnostic(&self) -> &SafeDiagnostic {
        &self.diagnostic
    }

    /// Returns the cleanup evidence when a failed operation settled owned work.
    #[must_use]
    pub fn cleanup(&self) -> Option<&CleanupOutcome> {
        self.cleanup.as_deref()
    }

    /// Attaches cleanup evidence without changing the original failure.
    ///
    /// Repeated calls retain the most severe cleanup outcome.
    #[must_use]
    pub fn with_cleanup(mut self, cleanup: CleanupOutcome) -> Self {
        let cleanup = match self.cleanup.take() {
            Some(previous) => previous.merge(cleanup),
            None => cleanup,
        };
        self.cleanup = Some(Box::new(cleanup));
        self
    }

    /// Returns provider-session identity carried as contextual failure evidence.
    ///
    /// Its presence does not imply ownership or authority to mutate the session.
    #[must_use]
    pub const fn provider_session_ref(&self) -> Option<&SessionRef> {
        match &self.provider_session_ref {
            Some(provider_session_ref) => Some(provider_session_ref),
            None => None,
        }
    }

    /// Adds an opaque provider-session reference as contextual failure evidence.
    #[must_use]
    pub fn with_provider_session_ref(mut self, provider_session_ref: SessionRef) -> Self {
        self.provider_session_ref = Some(Box::new(provider_session_ref));
        self
    }

    /// Adds portable evidence without replacing the exact safe diagnostic.
    #[must_use]
    pub fn with_failure_classification(mut self, classification: FailureClassification) -> Self {
        self.diagnostic = self.diagnostic.with_failure_classification(classification);
        self
    }
}

impl fmt::Display for RuntimeFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.diagnostic.fmt(formatter)
    }
}

impl Error for RuntimeFailure {}
