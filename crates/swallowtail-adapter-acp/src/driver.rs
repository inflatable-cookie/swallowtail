use crate::{AcpHarness, AcpMcpPlacement, failure::RouteFailure};
use serde_json::json;
use std::sync::{Arc, Mutex};
use swallowtail_acp_client::{
    AcpConnectionHooks, AcpSessionOpenContext, AcpTransport, SessionUpdateDisposition,
    open_acp_session_with_hooks,
};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{
    CredentialRef, HarnessConfigurationPosture, HarnessIsolation, HarnessMode,
    InterfaceVersionBinding, PreflightPlan, ResourceRepresentation,
};
use swallowtail_protocol_acp::{DEFAULT_MAX_BUFFER_BYTES, DEFAULT_MAX_FRAME_BYTES, FramingLimits};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, CredentialLease, DebugObservationKind, EnvironmentRef,
    ExecutableRef, HostServices, InteractiveSessionDriver, InteractiveSessionHandle,
    NegotiatedSessionModelOptions, OpenSessionRequest, ProcessHandle, ProcessRequest,
    ResourceLease, ResumeSessionRequest, RuntimeFailure, ScopeId, validate_session_resource_lease,
};

mod negotiation;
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

    /// Binds an opaque host-owned credential reference for descriptors that require one.
    #[must_use]
    pub fn with_credential_reference(mut self, reference: CredentialRef) -> Self {
        self.credential_reference = Some(reference);
        self
    }

    pub(crate) fn with_optional_credential_reference(
        mut self,
        reference: Option<CredentialRef>,
    ) -> Self {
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
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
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
            let route = self.harness.scope_prefix;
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
                    report_cleanup(
                        &services,
                        route,
                        "session_open.credential_release",
                        &credential_service.release(lease).await,
                    );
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
                    release_credential(&services, route, credential).await;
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
                    release_credential(&services, route, credential).await;
                    return Err(error);
                }
            };
            if let Err(error) = validate_session_resource_lease(
                &scope,
                request.access_policy(),
                request.working_resource().expect("validated resource"),
                &resource,
            ) {
                report_cleanup(
                    &services,
                    route,
                    "session_open.resource_release",
                    &resource_service.release(resource).await,
                );
                release_credential(&services, route, credential).await;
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
                    report_cleanup(
                        &services,
                        route,
                        "session_open.resource_release",
                        &resource_service.release(resource).await,
                    );
                    release_credential(&services, route, credential).await;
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
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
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
        let requested_mode = request.options().harness_mode();
        let plan_guard = (requested_mode == Some(HarnessMode::Plan))
            .then(|| Arc::new(negotiation::PlanModeGuardHooks::new(harness)));
        let hooks: Arc<dyn AcpConnectionHooks> = Arc::new(AcpSessionHooks {
            harness,
            plan_guard: plan_guard.clone(),
        });
        let negotiated_models: Arc<Mutex<Option<NegotiatedSessionModelOptions>>> =
            Arc::new(Mutex::new(None));
        let captured_models = Arc::clone(&negotiated_models);
        let session = open_acp_session_with_hooks(
            transport,
            AcpSessionOpenContext {
                scope,
                request_id: request.request_id().clone(),
                execution_host_id: plan.execution_host_id().clone(),
                resource,
                services: services.clone(),
                config: harness.session_config(),
            },
            hooks,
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
                let new_session_id = connection.allocate_request_id();
                if let Some(guard) = &plan_guard {
                    guard.watch_new_session_response(new_session_id);
                }
                let response = connection
                    .request_with_id(
                        new_session_id,
                        "session/new",
                        json!({"cwd": cwd, "mcpServers": mcp_servers}),
                    )
                    .await?;
                let session_id = harness.parse_new_session(&response)?;
                let models = negotiation::parse_negotiated_model_options(&response)?;
                if let Some(guard) = plan_guard {
                    negotiation::negotiate_plan_mode(
                        harness,
                        &connection,
                        &guard,
                        &session_id,
                        &response,
                    )
                    .await?;
                }
                *captured_models.lock_unpoisoned() = models;
                Ok(session_id)
            },
        )
        .await?;
        let models = negotiated_models.lock_unpoisoned().take();
        Ok(session.with_negotiated_model_options(models))
    }
}

