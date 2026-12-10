//! Prepared operations on a qualified externally managed OpenCode 2 HTTP server.
#![allow(
    missing_docs,
    reason = "examples are illustrative programs, not documented API"
)]

use swallowtail_adapter_opencode::{
    OpenCodeCatalogueProfileInput, OpenCodeModelSelection, OpenCodePreparedCatalogue,
    OpenCodePreparedDelete, OpenCodePreparedIntegration, OpenCodePreparedSession,
    OpenCodePreparedSessionCatalogue, OpenCodePreparedSessionImport, OpenCodeSessionCatalogueInput,
    OpenCodeSessionHistoryInput, OpenCodeSessionManagementInput, OpenCodeSessionProfileInput,
    OpenCodeSessionReconciliationInput,
};
use swallowtail_core::{
    ModelId, ModelRouteId, ModelRouteRevision, ProviderId, ProviderSessionCatalogueBounds, TurnRef,
};
use swallowtail_runtime::{
    HostServices, PreparationFailure, ProviderSessionCandidate, ProviderSessionCatalogueId,
    ProviderSessionCatalogueOutcome, ProviderSessionHistoryBounds, ProviderSessionHistoryId,
    ProviderSessionHistoryPage, ProviderSessionImportOutcome, ProviderSessionManagementBinding,
    ProviderSessionReconciliationOutcome, RequestId, RuntimeFailure, WorkingResourceRef,
};

pub fn catalogue(
    prepared: &OpenCodePreparedIntegration,
    request_id: RequestId,
) -> Result<OpenCodePreparedCatalogue, PreparationFailure> {
    prepared.prepare_catalogue(OpenCodeCatalogueProfileInput::new(request_id))
}

/// Preparation only: the attached entry refuses open, load and resume. The
/// plan is what an imported binding is exported under.
pub fn read_only_session(
    prepared: &OpenCodePreparedIntegration,
    request_id: RequestId,
    route_id: ModelRouteId,
    route_revision: ModelRouteRevision,
    provider_id: ProviderId,
    model_id: ModelId,
    working_resource: WorkingResourceRef,
) -> Result<OpenCodePreparedSession, PreparationFailure> {
    prepared.prepare_session(OpenCodeSessionProfileInput::new(
        request_id,
        OpenCodeModelSelection::new(route_id, route_revision, provider_id, model_id),
        working_resource,
    ))
}

pub fn delete_inactive_session(
    prepared: &OpenCodePreparedIntegration,
    request_id: RequestId,
    binding: ProviderSessionManagementBinding,
) -> Result<OpenCodePreparedDelete, PreparationFailure> {
    prepared.prepare_delete_session(OpenCodeSessionManagementInput::new(request_id, binding))
}

pub fn session_catalogue(
    prepared: &OpenCodePreparedIntegration,
    request_id: RequestId,
    catalogue_id: ProviderSessionCatalogueId,
    working_resource: WorkingResourceRef,
    bounds: ProviderSessionCatalogueBounds,
) -> Result<OpenCodePreparedSessionCatalogue, PreparationFailure> {
    prepared.prepare_session_catalogue(OpenCodeSessionCatalogueInput::new(
        request_id,
        catalogue_id,
        working_resource,
        bounds,
    ))
}

pub async fn browse_sessions(
    catalogue: &OpenCodePreparedSessionCatalogue,
    services: HostServices,
) -> Result<ProviderSessionCatalogueOutcome, swallowtail_runtime::ProviderSessionOperationFailure> {
    catalogue.list_sessions(services).await
}

#[allow(
    clippy::too_many_arguments,
    reason = "call-shape example: each argument is an independent consumer input"
)]
pub fn import_selected_session(
    prepared: &OpenCodePreparedIntegration,
    catalogue: &OpenCodePreparedSessionCatalogue,
    candidate: ProviderSessionCandidate,
    request_id: RequestId,
    route_id: ModelRouteId,
    route_revision: ModelRouteRevision,
    provider_id: ProviderId,
    model_id: ModelId,
    working_resource: WorkingResourceRef,
) -> Result<OpenCodePreparedSessionImport, PreparationFailure> {
    prepared.prepare_session_import(
        catalogue,
        candidate,
        OpenCodeSessionProfileInput::new(
            request_id,
            OpenCodeModelSelection::new(route_id, route_revision, provider_id, model_id),
            working_resource,
        ),
    )
}

pub async fn revalidate_import(
    prepared: &OpenCodePreparedSessionImport,
    services: HostServices,
) -> Result<ProviderSessionImportOutcome, swallowtail_runtime::ProviderSessionOperationFailure> {
    prepared.import_session(services).await
}

/// Reads the newest window of the imported session. The route admits no load or
/// resume, so history pages and reconciliation are what the binding reaches.
pub async fn page_imported_history(
    prepared: &OpenCodePreparedIntegration,
    input: OpenCodeSessionHistoryInput,
    services: HostServices,
) -> Result<ProviderSessionHistoryPage, RuntimeFailure> {
    prepared
        .prepare_session_history(input)
        .map_err(|failure| RuntimeFailure::new(failure.diagnostic().safe().clone()))?
        .page_history(services)
        .await
}

/// Binds the history read to the imported session and its model route.
pub fn imported_history_input(
    imported: &ProviderSessionImportOutcome,
    request_id: RequestId,
    history_id: ProviderSessionHistoryId,
    model: OpenCodeModelSelection,
    bounds: ProviderSessionHistoryBounds,
) -> OpenCodeSessionHistoryInput {
    OpenCodeSessionHistoryInput::new(
        request_id,
        history_id,
        model,
        imported.binding().clone(),
        bounds,
    )
}

/// Reconciles an interrupted turn from its retained session and exact inbox reference.
pub async fn reconcile_detached_turn(
    prepared: &OpenCodePreparedIntegration,
    input: OpenCodeSessionReconciliationInput,
    provider_turn: TurnRef,
    services: HostServices,
) -> Result<ProviderSessionReconciliationOutcome, RuntimeFailure> {
    prepared
        .prepare_session_reconciliation(input.with_provider_turn_ref(provider_turn))
        .map_err(|failure| RuntimeFailure::new(failure.diagnostic().safe().clone()))?
        .reconcile(services)
        .await
}

fn main() {}
