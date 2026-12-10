use super::guardian::CleanupGuardian;
use super::startup::{bootstrap_identity, bootstrap_params, identity_matches};
use super::validation::validate_catalogue;
use crate::driver::{deadline_elapsed, run_before_deadline};
use crate::failure::failure;
use crate::sidecar::catalogue::parse_catalogue;
use crate::sidecar::connection::CommandResult;
use crate::sidecar::selection::plan_wire;
use crate::sidecar::wire::PiSdkSidecarCommand;
use serde_json::{Value, json};
use swallowtail_core::{ModelCatalogEntry, PreflightPlan};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, ExecutableRef, HostServices, ModelCatalogDriver,
    ModelCatalogRequest, ProcessRequest, RuntimeFailure, ScopeId,
};

const CATALOGUE_TIMEOUT: &str = "swallowtail.pi.sdk-sidecar.catalogue_timed_out";

impl ModelCatalogDriver for super::PiSdkSidecarDriver {
    fn list_models(
        &self,
        plan: PreflightPlan,
        request: ModelCatalogRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<ModelCatalogEntry>, RuntimeFailure>> {
        Box::pin(async move {
            validate_catalogue(&plan, &services, &self.credential)?;
            if deadline_elapsed(request.deadline(), &services) {
                return Err(failure(
                    "swallowtail.pi.sdk-sidecar.catalogue_deadline_elapsed",
                    "Pi SDK sidecar model catalogue deadline elapsed before startup",
                ));
            }
            self.list_models_with_process(plan, request, services).await
        })
    }
}

impl super::PiSdkSidecarDriver {
    async fn list_models_with_process(
        &self,
        plan: PreflightPlan,
        request: ModelCatalogRequest,
        services: HostServices,
    ) -> Result<Vec<ModelCatalogEntry>, RuntimeFailure> {
        let wire = plan_wire(&plan)?;
        let scope = ScopeId::new(format!(
            "pi-sdk-sidecar:catalogue:{}",
            request.request_id().as_str()
        ))
        .map_err(|_| {
            failure(
                "swallowtail.pi.sdk-sidecar.scope_invalid",
                "Pi SDK sidecar scope was invalid",
            )
        })?;
        let mut guardian = CleanupGuardian::arm(&services, scope)?;
        let result = async {
            guardian
                .acquire_credential(&self.credential, plan.endpoint_audience())
                .await?;
            let process_request = ProcessRequest::new(ExecutableRef::from_instance_target(
                plan.instance_target_ref(),
            ))
            .with_environment([self.environment.clone()]);
            let connection = guardian
                .launch(
                    process_request,
                    wire,
                    request.deadline(),
                    CATALOGUE_TIMEOUT,
                    "Pi SDK sidecar model catalogue timed out during process start",
                )
                .await?;
            let identity = bootstrap_identity(&plan, wire);
            let command = connection.command(
                "catalogue-bootstrap-1".to_owned(),
                PiSdkSidecarCommand::Bootstrap,
                bootstrap_params(json!({"catalogueOnly": true}), wire, &identity),
            );
            let response = run_before_deadline(
                command,
                request.deadline(),
                &services,
                CATALOGUE_TIMEOUT,
                "Pi SDK sidecar model catalogue discovery timed out",
            )
            .await;
            let timed_out = response
                .as_ref()
                .is_err_and(|error| error.diagnostic().code() == CATALOGUE_TIMEOUT);
            guardian.owned.native_close =
                !timed_out && !deadline_elapsed(request.deadline(), &services);
            response.and_then(|response| parse_catalogue_response(&identity, response))
        }
        .await;
        let cleanup = guardian.finish().await;
        match (result, cleanup) {
            (Err(error), cleanup) => Err(super::with_cleanup(error, cleanup)),
            (Ok(models), CleanupOutcome::Clean) => Ok(models),
            (Ok(_), _) => Err(failure(
                "swallowtail.pi.sdk-sidecar.catalogue_cleanup_failed",
                "Pi SDK sidecar model catalogue cleanup failed",
            )),
        }
    }
}

fn parse_catalogue_response(
    identity: &Value,
    response: CommandResult,
) -> Result<Vec<ModelCatalogEntry>, RuntimeFailure> {
    if !response.success {
        return Err(failure(
            "swallowtail.pi.sdk-sidecar.catalogue_rejected",
            "Pi SDK sidecar rejected model catalogue discovery",
        ));
    }
    if !response
        .data
        .as_ref()
        .is_some_and(|data| identity_matches(data, identity) && data.get("sessionRef").is_none())
    {
        return Err(failure(
            "swallowtail.pi.sdk-sidecar.bootstrap_mismatch",
            "Pi SDK sidecar catalogue identity did not match the preflight-bound runtime and wire",
        ));
    }
    parse_catalogue(response.data.as_ref())
}
