use super::AcpDriver;
use crate::{AcpHarness, descriptor::AgentInfo, failure::RouteFailure};
use serde_json::Value;
use swallowtail_core::{
    Capability, CapabilityConstraint, HarnessMode, InterfaceVersionBinding, PreflightPlan,
    ResourceAccess, SessionAccessPolicy,
};
use swallowtail_runtime::{HostServices, OpenSessionRequest, RuntimeFailure};

impl AcpDriver {
    pub(super) fn validate_open(
        &self,
        plan: &PreflightPlan,
        request: &OpenSessionRequest,
        services: &HostServices,
    ) -> Result<(), RuntimeFailure> {
        for (present, code, message) in [
            (
                services.task().is_some(),
                RouteFailure::TaskServiceMissing,
                "ACP requires a scoped task service",
            ),
            (
                services.process().is_some(),
                RouteFailure::ProcessServiceMissing,
                "ACP requires a process service",
            ),
            (
                !self.harness.access.requires_credential_reference
                    || services.credential().is_some(),
                RouteFailure::CredentialServiceMissing,
                "ACP requires a delegated credential service",
            ),
            (
                services.working_resource().is_some(),
                RouteFailure::ResourceServiceMissing,
                "ACP requires a working-resource service",
            ),
        ] {
            if !present {
                return Err(self
                    .harness
                    .failure(code, format!("{} {message}", self.harness.label)));
            }
        }
        swallowtail_runtime::validate_session_plan_agreement(plan, request.plan_agreement())?;
        let resource_access = self.session_resource_access(plan)?;
        if request.access_policy() != &SessionAccessPolicy::ambient_harness(resource_access) {
            return Err(self.harness.failure(
                RouteFailure::AccessPolicyRejected,
                format!(
                    "{} ACP requires exact ambient working-resource access",
                    self.harness.label
                ),
            ));
        }
        if request.working_resource().is_none() {
            return Err(self.harness.unsupported("a resource-free session"));
        }
        if request.deadline().is_some() {
            return Err(self.harness.unsupported("session deadline"));
        }
        if request.options().developer_instructions().is_some()
            || request.options().reasoning_mode().is_some()
            || request.options().tools().len() != 0
        {
            return Err(self
                .harness
                .unsupported("session options other than the first prompt"));
        }
        let requested_mode = request.options().harness_mode();
        let planned_mode = plan
            .requirements()
            .capabilities()
            .find(|requirement| requirement.capability() == Capability::HarnessModeSelection)
            .and_then(|requirement| {
                requirement
                    .constraints()
                    .find_map(|constraint| match constraint {
                        CapabilityConstraint::HarnessMode(mode) => Some(*mode),
                        _ => None,
                    })
            });
        if requested_mode != planned_mode {
            return Err(self.harness.failure(
                RouteFailure::HarnessModeMismatch,
                format!(
                    "{} ACP session harness mode does not match its preflight plan",
                    self.harness.label
                ),
            ));
        }
        if let Some(mode) = requested_mode
            && (!self.harness.supports_plan_mode || mode != HarnessMode::Plan)
        {
            return Err(self.harness.unsupported("harness mode"));
        }
        Ok(())
    }

    pub(super) fn session_resource_access(
        &self,
        plan: &PreflightPlan,
    ) -> Result<ResourceAccess, RuntimeFailure> {
        plan.requirements()
            .session_access_policy()
            .and_then(SessionAccessPolicy::resource_access)
            .ok_or_else(|| {
                self.harness.failure(
                    RouteFailure::ResourceAccessMissing,
                    format!(
                        "{} ACP requires explicit working-resource access",
                        self.harness.label
                    ),
                )
            })
    }
}

