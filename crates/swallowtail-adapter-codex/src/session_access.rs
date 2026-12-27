use serde_json::Value;
use std::sync::Arc;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityRequirement, ExtensionNamespace, HarnessIsolation,
    PreflightPlan, ProviderApprovalPolicy, ProviderRequestHandling, ProviderRequestPolicy,
    ResourceAccess, ResourceRepresentation, SessionAccessPolicy,
};
use swallowtail_runtime::{
    CleanupOutcome, HostServices, ResourceLease, RuntimeFailure, ScopeId, WorkingResourceRef,
    WorkingResourceService, validate_session_access_plan, validate_session_resource_lease,
};

const APPROVAL_EXTENSION: &str = "codex.app-server/provider-request/approval-v1";
const USER_INPUT_EXTENSION: &str = "codex.app-server/provider-request/user-input-v1";

#[must_use]
/// Returns the extension namespace for Codex approval observations.
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn codex_approval_request_extension() -> ExtensionNamespace {
    ExtensionNamespace::new(APPROVAL_EXTENSION).expect("static extension namespace is valid")
}

#[must_use]
/// Returns the extension namespace for Codex typed user-input callbacks.
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn codex_user_input_request_extension() -> ExtensionNamespace {
    ExtensionNamespace::new(USER_INPUT_EXTENSION).expect("static extension namespace is valid")
}

#[must_use]
/// Returns the extension namespace for Codex initial local native command
/// approval callbacks.
///
/// This covers initial local command decisions only, not general per-command
/// prompting or privilege escalation. It is intentionally excluded from
/// [`codex_provider_request_extensions`] and
/// [`codex_bounded_workspace_access_policy`].
pub fn codex_native_command_approval_extension() -> ExtensionNamespace {
    crate::native_command_approval::namespace()
}

#[must_use]
/// Returns the namespaces for Codex approval observation and typed user input.
pub fn codex_provider_request_extensions() -> [ExtensionNamespace; 2] {
    [
        codex_approval_request_extension(),
        codex_user_input_request_extension(),
    ]
}

pub(crate) fn trusted_project_policy(approval: ProviderApprovalPolicy) -> SessionAccessPolicy {
    match approval {
        ProviderApprovalPolicy::Never => {
            SessionAccessPolicy::ambient_harness(ResourceAccess::ReadWrite)
        }
        ProviderApprovalPolicy::ConsumerMediated => {
            SessionAccessPolicy::ambient_harness_with_consumer_mediated_requests(
                ResourceAccess::ReadWrite,
                [crate::native_command_approval::namespace()],
            )
        }
    }
}

pub(crate) fn is_writable_trusted_project(policy: &SessionAccessPolicy) -> bool {
    policy.harness_isolation() == Some(HarnessIsolation::AmbientHost)
        && policy.resource_access() == Some(ResourceAccess::ReadWrite)
}

pub(crate) fn read_only_trusted_project_policy() -> SessionAccessPolicy {
    SessionAccessPolicy::ambient_harness(ResourceAccess::Read)
}

pub(crate) fn provider_request_namespace(method: &str) -> Option<ExtensionNamespace> {
    match method {
        "item/commandExecution/requestApproval"
        | "item/fileChange/requestApproval"
        | "item/permissions/requestApproval" => Some(codex_approval_request_extension()),
        "item/tool/requestUserInput" => Some(codex_user_input_request_extension()),
        _ => None,
    }
}

#[must_use]
/// Returns the ambient-harness policy for a bounded writable workspace.
pub fn codex_bounded_workspace_access_policy() -> SessionAccessPolicy {
    SessionAccessPolicy::bounded_workspace(codex_provider_request_extensions())
}

