use crate::{AcpHarness, AcpMcpPlacement, failure::RouteFailure};
use serde_json::json;
use std::sync::Arc;
use swallowtail_acp_client::{AcpSessionOpenContext, AcpTransport, open_acp_session};
use swallowtail_core::{
    CredentialRef, HarnessConfigurationPosture, HarnessIsolation, InterfaceVersionBinding,
    PreflightPlan, ResourceRepresentation,
};
use swallowtail_protocol_acp::{DEFAULT_MAX_BUFFER_BYTES, DEFAULT_MAX_FRAME_BYTES, FramingLimits};
use swallowtail_runtime::{
    BoxFuture, CredentialLease, EnvironmentRef, ExecutableRef, HostServices,
    InteractiveSessionDriver, InteractiveSessionHandle, OpenSessionRequest, ProcessHandle,
    ProcessRequest, ResourceLease, ResumeSessionRequest, RuntimeFailure, ScopeId,
    validate_session_resource_lease,
};

mod validation;

const RECEIVE_FRAMING_LIMITS: FramingLimits =
    FramingLimits::new(DEFAULT_MAX_FRAME_BYTES, DEFAULT_MAX_BUFFER_BYTES);

/// Low-level interactive driver for the selected installed ACP harness.
pub struct AcpDriver {
    pub(crate) harness: &'static AcpHarness,
    isolated_environment: EnvironmentRef,
    credential_reference: Option<CredentialRef>,
    http_mcp: Option<AcpMcpPlacement>,
}

impl AcpDriver {
    /// Binds the isolated launch environment. Credentials stay host-owned.
    #[must_use]
    pub const fn new(harness: &'static AcpHarness, isolated_environment: EnvironmentRef) -> Self {
        Self {
            harness,
            isolated_environment,
            credential_reference: None,
            http_mcp: None,
        }
    }

    pub(crate) fn with_credential_reference(mut self, reference: Option<CredentialRef>) -> Self {
        self.credential_reference = reference;
        self
    }

    /// Admits one route-owned streamable-HTTP MCP declaration onto production `session/new`.
    pub fn with_http_mcp_placement(self, server: AcpMcpPlacement) -> Result<Self, RuntimeFailure> {
        self.harness.encode_http_mcp(&server)?;
        Ok(self.with_prepared_http_mcp(Some(server)))
    }

    pub(crate) fn with_prepared_http_mcp(mut self, server: Option<AcpMcpPlacement>) -> Self {
        self.http_mcp = server;
        self
    }

    fn validate_plan(
        &self,
        plan: &PreflightPlan,
    ) -> Result<InterfaceVersionBinding, RuntimeFailure> {
        if plan.driver_identity().id().as_str() != self.harness.driver_id {
            return Err(self.harness.failure(
                RouteFailure::PlanDriverMismatch,
                "Preflight plan is bound to a different driver",
            ));
        }
        if !self.harness.access.admits_plan(plan)
            || plan.credential_reference() != self.credential_reference.as_ref()
        {
            return Err(self.harness.failure(
                RouteFailure::AccessProfileRejected,
                format!(
                    "{} ACP requires its host-owned {} profile",
                    self.harness.label, self.harness.access.profile_label
                ),
            ));
        }
        if plan.harness_configuration_posture() != Some(HarnessConfigurationPosture::Ambient) {
            return Err(self.harness.failure(RouteFailure::ConfigurationPostureRejected, format!("{} ACP requires explicit ambient configuration inside its selected environment", self.harness.label)));
        }
        if plan.requirements().harness_isolation() != Some(HarnessIsolation::AmbientHost) {
            return Err(self.harness.failure(
                RouteFailure::IsolationRejected,
                format!(
                    "{} ACP requires explicit ambient-host isolation posture",
                    self.harness.label
                ),
            ));
        }
        self.harness.select_plan(plan)
    }
}

