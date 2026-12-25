use crate::chatgpt_preflight::TrustedChatgptGate;
use crate::process_close::close_budget;
use crate::registered_tools::CodexRegisteredToolBinding;
use crate::rpc::failure;
use crate::selection::{CodexAppServerBehavior, codex_app_server_claim};
use crate::session_access::codex_provider_request_extensions;
use swallowtail_core::{
    AdapterId, AdapterIdentity, AdapterVersion, Capability, CapabilityConstraint, DriverDescriptor,
    DriverRole, ExecutionLayer, HarnessConfigurationPosture, HostServiceKind, IntegrationFamilyId,
    ModelCatalogEntry, OperationShape, PreflightPlan, ResourceAccess, TransportFamilyId,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, Controlled, EnvironmentRef, HostServices, ModelCatalogDriver,
    ModelCatalogRequest, ResolvedSkillBundle, RuntimeFailure, race_controls,
};

/// Low-level driver for Codex app-server sessions and thread operations.
pub struct CodexAppServerDriver {
    environment: EnvironmentRef,
    registered: Option<Box<CodexRegisteredToolBinding>>,
    selected_skill: Option<Box<ResolvedSkillBundle>>,
    trusted_chatgpt_gate: Option<Box<TrustedChatgptGate>>,
    strict_turn_observation: bool,
}

impl CodexAppServerDriver {
    /// Creates an app-server driver using the approved execution environment.
    #[must_use]
    pub const fn new(environment: EnvironmentRef) -> Self {
        Self {
            environment,
            registered: None,
            selected_skill: None,
            trusted_chatgpt_gate: None,
            strict_turn_observation: false,
        }
    }

    /// Enables opt-in strict `0.179.0` turn observation on opened, loaded, and
    /// resumed sessions.
    ///
    /// Absence preserves every previous behavior across all versions. When
    /// enabled, non-`0.179.0` plans fail closed before process start,
    /// `thread/start` and `thread/resume` verify the effective model against
    /// the planned model, active turns bind `model/rerouted`, `item/completed`,
    /// `error`, `turn/completed`, and `account/updated` to the active
    /// conversation without exposing identifiers or releasing substituted or
    /// unconfirmed output, and no fallback retry is performed.
    #[must_use]
    pub const fn with_strict_turn_observation(mut self) -> Self {
        self.strict_turn_observation = true;
        self
    }

    #[cfg(test)]
    pub(crate) fn with_trusted_chatgpt_gate(mut self, gate: TrustedChatgptGate) -> Self {
        self.trusted_chatgpt_gate = Some(Box::new(gate));
        self
    }

    /// Binds one qualified registered selection to new app-server threads.
    ///
    /// Absence preserves every previous behavior. The binding applies to newly
    /// started threads only: the current Codex protocol cannot redeclare
    /// dynamic tools on a resumed or loaded thread, so those routes refuse it.
    #[must_use]
    pub fn with_registered_tools(mut self, binding: CodexRegisteredToolBinding) -> Self {
        self.registered = Some(Box::new(binding));
        self
    }

    /// Binds one resolved selected-skill bundle to new app-server threads.
    ///
    /// Absence preserves every previous behavior. The bundle is delivered as
    /// one distinct labelled input on the `thread/start` parameter surface —
    /// the same surface the route already qualifies for
    /// `developerInstructions` — never merged into instructions or user text,
    /// and never written to the working resource. The current Codex protocol
    /// cannot redeclare the bundle on a resumed or loaded thread, so those
    /// routes refuse it.
    #[must_use]
    pub fn with_selected_skill_bundle(mut self, bundle: ResolvedSkillBundle) -> Self {
        self.selected_skill = Some(Box::new(bundle));
        self
    }
}