#[must_use]
/// Returns the capability requirement for bounded workspace access.
pub fn codex_bounded_workspace_capability() -> CapabilityRequirement {
    CapabilityRequirement::new(
        Capability::WorkingResource,
        [
            CapabilityConstraint::ResourceAccess(ResourceAccess::ReadWrite),
            CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
        ],
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeAuthMode {
    Unauthenticated,
    OrdinarySignedIn,
}

impl NativeAuthMode {
    pub(crate) fn admits_trusted_project(self, policy: &SessionAccessPolicy) -> bool {
        is_writable_trusted_project(policy)
            || (self == Self::OrdinarySignedIn && *policy == read_only_trusted_project_policy())
    }
}

pub(crate) struct CodexSessionAccess {
    working_resource: WorkingResourceRef,
    leased_root: Option<String>,
    provider_requests: ProviderRequestPolicy,
    policy: SessionAccessPolicy,
    resource_service: Option<Arc<dyn WorkingResourceService>>,
    lease: Option<ResourceLease>,
}

impl CodexSessionAccess {
    pub(crate) async fn prepare(
        plan: &PreflightPlan,
        policy: &SessionAccessPolicy,
        working_resource: &WorkingResourceRef,
        scope: ScopeId,
        services: &HostServices,
    ) -> Result<Self, RuntimeFailure> {
        Self::prepare_with_native_auth(
            plan,
            policy,
            working_resource,
            scope,
            services,
            NativeAuthMode::Unauthenticated,
        )
        .await
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(crate) async fn prepare_with_native_auth(
        plan: &PreflightPlan,
        policy: &SessionAccessPolicy,
        working_resource: &WorkingResourceRef,
        scope: ScopeId,
        services: &HostServices,
        native_auth: NativeAuthMode,
    ) -> Result<Self, RuntimeFailure> {
        validate_session_access_plan(plan, policy)?;
        let trusted = native_auth.admits_trusted_project(policy);
        let read_only_trusted = trusted && policy.resource_access() == Some(ResourceAccess::Read);
        if trusted {
            crate::turn_state::validate_exact_turn_observation_version(plan)?;
            match native_auth {
                NativeAuthMode::Unauthenticated => {
                    if plan.credential_mechanism()
                        != &swallowtail_core::CredentialMechanism::LocalUnauthenticated
                    {
                        return Err(unsupported("authenticated trusted project access"));
                    }
                }
                NativeAuthMode::OrdinarySignedIn => {
                    if plan.credential_mechanism()
                        != &swallowtail_core::CredentialMechanism::InteractiveOauth
                    {
                        return Err(unsupported("non-ChatGPT signed-in trusted project access"));
                    }
                }
            }
            let expected = if read_only_trusted {
                read_only_trusted_project_policy()
            } else {
                trusted_project_policy(policy.approval_policy())
            };
            if *policy != expected {
                return Err(unsupported("native trusted project policy"));
            }
        } else {
            if native_auth == NativeAuthMode::OrdinarySignedIn {
                return Err(unsupported("non-trusted signed-in native session"));
            }
            if policy.approval_policy() != ProviderApprovalPolicy::Never {
                return Err(unsupported("provider approval policy"));
            }
            if policy.external_network() != swallowtail_core::ExternalNetworkPolicy::Denied
                || policy.external_search() != swallowtail_core::ExternalSearchPolicy::Disabled
            {
                return Err(unsupported("provider network or external search"));
            }
            validate_provider_requests(policy.provider_requests())?;
        }

        if policy.resource_access() == Some(ResourceAccess::Read) && !trusted {
            return Ok(Self {
                working_resource: working_resource.clone(),
                leased_root: None,
                provider_requests: policy.provider_requests().clone(),
                policy: policy.clone(),
                resource_service: None,
                lease: None,
            });
        }

        let Some(resource_access) = policy.resource_access() else {
            return Err(failure(
                "swallowtail.session_access.resource_unexpected",
                "Resource-free session policy cannot validate a working-resource lease",
            ));
        };
        services.require_execution_host(plan.execution_host_id())?;
        let service = services.working_resource().cloned().ok_or_else(|| {
            failure(
                "swallowtail.codex.app_server.working_resource_service_missing",
                "Codex session requires a preflight-bound working-resource service",
            )
        })?;
        let lease = service
            .resolve(
                scope.clone(),
                working_resource.clone(),
                resource_access,
                ResourceRepresentation::Filesystem,
            )
            .await?;
        if let Err(error) =
            validate_session_resource_lease(&scope, policy, working_resource, &lease)
        {
            return Err(error.with_cleanup(service.release(lease).await));
        }
        let leased_root = lease
            .filesystem()
            .expect("validated filesystem lease exposes a root")
            .as_driver_value()
            .to_owned();
        if trusted && !canonical_checkout(&leased_root) {
            return Err(unsupported("noncanonical trusted checkout")
                .with_cleanup(service.release(lease).await));
        }
        Ok(Self {
            working_resource: lease.reference().clone(),
            leased_root: Some(leased_root),
            provider_requests: policy.provider_requests().clone(),
            policy: policy.clone(),
            resource_service: Some(service),
            lease: Some(lease),
        })
    }

    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    pub(crate) fn apply_thread(&self, params: &mut Value) {
        let object = params
            .as_object_mut()
            .expect("static thread parameters are an object");
        object.insert("approvalPolicy".to_owned(), self.approval_policy_wire());
        if self.trusted_root().is_some() {
            object.insert("approvalsReviewer".to_owned(), serde_json::json!("user"));
            let config = if self.is_read_only_trusted_project() {
                serde_json::json!({"web_search": "disabled"})
            } else {
                serde_json::json!({
                    "web_search": "disabled",
                    "sandbox_workspace_write": {
                        "writable_roots": [],
                        "network_access": false,
                        "exclude_slash_tmp": true,
                        "exclude_tmpdir_env_var": true
                    }
                })
            };
            object.insert("config".to_owned(), config);
        }
        let sandbox = if self.policy.resource_access() == Some(ResourceAccess::ReadWrite) {
            "workspace-write"
        } else {
            "read-only"
        };
        object.insert("sandbox".to_owned(), Value::String(sandbox.to_owned()));
        if let Some(root) = &self.leased_root {
            object.insert("cwd".to_owned(), Value::String(root.clone()));
            object.insert(
                "runtimeWorkspaceRoots".to_owned(),
                serde_json::json!([root]),
            );
        }
    }

    fn approval_policy_wire(&self) -> Value {
        if self.policy.approval_policy() == ProviderApprovalPolicy::ConsumerMediated {
            serde_json::json!({"granular": {
                "sandbox_approval": false,
                "rules": false,
                "skill_approval": false,
                "request_permissions": false,
                "mcp_elicitations": false
            }})
        } else {
            serde_json::json!("never")
        }
    }

    pub(crate) fn trusted_root(&self) -> Option<&str> {
        self.leased_root
            .as_deref()
            .filter(|_| self.policy.harness_isolation() == Some(HarnessIsolation::AmbientHost))
    }

    pub(crate) fn is_read_only_trusted_project(&self) -> bool {
        self.trusted_root().is_some() && self.policy.resource_access() == Some(ResourceAccess::Read)
    }

    pub(crate) fn trusted_local_environments(&self) -> Option<Value> {
        self.trusted_root().map(|root| {
            serde_json::json!([{
                "environmentId": "local",
                "cwd": root,
                "runtimeWorkspaceRoots": [root]
            }])
        })
    }

    pub(crate) fn signed_in_verification_root(&self) -> Result<&str, RuntimeFailure> {
        let root = self
            .trusted_root()
            .ok_or_else(|| unsupported("non-trusted signed-in native session"))?;
        if self.is_read_only_trusted_project() && !canonical_checkout(root) {
            return Err(unsupported("noncanonical trusted checkout"));
        }
        Ok(root)
    }

    pub(crate) async fn verify_retained_checkout(
        &self,
        connection: &crate::rpc::RpcConnection,
        thread_id: &str,
    ) -> Result<(), RuntimeFailure> {
        let Some(root) = self.trusted_root() else {
            return Ok(());
        };
        let response = connection
            .request(
                "thread/read",
                serde_json::json!({
                    "threadId": thread_id, "includeTurns": false
                }),
            )
            .await?;
        if response["thread"]["id"] == thread_id && response["thread"]["cwd"] == root {
            Ok(())
        } else {
            Err(failure(
                "swallowtail.codex.app_server.trusted_project_retained_root_mismatch",
                "Retained Codex thread does not match the leased trusted checkout",
            ))
        }
    }

    pub(crate) fn verify_thread(&self, response: &Value) -> Result<(), RuntimeFailure> {
        let Some(root) = self.trusted_root() else {
            return Ok(());
        };
        let sandbox = &response["sandbox"];
        let sandbox_matches = if self.is_read_only_trusted_project() {
            let profile = &response["activePermissionProfile"];
            // The schema defaults an omitted networkAccess to false.
            (sandbox == &serde_json::json!({"type": "readOnly"})
                || Some(sandbox) == self.turn_sandbox_policy().as_ref())
                && (profile.is_null()
                    || *profile == serde_json::json!({"id": ":read-only"})
                    || *profile == serde_json::json!({"id": ":read-only", "extends": null}))
                && response["thread"]["cwd"] == root
                && (response["thread"]["environments"].is_null()
                    || Some(&response["thread"]["environments"])
                        == self.trusted_local_environments().as_ref())
        } else {
            let mut expected = self.turn_sandbox_policy().unwrap_or_default();
            // The pinned legacy projection omits cwd from its additional writable roots.
            if sandbox["writableRoots"] == serde_json::json!([]) {
                expected["writableRoots"] = serde_json::json!([]);
            }
            *sandbox == expected
        };
        if response["cwd"] == root
            && response["runtimeWorkspaceRoots"] == serde_json::json!([root])
            && response["approvalPolicy"] == self.approval_policy_wire()
            && response["approvalsReviewer"] == "user"
            && sandbox_matches
        {
            Ok(())
        } else {
            Err(failure(
                "swallowtail.codex.app_server.trusted_project_policy_drift",
                "Codex thread did not echo its trusted project root and native policy",
            ))
        }
    }

    pub(crate) fn turn_sandbox_policy(&self) -> Option<Value> {
        if self.is_read_only_trusted_project() {
            return Some(serde_json::json!({"type": "readOnly", "networkAccess": false}));
        }
        self.leased_root.as_ref().map(|root| {
            serde_json::json!({
                "type": "workspaceWrite",
                "writableRoots": [root],
                "networkAccess": false,
                "excludeSlashTmp": true,
                "excludeTmpdirEnvVar": true
            })
        })
    }

    pub(crate) fn requires_experimental_api(&self) -> bool {
        self.leased_root.is_some()
            || self
                .provider_requests
                .handling_for(&codex_user_input_request_extension())
                != ProviderRequestHandling::Reject
    }

    /// The leased checkout of an attached trusted project.
    #[cfg(unix)]
    pub(crate) fn trusted_checkout(&self) -> Option<(&ResourceLease, &str)> {
        Some((self.lease.as_ref()?, self.trusted_root()?))
    }

    pub(crate) const fn working_resource(&self) -> &WorkingResourceRef {
        &self.working_resource
    }

    pub(crate) const fn policy(&self) -> &SessionAccessPolicy {
        &self.policy
    }

    pub(crate) fn provider_requests(&self) -> ProviderRequestPolicy {
        self.provider_requests.clone()
    }

    pub(crate) async fn release(mut self) -> CleanupOutcome {
        match (self.resource_service.take(), self.lease.take()) {
            (Some(service), Some(lease)) => service.release(lease).await,
            _ => CleanupOutcome::NotApplicable,
        }
    }
}

fn canonical_checkout(value: &str) -> bool {
    let root = std::path::Path::new(value);
    root.canonicalize()
        .is_ok_and(|canonical| canonical.as_os_str() == root.as_os_str() && canonical.is_dir())
}

fn validate_provider_requests(policy: &ProviderRequestPolicy) -> Result<(), RuntimeFailure> {
    let supported = codex_provider_request_extensions();
    for namespace in policy
        .observed_extensions()
        .chain(policy.exchanged_extensions())
    {
        if !supported.iter().any(|value| value == namespace) {
            return Err(unsupported("provider request extension"));
        }
    }
    Ok(())
}

fn unsupported(feature: &str) -> RuntimeFailure {
    failure(
        "swallowtail.codex.app_server.session_access_unsupported",
        format!("Codex app-server does not support the requested {feature}"),
    )
}

fn failure(code: &'static str, message: impl Into<String>) -> RuntimeFailure {
    RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(code, message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preflight_fixture::app_server_plan_for_policy;
    use futures_executor::block_on;
    use swallowtail_core::{
        ConfiguredInstanceId, DriverRole, ExecutionHostId, HostServiceKind, InstanceTargetRef,
    };
    use swallowtail_testkit::{RecordingHostServices, RecordingOutcome};

    #[test]
    fn a_resource_free_policy_is_refused_without_asking_the_host_for_a_lease() {
        block_on(async {
            let plan = app_server_plan_for_policy(
                DriverRole::InteractiveSession,
                ExecutionHostId::new("host.local").expect("host id"),
                ConfiguredInstanceId::new("codex.app-server.local").expect("instance id"),
                InstanceTargetRef::new("codex-app-server-executable").expect("target"),
                Some(crate::preflight_fixture::CODEX_APP_SERVER_TEST_QUALIFIED_VERSION),
                Some(crate::preflight_fixture::CODEX_APP_SERVER_TEST_QUALIFIED_VERSION),
                [],
                [HostServiceKind::WorkingResource],
                SessionAccessPolicy::resource_free(),
                [],
                true,
            );
            let recording = RecordingHostServices::for_host(
                plan.execution_host_id().clone(),
                RecordingOutcome::Succeed,
            );
            let resource = WorkingResourceRef::new("workspace.main").expect("resource ref");
            let error = CodexSessionAccess::prepare(
                &plan,
                &SessionAccessPolicy::resource_free(),
                &resource,
                ScopeId::new("codex-resource-free").expect("scope"),
                recording.services(),
            )
            .await
            .err()
            .expect("a resource-free policy has no working resource to lease");
            assert_eq!(
                error.diagnostic().code(),
                "swallowtail.session_access.resource_unexpected"
            );
            assert!(
                recording.calls().is_empty(),
                "no lease was resolved or released: {:?}",
                recording.calls()
            );
        });
    }
}
