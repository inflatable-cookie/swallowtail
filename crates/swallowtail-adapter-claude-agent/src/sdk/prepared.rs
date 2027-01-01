//! Prepared-session facade for the Claude Agent SDK sidecar route.
//!
//! The prepared session binds the five exact interface-version points, the
//! host-approved launch recipe target, the delegated subscription credential
//! reference, the exact model route, and the read-only ambient resource
//! posture. Preparation always creates a fresh route binding; the resulting
//! prepared session can separately attach an explicitly supplied resume
//! binding, but never turns listing metadata into authority.

mod activity_profile;
mod build;

use super::driver::{ClaudeAgentSdkDriver, ClaudeAgentSdkSessionHandle};
use super::mcp::{ClaudeAgentSdkMcpBinding, ClaudeAgentSdkMcpServer};
use super::open_receipt::ClaudeAgentSdkOpenRejection;
use super::profile::ClaudeAgentSdkSessionProfile;
use super::registered_tool::{
    ClaudeAgentSdkRegisteredOnlyBinding, ClaudeAgentSdkRegisteredToolBinding,
};
use super::selected_skill::ClaudeAgentSdkSelectedSkillBinding;
use super::selection::ClaudeAgentSdkPackageNativePair;
use swallowtail_core::{
    AccessProfileId, CapabilityConstraint, ConfigFieldId, ConfiguredInstanceId, CredentialFieldId,
    CredentialRef, Diagnostic, ExecutionHostId, InstanceRevision, InstanceTargetRef, ModelId,
    ModelRouteId, ModelRouteRevision, PreflightPlan,
};
use swallowtail_runtime::{
    BoxFuture, Deadline, EnvironmentRef, HostServices, InteractiveSessionHandle,
    OpenSessionRequest, PreparationFailure, PreparationStage, PreparedOperationEvidence,
    RegisteredToolCourierService, RegisteredToolPreparation, RequestId, ResumeSessionRequest,
    RuntimeFailure, SessionOptions, SessionResumeBinding, WorkingResourceRef,
};

/// Explicit inputs for preparing one fresh Claude Agent SDK sidecar session.
///
/// `deadline` is caller-supplied and mandatory: it bounds open and every
/// startup await against the host clock. Close carries no caller deadline on
/// the shared session seam, and monotonic tick units are host-defined, so this
/// route does not derive a close bound from it.
pub struct ClaudeAgentSdkSessionPreparation {
    pub(crate) instance_id: ConfiguredInstanceId,
    pub(crate) instance_revision: InstanceRevision,
    pub(crate) execution_host_id: ExecutionHostId,
    pub(crate) target: InstanceTargetRef,
    pub(crate) environment: EnvironmentRef,
    pub(crate) credential: CredentialRef,
    pub(crate) access_profile_id: AccessProfileId,
    pub(crate) route_id: ModelRouteId,
    pub(crate) route_revision: ModelRouteRevision,
    pub(crate) model: ModelId,
    pub(crate) working_resource: WorkingResourceRef,
    pub(crate) request_id: RequestId,
    pub(crate) deadline: Deadline,
    pub(crate) profile: ClaudeAgentSdkSessionProfile,
    pub(crate) mcp_servers: Vec<ClaudeAgentSdkMcpServer>,
    pub(crate) registered_tools: Option<ClaudeAgentSdkRegisteredToolBinding>,
    pub(crate) selected_skill: Option<swallowtail_runtime::ResolvedSkillBundle>,
    pub(crate) package_native_pair: ClaudeAgentSdkPackageNativePair,
    activity_constraints: Vec<CapabilityConstraint>,
}