impl AcpHarness {
    pub(crate) fn validate_initialize(
        &self,
        response: &Value,
        selected: &InterfaceVersionBinding,
    ) -> Result<(), RuntimeFailure> {
        match self.agent_info {
            AgentInfo::Required {
                name: expected_name,
            } => {
                let Some(info) = response.get("agentInfo") else {
                    return Err(self.malformed());
                };
                if !info.is_object() {
                    return Err(self.malformed());
                }
                let name_matches = info.get("name").and_then(Value::as_str) == Some(expected_name);
                let version_matches = info
                    .get("version")
                    .and_then(Value::as_str)
                    .and_then(|reported| self.release_binding(reported))
                    .as_ref()
                    == Some(selected);
                if !name_matches || !version_matches {
                    return Err(self.failure(
                        RouteFailure::AgentVersionRejected,
                        format!(
                            "{} ACP identity does not match the preflight version",
                            self.label
                        ),
                    ));
                }
            }
            AgentInfo::MatchWhenPresent {
                name: expected_name,
            } => {
                if let Some(info) = response.get("agentInfo") {
                    if !info.is_object() {
                        return Err(self.malformed());
                    }
                    let name = info.get("name");
                    let version = info.get("version");
                    let name_matches =
                        name.is_none() || name.and_then(Value::as_str) == Some(expected_name);
                    let version_matches = version.is_none()
                        || version
                            .and_then(Value::as_str)
                            .and_then(|reported| self.release_binding(reported))
                            .as_ref()
                            == Some(selected);
                    if !name_matches || !version_matches {
                        return Err(self.failure(
                            RouteFailure::AgentVersionRejected,
                            format!(
                                "{} ACP identity does not match the preflight version",
                                self.label
                            ),
                        ));
                    }
                }
            }
            AgentInfo::MatchNameWhenPresent {
                name: expected_name,
            } => {
                if let Some(info) = response.get("agentInfo") {
                    if !info.is_object() {
                        return Err(self.malformed());
                    }
                    if let Some(version) = info.get("version")
                        && !version.is_string()
                    {
                        return Err(self.malformed());
                    }
                    let name = info.get("name");
                    let name_matches =
                        name.is_none() || name.and_then(Value::as_str) == Some(expected_name);
                    if !name_matches {
                        return Err(self.failure(
                            RouteFailure::AgentVersionRejected,
                            format!(
                                "{} ACP identity does not match the preflight version",
                                self.label
                            ),
                        ));
                    }
                }
            }
            AgentInfo::MatchVersionWhenPresent => {
                if let Some(info) = response.get("agentInfo") {
                    if !info.is_object() {
                        return Err(self.malformed());
                    }
                    let version = info.get("version");
                    let version_matches = version.is_none()
                        || version
                            .and_then(Value::as_str)
                            .and_then(|reported| self.release_binding(reported))
                            .as_ref()
                            == Some(selected);
                    if !version_matches {
                        return Err(self.failure(
                            RouteFailure::AgentVersionRejected,
                            format!(
                                "{} ACP identity does not match the preflight version",
                                self.label
                            ),
                        ));
                    }
                }
            }
            AgentInfo::MetaAgentVersion => {
                let metadata = response.get("_meta").ok_or_else(|| self.malformed())?;
                let matches = metadata
                    .get("agentVersion")
                    .and_then(Value::as_str)
                    .and_then(|reported| self.release_binding(reported))
                    .as_ref()
                    == Some(selected);
                if !matches {
                    return Err(self.failure(
                        RouteFailure::AgentVersionRejected,
                        format!(
                            "{} ACP identity does not match the preflight version",
                            self.label
                        ),
                    ));
                }
            }
        }
        if let Some(auth) = self.post_initialize_auth {
            let advertised = response
                .get("authMethods")
                .and_then(Value::as_array)
                .is_some_and(|methods| {
                    methods.iter().any(|method| {
                        method.get("id").and_then(Value::as_str) == Some(auth.method_id)
                    })
                });
            if !advertised {
                return Err(self.failure(
                    RouteFailure::AuthMethodUnavailable,
                    format!(
                        "{} ACP did not advertise its required authentication method",
                        self.label
                    ),
                ));
            }
        }
        if let Some(required_method) = self.required_auth_method {
            let advertised = response
                .get("authMethods")
                .and_then(Value::as_array)
                .is_some_and(|methods| {
                    methods.iter().any(|method| {
                        method.get("id").and_then(Value::as_str) == Some(required_method)
                    })
                });
            if !advertised {
                return Err(self.failure(
                    RouteFailure::ApiKeyUnavailable,
                    format!(
                        "{} did not advertise the configured API-key access method",
                        self.label
                    ),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn parse_new_session(&self, response: &Value) -> Result<String, RuntimeFailure> {
        response
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| self.malformed())
    }
}