async fn release_credential(
    services: &HostServices,
    route: &'static str,
    credential: Option<CredentialLease>,
) {
    if let (Some(service), Some(lease)) = (services.credential(), credential) {
        report_cleanup(
            services,
            route,
            "session_open.credential_release",
            &service.release(lease).await,
        );
    }
}

/// Reports a release that did not come back clean.
///
/// The open already failed with its own error, which stays the result. A
/// release that then degrades or fails is host-visible cleanup evidence on the
/// diagnostic channel rather than a result nobody reads.
fn report_cleanup(
    services: &HostServices,
    route: &'static str,
    stage: &'static str,
    outcome: &CleanupOutcome,
) {
    if let Some(diagnostic) = outcome.diagnostic() {
        services.emit_failure_debug(
            DebugObservationKind::Cleanup,
            route,
            stage,
            diagnostic.code(),
            diagnostic.message(),
        );
    }
}

struct AcpSessionHooks {
    harness: &'static AcpHarness,
    plan_guard: Option<Arc<negotiation::PlanModeGuardHooks>>,
}

impl AcpConnectionHooks for AcpSessionHooks {
    fn on_response(
        &self,
        id: u64,
        result: &Result<serde_json::Value, swallowtail_protocol_acp::RpcError>,
    ) {
        if let Some(guard) = &self.plan_guard {
            guard.on_response(id, result);
        }
    }

    fn on_session_update(
        &self,
        params: &serde_json::Value,
    ) -> Result<SessionUpdateDisposition, RuntimeFailure> {
        let retry_observed = params
            .get("update")
            .and_then(|update| update.get("_meta"))
            .and_then(serde_json::Value::as_object)
            .is_some_and(|meta| {
                meta.iter()
                    .any(|(key, value)| key.ends_with("/retry") && !value.is_null())
            });
        if retry_observed {
            return Err(self.harness.failure(
                RouteFailure::RecoveryProhibited,
                format!(
                    "{} ACP rejected harness-managed retry under prohibited recovery policy",
                    self.harness.label
                ),
            ));
        }
        if let Some(guard) = &self.plan_guard {
            return guard.on_session_update(params);
        }
        Ok(SessionUpdateDisposition::RouteToActiveTurn)
    }
}