impl ClaudeAgentSdkSessionPreparation {
    /// Creates a session preparation from explicit application-approved
    /// identity, launch, access, model, and resource inputs.
    #[must_use]
    #[allow(
        clippy::too_many_arguments,
        reason = "public record constructor: every argument is its own newtype, so a misordered call fails to compile"
    )]
    pub const fn new(
        instance_id: ConfiguredInstanceId,
        instance_revision: InstanceRevision,
        execution_host_id: ExecutionHostId,
        target: InstanceTargetRef,
        environment: EnvironmentRef,
        credential: CredentialRef,
        access_profile_id: AccessProfileId,
        route_id: ModelRouteId,
        route_revision: ModelRouteRevision,
        model: ModelId,
        working_resource: WorkingResourceRef,
        request_id: RequestId,
        deadline: Deadline,
    ) -> Self {
        Self {
            instance_id,
            instance_revision,
            execution_host_id,
            target,
            environment,
            credential,
            access_profile_id,
            route_id,
            route_revision,
            model,
            working_resource,
            request_id,
            deadline,
            profile: ClaudeAgentSdkSessionProfile::read_only(),
            mcp_servers: Vec::new(),
            registered_tools: None,
            selected_skill: None,
            package_native_pair: ClaudeAgentSdkPackageNativePair::DEFAULT,
            activity_constraints: Vec::new(),
        }
    }

    /// Selects one exact SDK package and embedded native pair from the
    /// maintained, artifact-qualified segment. Existing preparations keep the
    /// retained `0.3.293` / `2.1.293` pair by default.
    #[must_use]
    pub const fn with_package_native_pair(mut self, pair: ClaudeAgentSdkPackageNativePair) -> Self {
        self.package_native_pair = pair;
        self
    }

    /// Opts into incremental assistant text for this prepared session.
    ///
    /// Select SDK `0.3.337` with native `2.1.337` using
    /// [`Self::with_package_native_pair`]. Preparation rejects other pairs,
    /// and open verifies the bound sidecar extension before the first prompt.
    /// Without this option, text arrives with complete assistant messages.
    #[must_use]
    pub const fn with_incremental_text(mut self) -> Self {
        self.profile.incremental_text = true;
        self
    }

    /// Requires these observable-activity constraints during preparation.
    ///
    /// Replaces earlier constraints. Unsupported constraints fail preflight
    /// before host or provider effects. The selected SDK options determine
    /// the profile independently of these constraints.
    #[must_use]
    pub fn with_observable_activity_constraints(
        mut self,
        constraints: impl IntoIterator<Item = CapabilityConstraint>,
    ) -> Self {
        self.activity_constraints = constraints.into_iter().collect();
        self
    }

    /// Opts into explicit native trusted-project selection for this prepared
    /// session.
    ///
    /// Select SDK `0.3.337` with native `2.1.337` using
    /// [`Self::with_package_native_pair`]. Preparation binds
    /// [`swallowtail_core::HarnessConfigurationPosture::Ambient`], admits
    /// project context files and skills (`settingSources: ["project"]`,
    /// omitted `skills`, no preset system prompt, and native `Skill` tool
    /// admission), and binds the matching sidecar extension. User and local
    /// settings remain unselected, `allowedTools` remains unset, existing
    /// profiles keep their own tool sets (`Bash` stays explicit via
    /// [`ClaudeAgentSdkSessionProfile::new`]), and `AmbientHost` filesystem
    /// posture remains separate. Preparation rejects other pairs and
    /// registered-only profiles, and open verifies the bound sidecar extension
    /// before the first prompt.
    #[must_use]
    pub const fn with_trusted_project(mut self) -> Self {
        self.profile.trusted_project = true;
        self
    }

    /// Replaces the admitted tool set and opening permission mode.
    ///
    /// Omitting this keeps the unchanged read-only profile, so an existing
    /// caller retains the read-only access policy and sidecar options. A
    /// profile admitting a write tool binds a read-write
    /// working-resource lease into the plan, and the host's own lease must
    /// match it before the sidecar starts.
    #[must_use]
    pub const fn with_session_profile(mut self, mut profile: ClaudeAgentSdkSessionProfile) -> Self {
        // The preparation opts into these independently of the supplied profile.
        profile.incremental_text = self.profile.incremental_text;
        profile.trusted_project = self.profile.trusted_project;
        self.profile = profile;
        self
    }

    /// Binds declared stdio MCP servers alongside the Copy session profile.
    #[must_use]
    pub fn with_mcp_binding(mut self, binding: ClaudeAgentSdkMcpBinding) -> Self {
        self = self.with_session_profile(binding.session_profile());
        self.mcp_servers = binding.servers().to_vec();
        self
    }

    /// Binds one already-resolved selected-skill bundle as a distinct
    /// session-start input.
    ///
    /// The bundle is immutable for this prepared session. Its content is
    /// validated again when the sidecar open input is rendered, before the
    /// open command or SDK is contacted.
    #[must_use]
    pub fn with_selected_skill_bundle(
        mut self,
        bundle: swallowtail_runtime::ResolvedSkillBundle,
    ) -> Self {
        self.selected_skill = Some(bundle);
        self
    }

    /// Binds the profile and its already-resolved selected-skill bundle.
    #[must_use]
    pub fn with_selected_skill_binding(
        mut self,
        binding: ClaudeAgentSdkSelectedSkillBinding,
    ) -> Self {
        self = self.with_session_profile(binding.session_profile());
        self.selected_skill = Some(binding.bundle().clone());
        self
    }

    /// Qualifies one registered-tool preparation and binds the host that
    /// resolves the approved courier path and environment.
    ///
    /// This is the openable consumer entry. Absence preserves every previous
    /// open. The binding is a separate path from card 084 consumer-declared
    /// servers: neither may present the other's reserved name.
    pub fn with_registered_tools<H>(
        mut self,
        preparation: RegisteredToolPreparation,
        host: H,
    ) -> Result<Self, PreparationFailure>
    where
        H: RegisteredToolCourierService + 'static,
    {
        self.registered_tools = Some(
            ClaudeAgentSdkRegisteredToolBinding::qualify(preparation)
                .map_err(|error| {
                    PreparationFailure::new(
                        PreparationStage::Preflight,
                        Diagnostic::new(error.diagnostic().clone()),
                    )
                })?
                .with_host(host),
        );
        Ok(self)
    }

    /// Binds one already-qualified registered-tool selection.
    #[must_use]
    pub fn with_registered_tool_binding(
        mut self,
        binding: ClaudeAgentSdkRegisteredToolBinding,
    ) -> Self {
        self.registered_tools = Some(binding);
        self
    }

    /// Qualifies a registered-only session: zero native tools, the selected
    /// carrier tools, and explicit working-resource access.
    ///
    /// Additive [`Self::with_registered_tools`] is unchanged. Consumer-declared
    /// MCP servers cannot share this shape: `tools[]` must contain only the
    /// selected carrier spellings.
    pub fn with_registered_only<H>(
        self,
        preparation: RegisteredToolPreparation,
        host: H,
        resource_access: swallowtail_core::ResourceAccess,
    ) -> Result<Self, PreparationFailure>
    where
        H: RegisteredToolCourierService + 'static,
    {
        self.with_registered_only_binding(
            ClaudeAgentSdkRegisteredOnlyBinding::new(
                preparation,
                resource_access,
                crate::sdk::profile::ClaudeAgentSdkPermissionMode::Default,
            )?
            .with_host(host),
        )
    }

    /// Binds an already-constructed registered-only session.
    pub fn with_registered_only_binding(
        mut self,
        binding: ClaudeAgentSdkRegisteredOnlyBinding,
    ) -> Result<Self, PreparationFailure> {
        if !self.mcp_servers.is_empty() {
            return Err(preparation_failure(
                PreparationStage::Preflight,
                "swallowtail.claude-agent.sdk.profile.registered_only_mcp_conflict",
                "Claude Agent SDK registered-only preparation admits only its selected carrier tools",
            ));
        }
        self = self.with_session_profile(binding.session_profile());
        self.registered_tools = Some(binding.into_registered());
        Ok(self)
    }

    /// Builds session preparation input from one admitted SDK sidecar route
    /// record plus the explicit per-session model, resource, and request.
    #[allow(
        clippy::too_many_arguments,
        reason = "public record constructor: every argument is its own newtype, so a misordered call fails to compile"
    )]
    #[expect(
        clippy::expect_used,
        reason = "constructor input is a static literal that always satisfies its checks"
    )]
    pub fn from_admitted(
        admitted: &swallowtail_core::AdmittedInstanceRecord,
        instance_revision: InstanceRevision,
        execution_host_id: ExecutionHostId,
        access_profile_id: AccessProfileId,
        route_id: ModelRouteId,
        route_revision: ModelRouteRevision,
        model: ModelId,
        working_resource: WorkingResourceRef,
        request_id: RequestId,
        deadline: Deadline,
    ) -> Result<Self, PreparationFailure> {
        if admitted.route_id().as_str() != super::CLAUDE_AGENT_SDK_ADDABLE_ROUTE_ID {
            return Err(failure(
                "swallowtail.claude-agent.sdk.preparation.route_mismatch",
                "Claude Agent SDK preparation requires the admitted SDK sidecar route",
            ));
        }
        if admitted.driver() != super::claude_agent_sdk_descriptor().identity() {
            return Err(failure(
                "swallowtail.claude-agent.sdk.preparation.driver_mismatch",
                "Claude Agent SDK preparation requires the sidecar driver identity",
            ));
        }
        let launch_field = ConfigFieldId::new(super::CLAUDE_AGENT_SDK_LAUNCH_RECIPE_FIELD_ID)
            .expect("static config field id is valid");
        let launch_recipe = admitted.config_ref(&launch_field).ok_or_else(|| {
            failure(
                "swallowtail.claude-agent.sdk.preparation.launch_recipe_missing",
                "Claude Agent SDK preparation requires the admitted launch recipe reference",
            )
        })?;
        let environment_field = ConfigFieldId::new(super::CLAUDE_AGENT_SDK_ENVIRONMENT_FIELD_ID)
            .expect("static config field id is valid");
        let environment = admitted.config_ref(&environment_field).ok_or_else(|| {
            failure(
                "swallowtail.claude-agent.sdk.preparation.environment_ref_missing",
                "Claude Agent SDK preparation requires the admitted environment reference",
            )
        })?;
        let credential_field = CredentialFieldId::new(super::CLAUDE_AGENT_SDK_CREDENTIAL_FIELD_ID)
            .expect("static credential field id is valid");
        let credential = admitted.credential_ref(&credential_field).ok_or_else(|| {
            failure(
                "swallowtail.claude-agent.sdk.preparation.credential_ref_missing",
                "Claude Agent SDK preparation requires the admitted credential reference",
            )
        })?;
        Ok(Self::new(
            admitted.id().clone(),
            instance_revision,
            execution_host_id,
            InstanceTargetRef::from_config_field(launch_recipe),
            EnvironmentRef::from_config_field(environment),
            credential.clone(),
            access_profile_id,
            route_id,
            route_revision,
            model,
            working_resource,
            request_id,
            deadline,
        ))
    }
}