impl InteractiveSessionDriver for AcpDriver {
    fn open_session(
        &self,
        plan: PreflightPlan,
        request: OpenSessionRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async move {
            let selected = self.validate_plan(&plan)?;
            services.require_execution_host(plan.execution_host_id())?;
            self.validate_open(&plan, &request, &services)?;
            let scope = ScopeId::new(format!(
                "{}:session:{}",
                self.harness.scope_prefix,
                request.request_id().as_str()
            ))
            .map_err(|_| self.harness.malformed())?;
            let credential = if self.harness.access.requires_credential_reference {
                let credential_service = services
                    .credential()
                    .cloned()
                    .expect("validated credential service");
                let credential_ref = plan
                    .credential_reference()
                    .expect("validated credential reference")
                    .clone();
                let lease = credential_service
                    .acquire(
                        scope.clone(),
                        credential_ref.clone(),
                        plan.endpoint_audience().clone(),
                    )
                    .await?;
                if lease.scope() != &scope
                    || lease.reference() != &credential_ref
                    || lease.audience() != plan.endpoint_audience()
                    || !matches!(lease, CredentialLease::Delegated(_))
                {
                    let _ = credential_service.release(lease).await;
                    return Err(self.harness.failure(
                        RouteFailure::CredentialLeaseRejected,
                        format!(
                            "{} ACP requires a matching delegated credential lease",
                            self.harness.label
                        ),
                    ));
                }
                Some(lease)
            } else {
                None
            };
            let resource_service = services
                .working_resource()
                .cloned()
                .expect("validated working-resource service");
            let resource_access = match self.session_resource_access(&plan) {
                Ok(access) => access,
                Err(error) => {
                    release_credential(&services, credential).await;
                    return Err(error);
                }
            };
            let resource = match resource_service
                .resolve(
                    scope.clone(),
                    request
                        .working_resource()
                        .expect("validated resource")
                        .clone(),
                    resource_access,
                    ResourceRepresentation::Filesystem,
                )
                .await
            {
                Ok(resource) => resource,
                Err(error) => {
                    release_credential(&services, credential).await;
                    return Err(error);
                }
            };
            if let Err(error) = validate_session_resource_lease(
                request.access_policy(),
                request.working_resource().expect("validated resource"),
                &resource,
            ) {
                let _ = resource_service.release(resource).await;
                release_credential(&services, credential).await;
                return Err(error);
            }
            let result = self
                .start_session(&plan, &request, &services, scope, resource, selected)
                .await;
            match result {
                Ok(session) => Ok(Box::new(session.with_credential_lease(credential))
                    as Box<dyn InteractiveSessionHandle>),
                Err(pair) => {
                    let (error, resource) = *pair;
                    let _ = resource_service.release(resource).await;
                    release_credential(&services, credential).await;
                    Err(error)
                }
            }
        })
    }

    fn resume_session(
        &self,
        _plan: PreflightPlan,
        _request: ResumeSessionRequest,
        _services: HostServices,
    ) -> BoxFuture<'_, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>> {
        Box::pin(async { Err(self.harness.unsupported("session resume")) })
    }
}

