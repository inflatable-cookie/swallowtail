//! One attached, text-only Chat Completions route with explicit endpoint admission.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod access;
mod catalogue;
mod endpoint;
mod prepared;
mod run;
mod wire;

#[cfg(test)]
#[path = "../tests/qualification.rs"]
mod qualification;

pub use endpoint::{EndpointAuthentication, EndpointDescriptor, EndpointPreset, ModelListing};
pub use prepared::{
    PreparationInput, PreparedCatalogue, PreparedChat, PreparedRun, driver_descriptor, prepare,
};

use swallowtail_core::SafeDiagnostic;
use swallowtail_runtime::RuntimeFailure;

/// Route id shared by every explicitly selected endpoint descriptor.
pub const ROUTE_ID: &str = "openai-compatible.chat";

fn failure(code: &'static str, message: &'static str) -> RuntimeFailure {
    RuntimeFailure::new(SafeDiagnostic::new(code, message))
}