#[must_use]
/// Describes Codex's interactive app-server route.
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn codex_app_server_descriptor() -> DriverDescriptor {
    DriverDescriptor::new(
        AdapterIdentity::new(
            AdapterId::new("swallowtail.codex.app-server").expect("static adapter id is valid"),
            AdapterVersion::new(env!("CARGO_PKG_VERSION"))
                .expect("package version is a valid adapter version"),
        ),
        IntegrationFamilyId::new("codex").expect("static family id is valid"),
        TransportFamilyId::new("jsonl-rpc-stdio").expect("static transport id is valid"),
    )
    .with_roles([
        DriverRole::Discovery,
        DriverRole::ModelCatalog,
        DriverRole::InteractiveSession,
        DriverRole::ProviderSessionManagement,
        DriverRole::ProviderSessionCatalogue,
        DriverRole::ProviderSessionImport,
        DriverRole::ProviderSessionReconciliation,
        DriverRole::ProviderSessionHistory,
    ])
    .with_execution_layers([ExecutionLayer::HarnessInteraction])
    .with_operation_shapes([
        OperationShape::InteractiveSession,
        OperationShape::ProviderSessionManagement,
        OperationShape::ProviderSessionCatalogue,
        OperationShape::ProviderSessionImport,
        OperationShape::ProviderSessionReconciliation,
        OperationShape::ProviderSessionHistory,
    ])
    .with_required_host_services(
        DriverRole::ModelCatalog,
        [HostServiceKind::Task, HostServiceKind::Process],
    )
    .with_required_host_services(
        DriverRole::InteractiveSession,
        [HostServiceKind::Task, HostServiceKind::Process],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionManagement,
        [HostServiceKind::Task, HostServiceKind::Process],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionCatalogue,
        [
            HostServiceKind::Task,
            HostServiceKind::Process,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionImport,
        [
            HostServiceKind::Task,
            HostServiceKind::Process,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionReconciliation,
        [
            HostServiceKind::Task,
            HostServiceKind::Process,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::ProviderSessionHistory,
        [
            HostServiceKind::Task,
            HostServiceKind::Process,
            HostServiceKind::WorkingResource,
        ],
    )
    .with_required_host_services(
        DriverRole::Discovery,
        [
            HostServiceKind::Task,
            HostServiceKind::Time,
            HostServiceKind::Process,
        ],
    )
    .with_discovery_actions([swallowtail_core::DiscoveryAction::Probe])
    .with_extension_namespaces(
        codex_provider_request_extensions()
            .into_iter()
            .chain([crate::native_command_approval::namespace()]),
    )
    .with_interface_compatibility(codex_app_server_claim())
}

impl ModelCatalogDriver for CodexAppServerDriver {
    fn list_models(
        &self,
        plan: PreflightPlan,
        request: ModelCatalogRequest,
        services: HostServices,
    ) -> BoxFuture<'_, Result<Vec<ModelCatalogEntry>, RuntimeFailure>> {
        Box::pin(async move {
            let behavior = self.validate_plan(&plan)?;
            let deadline = request
                .deadline()
                .map(|deadline| {
                    services
                        .time()
                        .ok_or_else(|| {
                            failure(
                                "swallowtail.codex.app_server.time_service_missing",
                                "Codex model discovery deadline requires a time service",
                            )
                        })
                        .map(|time| time.wait_until(deadline))
                })
                .transpose()?;
            let scope = scope("catalog", request.request_id());
            let (connection, task) = self
                .start_connection(
                    &plan,
                    behavior,
                    scope,
                    None,
                    &services,
                    InitBound {
                        experimental_api: false,
                        cancellation: None,
                        deadline: request.deadline(),
                        timed_out: (
                            "swallowtail.codex.app_server.catalog_timed_out",
                            "Codex model discovery timed out",
                        ),
                    },
                )
                .await?;
            let result = match race_controls(self.read_catalog(&connection), None, deadline).await {
                Controlled::Completed(result) => result,
                Controlled::Deadline | Controlled::Cancelled => Err(failure(
                    "swallowtail.codex.app_server.catalog_timed_out",
                    "Codex model discovery timed out",
                )),
            };
            let budget = close_budget(&services, request.deadline());
            let cleanup = close_connection(&connection, task, budget).await;
            match (result, cleanup) {
                (Ok(models), CleanupOutcome::Clean) => Ok(models),
                (Err(error), cleanup) => Err(error.with_cleanup(cleanup)),
                (Ok(_), _) => Err(failure(
                    "swallowtail.codex.app_server.catalog_cleanup_failed",
                    "Codex app-server catalog cleanup failed",
                )),
            }
        })
    }
}

mod session_role;

impl CodexAppServerDriver {
    /// Refuses a registered binding on a resumed or loaded provider thread.
    fn refuse_registered_continuation(&self) -> Result<(), RuntimeFailure> {
        if self.registered.is_some() {
            Err(unsupported(
                "registered dynamic tools on resumed or loaded threads",
            ))
        } else {
            Ok(())
        }
    }

    /// Refuses a selected-skill bundle on a resumed or loaded thread.
    fn refuse_selected_skill_continuation(&self) -> Result<(), RuntimeFailure> {
        if self.selected_skill.is_some() {
            Err(unsupported(
                "selected skill bundles on resumed or loaded threads",
            ))
        } else {
            Ok(())
        }
    }
}

fn validate_session_deadline(has_deadline: bool) -> Result<(), RuntimeFailure> {
    if has_deadline {
        Err(unsupported("session deadlines"))
    } else {
        Ok(())
    }
}
fn validate_workspace_behavior(
    behavior: &CodexAppServerBehavior,
    policy: &swallowtail_core::SessionAccessPolicy,
) -> Result<(), RuntimeFailure> {
    if policy.resource_access() == Some(ResourceAccess::ReadWrite)
        && !behavior.supports_workspace_roots()
    {
        Err(unsupported(
            "bounded workspace sessions before Codex 0.131.0",
        ))
    } else {
        Ok(())
    }
}

fn validate_app_server_plan(
    plan: &PreflightPlan,
    behavior: CodexAppServerBehavior,
) -> Result<(), RuntimeFailure> {
    if plan.harness_configuration_posture() != Some(HarnessConfigurationPosture::Ambient) {
        return Err(failure(
            "swallowtail.codex.app_server.preflight_mismatch",
            "Codex app-server requires explicit ambient harness configuration agreement",
        ));
    }
    if !behavior.is_legacy() {
        return Ok(());
    }
    for requirement in plan.requirements().capabilities() {
        if requirement.capability() == Capability::ToolCalls
            || (requirement.capability() == Capability::WorkingResource
                && requirement.constraints().any(|constraint| {
                    constraint == &CapabilityConstraint::ResourceAccess(ResourceAccess::ReadWrite)
                }))
        {
            return Err(unsupported(
                "dynamic tools or bounded workspace roots on legacy Codex app-server",
            ));
        }
    }
    if plan.requirements().extension_namespaces().next().is_some() {
        return Err(unsupported("provider requests on legacy Codex app-server"));
    }
    Ok(())
}

mod continuity;

use continuity::unsupported;
pub(crate) use continuity::{
    INITIALIZE_TIMED_OUT, InitBound, InitControl, MAXIMUM_MODEL_CATALOG_PAGES, cancel_connection,
    close_connection, initialize_control, scope,
};

#[cfg(test)]
#[path = "app_server/continuity_tests.rs"]
mod continuity_tests;