type OpenSessionFuture =
    BoxFuture<'static, Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure>>;

type RouteSessionFuture = BoxFuture<'static, Result<ClaudeAgentSdkSessionHandle, RuntimeFailure>>;

/// One bounded provider-owned session record returned by the route-local
/// listing query. It is metadata only and is never resume authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaudeAgentSdkSessionListing {
    provider_session_ref: swallowtail_core::SessionRef,
    cwd: String,
    created_at_unix_milliseconds: Option<u64>,
    last_modified_unix_milliseconds: u64,
    title: Option<String>,
}

impl ClaudeAgentSdkSessionListing {
    pub(crate) fn from_parts(entry: super::driver::SessionListing) -> Self {
        Self {
            provider_session_ref: entry.provider_session_ref,
            cwd: entry.cwd,
            created_at_unix_milliseconds: entry.created_at_unix_milliseconds,
            last_modified_unix_milliseconds: entry.last_modified_unix_milliseconds,
            title: entry.title,
        }
    }

    /// Returns the opaque provider session identity.
    #[must_use]
    pub const fn provider_session_ref(&self) -> &swallowtail_core::SessionRef {
        &self.provider_session_ref
    }

    /// Returns the leased cwd used for this listing.
    #[must_use]
    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// Returns the provider-reported creation time when available.
    #[must_use]
    pub const fn created_at_unix_milliseconds(&self) -> Option<u64> {
        self.created_at_unix_milliseconds
    }

