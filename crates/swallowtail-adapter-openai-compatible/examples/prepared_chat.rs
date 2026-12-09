//! Prepared model selection and inference against an externally approved base.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "examples abbreviate error handling"
)]

use std::num::NonZeroU64;
use swallowtail_adapter_openai_compatible::{
    EndpointDescriptor, EndpointPreset, PreparationInput, PreparedRun, prepare,
};
use swallowtail_core::{ModelId, ModelRoute, ModelRouteId, ModelRouteRevision};
use swallowtail_runtime::{
    HostServices, OperationContent, OperationPolicy, RequestId, StructuredRunRequest,
};

/// The host grants the URL and audience described by the caller's endpoint selection.
pub fn prepare_text_run(
    approved_base: &str,
    access: PreparationInput,
    services: &HostServices,
    model: ModelId,
    text: OperationContent,
) -> Result<PreparedRun, Box<dyn std::error::Error>> {
    let endpoint = EndpointDescriptor::new(EndpointPreset::Ollama, approved_base)?;
    let chat = prepare(endpoint, access, services)?;
    let selection = ModelRoute::new(
        ModelRouteId::new("example.selected-model")?,
        ModelRouteRevision::new("1")?,
        chat.instance().id().clone(),
        model,
        chat.instance().capabilities().clone(),
    );
    let request = StructuredRunRequest::new(
        RequestId::new("example.run")?,
        text,
        OperationPolicy::offline(),
    )
    .with_maximum_output_tokens(NonZeroU64::new(64).expect("nonzero bound"));
    Ok(chat.prepare_run(&selection, &request)?)
}

fn main() {}
