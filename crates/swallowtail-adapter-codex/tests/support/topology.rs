use super::app_server_plan_for;
use swallowtail_adapter_codex::CodexAppServerDriver;
use swallowtail_core::{
    Capability, CapabilityConstraint, CapabilityRequirement, DriverRole, PreflightPlan,
};
use swallowtail_runtime::{
    EnvironmentRef, OpenSessionRequest, RequestId, SchemaDocument, SessionAccessPolicy,
    SessionOptions, SessionPlanAgreement, ToolDeclaration,
};
use swallowtail_testkit::ExecutionTopologyFixture;

pub(crate) fn driver() -> CodexAppServerDriver {
    CodexAppServerDriver::new(
        EnvironmentRef::new("codex-saved-login").expect("environment is valid"),
    )
}

pub(crate) fn plan_for(
    topology: &ExecutionTopologyFixture,
    capabilities: impl IntoIterator<Item = CapabilityRequirement>,
) -> PreflightPlan {
    app_server_plan_for(
        DriverRole::InteractiveSession,
        topology.execution_host_id().clone(),
        topology.configured_instance_id().clone(),
        topology.instance_target().clone(),
        capabilities,
        [],
    )
}

pub(crate) fn request_id(prefix: &str, topology: &ExecutionTopologyFixture) -> RequestId {
    RequestId::new(format!(
        "{prefix}:{}",
        topology.execution_host_id().as_str()
    ))
    .expect("request id is valid")
}

pub(crate) fn open_request(
    prefix: &str,
    topology: &ExecutionTopologyFixture,
) -> OpenSessionRequest {
    OpenSessionRequest::new(
        request_id(prefix, topology),
        topology.working_resource().clone(),
        None,
        SessionPlanAgreement::explicit(
            SessionAccessPolicy::read_only(),
            Some(swallowtail_core::SessionProviderStatePolicy::Prohibited),
            Some(swallowtail_core::HarnessConfigurationPosture::Ambient),
        ),
    )
}

pub(crate) fn tool_capability() -> CapabilityRequirement {
    CapabilityRequirement::new(
        Capability::ToolCalls,
        [
            CapabilityConstraint::ToolMaximumCount(2),
            CapabilityConstraint::ToolMaximumSchemaBytes(1024),
            CapabilityConstraint::tool_schema_dialect("json-schema-2020-12")
                .expect("dialect is valid"),
        ],
    )
}

pub(crate) fn tool_options() -> SessionOptions {
    let tool = ToolDeclaration::new(
        "task_ledger",
        SchemaDocument::inline(br#"{"type":"object"}"#.to_vec(), 1024).expect("schema is bounded"),
        "application/schema+json",
        "json-schema-2020-12",
    )
    .expect("tool declaration is valid");
    SessionOptions::default().with_tools([tool])
}