#[cfg(test)]
mod tests {
    use super::{AcpSessionHooks, SessionUpdateDisposition, report_cleanup};
    use crate::{
        CLAUDE_AGENT, CLINE, COPILOT_CLI, DEEPAGENTS, GEMINI_CLI, GOOSE, KIRO, OH_MY_PI, OPENCODE,
    };
    use serde_json::json;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};
    use swallowtail_acp_client::{AcpConnectionHooks, AcpTurnSink, ActiveTurn};
    use swallowtail_runtime::{RuntimeTurnId, TerminalStatus};

    #[test]
    fn a_release_that_did_not_come_clean_reaches_the_observer_as_cleanup_evidence() {
        use swallowtail_core::SafeDiagnostic;
        use swallowtail_runtime::CleanupOutcome;
        use swallowtail_testkit::{RecordedHostCall, RecordingHostServices, RecordingOutcome};

        let recording = RecordingHostServices::new(RecordingOutcome::Succeed);
        let services = recording.services();
        for clean in [CleanupOutcome::Clean, CleanupOutcome::NotApplicable] {
            report_cleanup(
                services,
                "goose-acp",
                "session_open.resource_release",
                &clean,
            );
        }
        assert_eq!(recording.count(RecordedHostCall::DebugObserve), 0);
        for unclean in [
            CleanupOutcome::Degraded(SafeDiagnostic::new("test.degraded", "degraded")),
            CleanupOutcome::Failed(SafeDiagnostic::new("test.failed", "failed")),
        ] {
            report_cleanup(
                services,
                "goose-acp",
                "session_open.resource_release",
                &unclean,
            );
        }
        assert_eq!(recording.count(RecordedHostCall::DebugObserve), 2);
    }

    #[test]
    fn non_text_agent_content_reports_content_unsupported() {
        for harness in [
            &GOOSE,
            &KIRO,
            &CLINE,
            &DEEPAGENTS,
            &COPILOT_CLI,
            &GEMINI_CLI,
            &CLAUDE_AGENT,
            &OPENCODE,
            &OH_MY_PI,
        ] {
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
                format!("{}.content_unsupported", harness.driver_id)
            );
        }
    }

    #[test]
    fn cline_extended_stop_reasons_map_to_provider_failed() {
        for (stop_reason, expected_code) in [
            ("auth_required", "swallowtail.cline.acp.auth_required"),
            ("max_turn_requests", "swallowtail.cline.acp.prompt_stopped"),
            ("refusal", "swallowtail.cline.acp.prompt_stopped"),
        ] {
            let (turn, _events, terminal) = ActiveTurn::new(
                RuntimeTurnId::new("cline-stop-reason").expect("valid turn id"),
                "sess-1".to_owned(),
                CLINE.session_config().turn_config,
            )
            .expect("turn creates");
            turn.finish_prompt(stop_reason);
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            let Poll::Ready(outcome) = pin!(terminal).poll(&mut cx) else {
                panic!("terminal outcome must be ready immediately after finish_prompt");
            };
            match outcome.status() {
                TerminalStatus::ProviderFailed(diag) => {
                    assert_eq!(diag.code(), expected_code, "stop_reason={stop_reason}");
                }
                other => panic!("expected ProviderFailed for {stop_reason}, got {other:?}"),
            }
        }
    }

    #[test]
    fn identity_must_match_when_required_or_returned() {
        let goose = GOOSE.release_binding("1.59.0").expect("version");
        let kiro = KIRO.release_binding("2.21.4").expect("version");
        let cline = CLINE.release_binding("3.0.74").expect("version");
        let deepagents = DEEPAGENTS.release_binding("0.1.34").expect("version");
        let copilot = COPILOT_CLI.release_binding("1.0.80").expect("version");
        let gemini = GEMINI_CLI.release_binding("0.63.0").expect("version");
        let claude = CLAUDE_AGENT.release_binding("0.100.0").expect("version");
        let opencode = OPENCODE.release_binding("2.4.5").expect("version");
        let omp = OH_MY_PI.release_binding("18.3.4").expect("version");
        assert!(GOOSE.validate_initialize(&json!({}), &goose).is_err());
        assert!(KIRO.validate_initialize(&json!({}), &kiro).is_ok());
        assert!(
            CLAUDE_AGENT
                .validate_initialize(&json!({}), &claude)
                .is_err()
        );
        assert!(OPENCODE.validate_initialize(&json!({}), &opencode).is_err());
        assert!(OH_MY_PI.validate_initialize(&json!({}), &omp).is_err());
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
            CLAUDE_AGENT
                .validate_initialize(
                    &json!({"agentInfo": {"name": "@agentclientprotocol/claude-agent-acp", "version": "0.100.0"}}),
                    &claude
                )
                .is_ok()
        );
        assert!(
            OPENCODE
                .validate_initialize(
                    &json!({"agentInfo": {"name": "OpenCode", "version": "2.4.5"}}),
                    &opencode
                )
                .is_ok()
        );
        assert!(
            OH_MY_PI
                .validate_initialize(
                    &json!({"agentInfo": {"name": "oh-my-pi", "version": "18.3.4"}}),
                    &omp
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
        // Cline requires exact agentInfo name + version.
        assert!(CLINE.validate_initialize(&json!({}), &cline).is_err());
        assert!(
            CLINE
                .validate_initialize(
                    &json!({"agentInfo": {"name": "cline", "version": "3.0.74"}}),
                    &cline
                )
                .is_ok()
        );
        assert!(
            CLINE
                .validate_initialize(
                    &json!({"agentInfo": {"name": "cline", "version": "3.0.70"}}),
                    &cline
                )
                .is_err()
        );

        // Deep Agents ignores constructor-default agentInfo.version (0.0.1), checks name.
        assert!(
            DEEPAGENTS
                .validate_initialize(&json!({}), &deepagents)
                .is_ok()
        );
        assert!(
            DEEPAGENTS
                .validate_initialize(
                    &json!({"agentInfo": {"name": "deepagents-acp", "version": "0.0.1"}}),
                    &deepagents
                )
                .is_ok()
        );
        assert!(
            DEEPAGENTS
                .validate_initialize(&json!({"agentInfo": {"name": "other"}}), &deepagents)
                .is_err()
        );
        assert!(
            DEEPAGENTS
                .validate_initialize(
                    &json!({"agentInfo": {"name": "deepagents-acp", "version": 123}}),
                    &deepagents
                )
                .is_err()
        );

        // Copilot CLI checks version when present; absent agentInfo is accepted.
        assert!(
            COPILOT_CLI
                .validate_initialize(&json!({}), &copilot)
                .is_ok()
        );
        assert!(
            COPILOT_CLI
                .validate_initialize(
                    &json!({"agentInfo": {"name": "anything", "version": "1.0.80"}}),
                    &copilot
                )
                .is_ok()
        );
        assert!(
            COPILOT_CLI
                .validate_initialize(&json!({"agentInfo": {"version": "1.0.81"}}), &copilot)
                .is_err()
        );

        // Gemini CLI requires exact agentInfo + gemini-api-key authMethod.
        assert!(
            GEMINI_CLI
                .validate_initialize(
                    &json!({
                        "agentInfo": {"name": "gemini-cli", "version": "0.63.0"},
                        "authMethods": [{"id": "gemini-api-key"}]
                    }),
                    &gemini
                )
                .is_ok()
        );
        let missing_auth = GEMINI_CLI
            .validate_initialize(
                &json!({"agentInfo": {"name": "gemini-cli", "version": "0.63.0"}}),
                &gemini,
            )
            .expect_err("gemini-api-key authMethod must be required");
        assert_eq!(
            missing_auth.diagnostic().code(),
            "swallowtail.gemini.acp.api_key_unavailable"
        );
        assert!(
            OPENCODE
                .validate_initialize(
                    &json!({"agentInfo": {"name": "OpenCode", "version": "1.19.4"}}),
                    &opencode
                )
                .is_err()
        );
    }

    #[test]
    fn retry_metadata_observation_is_rejected_under_prohibited_recovery() {
        let hooks = AcpSessionHooks {
            harness: &OPENCODE,
            plan_guard: None,
        };
        let retry_update = json!({
            "sessionId": "ses_opencode_2_4_5_fixture",
            "update": {
                "sessionUpdate": "session_info_update",
                "_meta": {
                    "opencode/retry": {
                        "attempt": 2,
                        "nextRetryAt": "2026-12-08T08:40:48.200Z",
                        "error": {
                            "type": "provider.internal",
                            "message": "simulated 500",
                            "status": 500
                        }
                    }
                }
            }
        });
        let error = hooks
            .on_session_update(&retry_update)
            .expect_err("retry metadata must fail closed under prohibited recovery");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.opencode.acp.recovery_prohibited"
        );
        assert!(!format!("{error:?}").contains("simulated 500"));

        let clear_update = json!({
            "sessionId": "ses_opencode_2_4_5_fixture",
            "update": {
                "sessionUpdate": "session_info_update",
                "_meta": { "opencode/retry": null }
            }
        });
        assert_eq!(
            hooks
                .on_session_update(&clear_update)
                .expect("null retry clear is not a scheduled retry"),
            SessionUpdateDisposition::RouteToActiveTurn
        );
    }
}