    /// Returns the provider-reported last-modified time.
    #[must_use]
    pub const fn last_modified_unix_milliseconds(&self) -> u64 {
        self.last_modified_unix_milliseconds
    }

    /// Returns the bounded display title when available.
    #[must_use]
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

/// A prepared fresh sidecar session: validated plan plus bound request.
pub struct ClaudeAgentSdkPreparedSession {
    evidence: PreparedOperationEvidence,
    request: OpenSessionRequest,
    environment: EnvironmentRef,
    credential: CredentialRef,
    profile: ClaudeAgentSdkSessionProfile,
    mcp_servers: Vec<ClaudeAgentSdkMcpServer>,
    registered_tools: Option<ClaudeAgentSdkRegisteredToolBinding>,
    selected_skill: Option<swallowtail_runtime::ResolvedSkillBundle>,
}

impl ClaudeAgentSdkPreparedSession {
    /// Returns the prepared operation evidence, including observable activity
    /// for ordinary turns on this fresh or resumed session.
    #[must_use]
    pub const fn evidence(&self) -> &PreparedOperationEvidence {
        &self.evidence
    }

    /// Returns the validated preflight plan.
    #[must_use]
    pub const fn plan(&self) -> &PreflightPlan {
        self.evidence.plan()
    }

    /// Returns the bound session-open request.
    #[must_use]
    pub const fn request(&self) -> &OpenSessionRequest {
        &self.request
    }