impl AcpDriver {
    async fn start_session(
        &self,
        plan: &PreflightPlan,
        request: &OpenSessionRequest,
        services: &HostServices,
        scope: ScopeId,
        resource: ResourceLease,
        selected: InterfaceVersionBinding,
    ) -> Result<swallowtail_acp_client::AcpSessionHandle, Box<(RuntimeFailure, ResourceLease)>>
    {
        let cwd = resource
            .filesystem()
            .expect("validated filesystem lease")
            .as_driver_value()
            .to_owned();
        let process_service = services
            .process()
            .cloned()
            .expect("validated process service");
        let process_request = ProcessRequest::new(ExecutableRef::from_instance_target(
            plan.instance_target_ref(),
        ))
        .with_arguments(
            self.harness
                .arguments
                .iter()
                .map(|argument| (*argument).to_owned()),
        )
        .with_environment([self.isolated_environment.clone()])
        .with_working_resource(
            request
                .working_resource()
                .expect("validated resource")
                .clone(),
        );
        let process: Arc<dyn ProcessHandle> =
            match process_service.start(scope.clone(), process_request).await {
                Ok(process) => Arc::from(process),
                Err(error) => return Err(Box::new((error, resource))),
            };
        let transport = AcpTransport::stdio(process, RECEIVE_FRAMING_LIMITS);
        let harness = self.harness;
        let http_mcp = self.http_mcp.clone();
        open_acp_session(
            transport,
            AcpSessionOpenContext {
                scope,
                request_id: request.request_id().clone(),
                execution_host_id: plan.execution_host_id().clone(),
                resource,
                services: services.clone(),
                config: harness.session_config(),
            },
            move |connection| async move {
                let initialize = connection.initialize().await?;
                harness.validate_initialize(&initialize, &selected)?;
                if let Some(auth) = harness.post_initialize_auth {
                    let params = if auth.headless_meta {
                        json!({"methodId": auth.method_id, "_meta": {"headless": true}})
                    } else {
                        json!({"methodId": auth.method_id})
                    };
                    let _ = connection.request("authenticate", params).await?;
                }
                let mcp_servers = harness.production_mcp_servers(http_mcp.as_ref())?;
                connection
                    .request(
                        "session/new",
                        json!({"cwd": cwd, "mcpServers": mcp_servers}),
                    )
                    .await
                    .and_then(|response| harness.parse_new_session(&response))
            },
        )
        .await
    }
}

async fn release_credential(services: &HostServices, credential: Option<CredentialLease>) {
    if let (Some(service), Some(lease)) = (services.credential(), credential) {
        let _ = service.release(lease).await;
    }
}

#[cfg(test)]
mod tests {
    use crate::{GOOSE, KIRO};
    use serde_json::json;
    use swallowtail_acp_client::{AcpTurnSink, ActiveTurn};
    use swallowtail_runtime::RuntimeTurnId;

    #[test]
    fn non_text_agent_content_reports_content_unsupported() {
        for harness in [&GOOSE, &KIRO] {
            let (turn, _events, _terminal) = ActiveTurn::new(
                RuntimeTurnId::new("acp-non-text").expect("valid turn id"),
                "sess-1".to_owned(),
                harness.session_config().turn_config,
            )
            .expect("turn creates");
            let err = turn
                .handle_update(&json!({
                    "sessionId": "sess-1",
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": {"type": "image", "mimeType": "image/png", "data": "AAAA"}
                    }
                }))
                .expect_err("non-text content must fail");
            assert_eq!(
                err.diagnostic().code(),
                format!("swallowtail.{}.content_unsupported", harness.route_id())
            );
        }
    }

    #[test]
    fn identity_must_match_when_required_or_returned() {
        let goose = GOOSE.release_binding("1.59.0").expect("version");
        let kiro = KIRO.release_binding("2.21.4").expect("version");
        assert!(GOOSE.validate_initialize(&json!({}), &goose).is_err());
        assert!(KIRO.validate_initialize(&json!({}), &kiro).is_ok());
        assert!(
            GOOSE
                .validate_initialize(&json!({"agentInfo": {"name": "goose"}}), &goose)
                .is_err()
        );
        assert!(
            KIRO.validate_initialize(&json!({"agentInfo": {"name": "kiro-cli"}}), &kiro)
                .is_ok()
        );
        assert!(
            GOOSE
                .validate_initialize(
                    &json!({"agentInfo": {"name": "goose", "version": "1.59.0"}}),
                    &goose
                )
                .is_ok()
        );
        assert!(
            KIRO.validate_initialize(&json!({"agentInfo": null}), &kiro)
                .is_err()
        );
        assert!(
            KIRO.validate_initialize(&json!({"agentInfo": {"name": "goose"}}), &kiro)
                .is_err()
        );
    }
}
