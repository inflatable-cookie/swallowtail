use crate::access::{Access, AccessFailure, missing};
use crate::{EndpointDescriptor, failure};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::future::poll_fn;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use swallowtail_core::{
    ModelCatalogEntry, ModelCatalogObservations, ModelId, ModelMetadata, PreflightPlan,
};
use swallowtail_runtime::{HostServices, ModelCatalogRequest, RuntimeFailure, ScopeId};
use swallowtail_transport_http::{HttpRequest, HttpResponse, HttpTransport, Method};

const MODEL_LIMIT: usize = 4096;

#[derive(Deserialize)]
struct ModelList {
    object: String,
    data: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

pub(crate) async fn list(
    endpoint: &EndpointDescriptor,
    transport_base: &str,
    plan: &PreflightPlan,
    request: &ModelCatalogRequest,
    services: &HostServices,
) -> Result<Vec<ModelCatalogEntry>, RuntimeFailure> {
    services.require_execution_host(plan.execution_host_id())?;
    let time = services.time().ok_or_else(|| missing("time"))?;
    if services.blocking_work().is_none() {
        return Err(missing("blocking-work"));
    }
    let scope = ScopeId::new(format!(
        "openai-compatible:catalogue:{}",
        request.request_id().as_str()
    ))
    .map_err(|_| {
        failure(
            "swallowtail.openai_compatible.scope_invalid",
            "The model catalogue scope was invalid",
        )
    })?;
    if request
        .deadline()
        .is_some_and(|deadline| time.now() >= deadline.instant())
    {
        return Err(timed_out());
    }
    let access = Access::acquire(
        endpoint,
        transport_base,
        plan,
        &scope,
        services,
        request.deadline(),
        None,
    )
    .await
    .map_err(|failure| {
        let (error, cleanup) = match failure {
            AccessFailure::Host(error, cleanup) => (error, cleanup),
            AccessFailure::Stopped(_, cleanup) => (timed_out(), cleanup),
        };
        cleanup
            .diagnostic()
            .map_or(error, |diagnostic| RuntimeFailure::new(diagnostic.clone()))
    })?;
    let result = async {
        let request_http = access.request(HttpRequest::new(Method::Get, "models"))?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let transport = HttpTransport::new();
        let mut work = std::pin::pin!(transport.execute(
            scope,
            access.base_url(),
            request_http,
            services,
            Arc::clone(&cancelled),
        ));
        let response = if let Some(deadline) = request.deadline() {
            if time.now() >= deadline.instant() {
                return Err(timed_out());
            }
            let mut timer = time.wait_until(deadline);
            let response = poll_fn(|context| {
                if !cancelled.load(Ordering::SeqCst) && timer.as_mut().poll(context).is_ready() {
                    cancelled.store(true, Ordering::SeqCst);
                }
                work.as_mut().poll(context)
            })
            .await;
            if cancelled.load(Ordering::SeqCst) {
                return Err(timed_out());
            }
            response
        } else {
            work.await
        }
        .map_err(|_| {
            failure(
                "swallowtail.openai_compatible.catalogue_transport_failed",
                "The model catalogue exchange failed",
            )
        })?;
        decode(response, plan)
    }
    .await;
    let cleanup = access.release().await;
    if let Some(diagnostic) = cleanup.diagnostic() {
        return Err(RuntimeFailure::new(diagnostic.clone()));
    }
    result
}

fn timed_out() -> RuntimeFailure {
    failure(
        "swallowtail.openai_compatible.catalogue_timed_out",
        "The model catalogue deadline elapsed",
    )
}

fn decode(
    response: HttpResponse,
    plan: &PreflightPlan,
) -> Result<Vec<ModelCatalogEntry>, RuntimeFailure> {
    if !(200..300).contains(&response.status) {
        return Err(failure(
            "swallowtail.openai_compatible.catalogue_http_status",
            "The endpoint rejected the model catalogue request",
        ));
    }
    let list: ModelList = serde_json::from_slice(&response.body).map_err(|_| malformed())?;
    if list.object != "list" || list.data.len() > MODEL_LIMIT {
        return Err(malformed());
    }
    let observations = ModelCatalogObservations::new(plan.integration_family().clone());
    let mut seen = BTreeSet::new();
    list.data
        .into_iter()
        .map(|model| {
            if model.id.len() > 1024 {
                return Err(malformed());
            }
            let id = ModelId::new(model.id).map_err(|_| malformed())?;
            if !seen.insert(id.clone()) {
                return Err(malformed());
            }
            Ok(ModelCatalogEntry::new(
                id,
                ModelMetadata::default().with_catalog_observations(observations.clone()),
            ))
        })
        .collect()
}

fn malformed() -> RuntimeFailure {
    failure(
        "swallowtail.openai_compatible.catalogue_rejected",
        "The endpoint returned an invalid bounded model catalogue",
    )
}