    /// Returns the admitted tool set and opening permission mode this session
    /// was prepared with.
    ///
    /// This is prepared evidence: it is exactly what the sidecar receives as
    /// `tools` and `permissionMode`, and what open re-verifies from the
    /// sidecar's own echo.
    #[must_use]
    pub const fn session_profile(&self) -> ClaudeAgentSdkSessionProfile {
        self.profile
    }

    /// Returns the declared stdio MCP servers this session was prepared with.
    #[must_use]
    pub fn mcp_servers(&self) -> &[ClaudeAgentSdkMcpServer] {
        &self.mcp_servers
    }

    /// Returns the qualified registered-tool binding, when this session opted in.
    #[must_use]
    pub const fn registered_tools(&self) -> Option<&ClaudeAgentSdkRegisteredToolBinding> {
        self.registered_tools.as_ref()
    }

    /// Returns the immutable selected-skill bundle bound to this session, if
    /// the caller opted in.
    #[must_use]
    pub const fn selected_skill_bundle(&self) -> Option<&swallowtail_runtime::ResolvedSkillBundle> {
        self.selected_skill.as_ref()
    }

    /// Emits the Contract 061 registered-capability rows for this exact
    /// prepared route, when registered-tool mediation or a selected bundle
    /// was selected.
    ///
    /// Registered-tool rows remain `Unqualified` until the separately
    /// authorized real-route gate passes. A selected-skill row, when present,
    /// describes only this prepared route's bounded transport input.
    pub fn registered_capability_projection_contribution(
        &self,
        source_id: swallowtail_runtime::ConsumerRouteProjectionSourceId,
        services: &HostServices,
    ) -> Option<
        Result<
            swallowtail_runtime::ConsumerRouteProjectionContribution,
            swallowtail_runtime::ConsumerRouteProjectionFailure,
        >,
    > {
        let applicability = swallowtail_runtime::ConsumerRouteApplicability::from_plan(self.plan());
        if let Some(binding) = self.registered_tools.as_ref() {
            let readiness = swallowtail_runtime::RegisteredToolReadiness::evaluate(
                services,
                binding.selection(),
            );
            return Some(
                super::registered_tool::project_claude_agent_sdk_registered_tool_with_selected_skill_from_source(
                    &applicability,
                    source_id,
                    binding.carrier(),
                    &readiness,
                    self.selected_skill.as_ref(),
                ),
            );
        }
        self.selected_skill.as_ref().map(|bundle| {
            super::registered_tool::project_claude_agent_sdk_selected_skill_from_source(
                &applicability,
                source_id,
                bundle,
            )
        })
    }

    /// Creates the low-level sidecar driver bound to this session.
    #[must_use]
    pub fn low_level_driver(&self) -> ClaudeAgentSdkDriver {
        let driver = ClaudeAgentSdkDriver::new(self.environment.clone(), self.credential.clone())
            .with_session_profile(self.profile)
            .with_mcp_servers(self.mcp_servers.clone());
        let driver = match self.registered_tools.clone() {
            Some(binding) => driver.with_registered_tools(binding),
            None => driver,
        };
        match self.selected_skill.clone() {
            Some(bundle) => driver.with_selected_skill_bundle(bundle),
            None => driver,
        }
    }

    /// Opens a fresh provider session with caller-supplied host services.
    pub fn open_session(&self, services: HostServices) -> OpenSessionFuture {
        let opened = self.open_route_session(services);
        Box::pin(async move {
            opened
                .await
                .map(|handle| Box::new(handle) as Box<dyn InteractiveSessionHandle>)
        })
    }

    /// Opens the same fresh session and returns the route-local handle.
    ///
    /// The shared trait object carries the ordinary session surface. This
    /// concrete handle adds the route-local mid-session permission-mode
    /// control, which no provider-neutral trait declares.
    pub fn open_route_session(&self, services: HostServices) -> RouteSessionFuture {
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        let request = self.request.clone();
        Box::pin(async move { driver.open_route_session(plan, request, services).await })
    }

    /// Opens the same fresh session and reports one structured failed-open
    /// receipt when the open fails. The carried failure is byte-identical to
    /// what [`Self::open_route_session`] returns; only the error shape
    /// differs, so the caller can read the bounded rejection stage, the
    /// sidecar subcode, the provider-readiness truth, and the observed
    /// cleanup disposition from typed fields without parsing any message.
    pub fn open_route_session_with_receipt(
        &self,
        services: HostServices,
    ) -> BoxFuture<'static, Result<ClaudeAgentSdkSessionHandle, ClaudeAgentSdkOpenRejection>> {
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        let request = self.request.clone();
        Box::pin(async move {
            driver
                .open_route_session_with_receipt(plan, request, services)
                .await
        })
    }

    /// Builds an exact Contract 017 resume request without replay.
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub fn resume_request(
        &self,
        request_id: RequestId,
        binding: SessionResumeBinding,
    ) -> Result<ResumeSessionRequest, PreparationFailure> {
        if self.selected_skill.is_some() {
            return Err(preparation_failure(
                PreparationStage::Preflight,
                "swallowtail.claude-agent.sdk.preparation.resume_selected_skill_unsupported",
                "Claude Agent SDK selected skill bundles cannot be redeclared on resumed sessions",
            ));
        }
        ResumeSessionRequest::from_plan(
            self.plan(),
            request_id,
            binding,
            self.request
                .working_resource()
                .expect("prepared Claude Agent SDK session binds a working resource")
                .clone(),
            self.request.deadline(),
        )
        .map_err(|_| {
            preparation_failure(
                PreparationStage::Preflight,
                "swallowtail.claude-agent.sdk.preparation.resume_request_invalid",
                "Claude Agent SDK resume request did not match the prepared session",
            )
        })
    }

    /// Resumes a retained provider session without replaying its transcript.
    pub fn resume_session(
        &self,
        request_id: RequestId,
        binding: SessionResumeBinding,
        services: HostServices,
    ) -> Result<RouteSessionFuture, PreparationFailure> {
        let request = self.resume_request(request_id, binding)?;
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        Ok(Box::pin(async move {
            driver
                .resume_route_session(plan, request, services, None)
                .await
        }))
    }

    /// Resumes at one additive message boundary without replaying prior
    /// transcript content.
    pub fn resume_session_at(
        &self,
        request_id: RequestId,
        binding: SessionResumeBinding,
        message_boundary: impl Into<String>,
        services: HostServices,
    ) -> Result<RouteSessionFuture, PreparationFailure> {
        let request = self.resume_request(request_id, binding)?;
        let message_boundary = message_boundary.into();
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        Ok(Box::pin(async move {
            driver
                .resume_route_session(plan, request, services, Some(message_boundary))
                .await
        }))
    }

    /// Lists bounded provider-owned session metadata for the leased cwd.
    /// Listing is not a resume or attachment authority.
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub fn list_sessions(
        &self,
        services: HostServices,
    ) -> BoxFuture<'static, Result<Vec<ClaudeAgentSdkSessionListing>, RuntimeFailure>> {
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        let request_id = self.request.request_id().clone();
        let working_resource = self
            .request
            .working_resource()
            .expect("prepared Claude Agent SDK session binds a working resource")
            .clone();
        let deadline = self.request.deadline().expect("prepared session deadline");
        Box::pin(async move {
            driver
                .list_sessions(plan, request_id, working_resource, deadline, services)
                .await
        })
    }
}

pub(super) fn preparation_failure(
    stage: PreparationStage,
    code: &'static str,
    message: &'static str,
) -> PreparationFailure {
    PreparationFailure::new(
        stage,
        Diagnostic::new(swallowtail_core::SafeDiagnostic::new(code, message)),
    )
}

fn failure(code: &'static str, message: &'static str) -> PreparationFailure {
    preparation_failure(PreparationStage::TargetSelection, code, message)
}

/// Prepares one fresh Claude Agent SDK sidecar session from explicit inputs.
pub fn prepare_claude_agent_sdk_session(
    input: ClaudeAgentSdkSessionPreparation,
    options: SessionOptions,
) -> Result<ClaudeAgentSdkPreparedSession, PreparationFailure> {
    build::prepare(input, options)
}
