//! Explicit tool admission and permission mode for one SDK sidecar session.
//!
//! The profile is the only place this route decides what a session may reach.
//! It is fixed before preparation, carried into the plan as an exact resource
//! access constraint, echoed by the sidecar at open, and enforced again on
//! every admission request. Nothing widens it later: a mid-session permission
//! mode change moves inside the admitted set and never adds a tool.
//!
//! Two upstream values are structurally unreachable rather than merely
//! discouraged. `bypassPermissions` and every other auto-approving mode is
//! rejected while parsing, before a plan exists, and unknown tool names are
//! rejected the same way. Neither can reach the SDK.
//!
//! The write set is admitted end to end. Contract 013 keys its consumer-tool
//! exclusion on a bounded profile's claimed filesystem boundary, and this
//! route claims none, so an ambient read-write session with consumer-mediated
//! tool calls is admissible. A write tool binds `ResourceAccess::ReadWrite`
//! into the plan, and a host that grants less fails the lease agreement at
//! open, so no write ever reaches a read-only working resource.

use super::prepared::preparation_failure;
use std::num::NonZeroU32;
use swallowtail_core::{
    Diagnostic, HarnessConfigurationPosture, HarnessConfigurationSource, HarnessRpcPolicy,
    HarnessSchedulingBounds, ResourceAccess, SessionProviderStatePolicy,
};
use swallowtail_runtime::{PreparationFailure, PreparationStage, RegisteredToolPreparation};

/// One tool this route can admit on a prepared SDK sidecar session.
///
/// The read set is the `v0.4.0` default. The write set is admissible only on
/// a read-write working-resource lease.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum ClaudeAgentSdkTool {
    /// Read one file under the leased working resource.
    Read,
    /// Match paths under the leased working resource.
    Glob,
    /// Search content under the leased working resource.
    Grep,
    /// Replace one span in one file.
    Edit,
    /// Write one whole file.
    Write,
    /// Replace several spans in one file.
    MultiEdit,
    /// Execute one consumer-admitted shell command.
    Bash,
}

/// Every tool this route admits, in the exact wire order it sends them.
const ADMISSIBLE_TOOLS: [ClaudeAgentSdkTool; 7] = [
    ClaudeAgentSdkTool::Read,
    ClaudeAgentSdkTool::Glob,
    ClaudeAgentSdkTool::Grep,
    ClaudeAgentSdkTool::Edit,
    ClaudeAgentSdkTool::Write,
    ClaudeAgentSdkTool::MultiEdit,
    ClaudeAgentSdkTool::Bash,
];

impl ClaudeAgentSdkTool {
    /// Returns the exact upstream tool name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Glob => "Glob",
            Self::Grep => "Grep",
            Self::Edit => "Edit",
            Self::Write => "Write",
            Self::MultiEdit => "MultiEdit",
            Self::Bash => "Bash",
        }
    }

    /// Parses one exact upstream tool name. Any other name, including a tool
    /// this route has not admitted, returns `None`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        ADMISSIBLE_TOOLS
            .into_iter()
            .find(|tool| tool.as_str() == name)
    }

    /// Reports whether this tool can mutate the leased working resource.
    #[must_use]
    pub const fn mutates_working_resource(self) -> bool {
        matches!(
            self,
            Self::Edit | Self::Write | Self::MultiEdit | Self::Bash
        )
    }

    const fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

/// Permission mode this route admits at open and mid-session.
///
/// Upstream also declares `bypassPermissions`, `auto`, and `dontAsk`. All
/// three auto-approve tool use without asking the consumer, so none is
/// representable here and none can be parsed into this type.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ClaudeAgentSdkPermissionMode {
    /// Every admitted tool call is offered to the consumer before it runs.
    #[default]
    Default,
    /// Planning only: the provider proposes rather than acts.
    Plan,
    /// Edits to the leased working resource run without a per-call consumer
    /// decision. Every other admitted tool still goes through `canUseTool`.
    AcceptEdits,
}

/// Effort levels admitted by the pinned Claude Agent SDK options surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum ClaudeAgentSdkEffort {
    /// Minimal reasoning effort.
    Low,
    /// Medium reasoning effort.
    Medium,
    /// High reasoning effort.
    High,
    /// Extended-high reasoning effort.
    XHigh,
    /// Maximum session-scoped reasoning effort.
    Max,
}

impl ClaudeAgentSdkEffort {
    /// Returns the exact SDK option value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }

    /// Parses one admitted SDK effort value.
    pub fn parse(value: &str) -> Result<Self, PreparationFailure> {
        match value {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "xhigh" => Ok(Self::XHigh),
            "max" => Ok(Self::Max),
            _ => Err(profile_failure(
                "swallowtail.claude-agent.sdk.profile.effort_unknown",
                "Claude Agent SDK preparation admits only low, medium, high, xhigh, and max effort",
            )),
        }
    }
}

/// Runtime evidence for the optional effort selected at open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClaudeAgentSdkEffortOutcome {
    /// No effort was requested by the profile.
    NotRequested,
    /// The profile requested effort, but the SDK did not report it at init.
    RequestedOnly(ClaudeAgentSdkEffort),
    /// The SDK reported the requested effort at init.
    Confirmed(ClaudeAgentSdkEffort),
}

impl ClaudeAgentSdkPermissionMode {
    /// Returns the exact upstream permission-mode name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Plan => "plan",
            Self::AcceptEdits => "acceptEdits",
        }
    }

    /// Parses one admitted permission-mode name.
    ///
    /// An auto-approving upstream mode fails with a distinct code from an
    /// unrecognised one, because the two are different consumer mistakes.
    pub fn parse(name: &str) -> Result<Self, PreparationFailure> {
        match name {
            "default" => Ok(Self::Default),
            "plan" => Ok(Self::Plan),
            "acceptEdits" => Ok(Self::AcceptEdits),
            "bypassPermissions" | "auto" | "dontAsk" => Err(profile_failure(
                "swallowtail.claude-agent.sdk.profile.permission_mode_rejected",
                "Claude Agent SDK preparation rejects an auto-approving permission mode",
            )),
            _ => Err(profile_failure(
                "swallowtail.claude-agent.sdk.profile.permission_mode_unknown",
                "Claude Agent SDK preparation admits only default, plan, and acceptEdits",
            )),
        }
    }

    /// Reports whether this mode lets the provider edit without a per-call
    /// consumer decision.
    #[must_use]
    pub const fn skips_edit_admission(self) -> bool {
        matches!(self, Self::AcceptEdits)
    }
}

/// The admitted tool set and permission mode for one prepared session.
///
/// `read_only` is the `v0.4.0` default and is what every existing caller
/// keeps: `Read`, `Glob`, `Grep` under `default` mode on a read-only lease.
/// Registered-only sessions keep this type `Copy` and carry explicit
/// working-resource access instead of native tools; that shape is constructed
/// only through [`super::registered_tool::ClaudeAgentSdkRegisteredOnlyBinding`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClaudeAgentSdkSessionProfile {
    admitted: u8,
    permission_mode: ClaudeAgentSdkPermissionMode,
    effort: Option<ClaudeAgentSdkEffort>,
    persist_session: bool,
    same_host_registered_tool_resume: bool,
    pub(crate) incremental_text: bool,
    pub(crate) trusted_project: bool,
    explicit_resource_access: Option<ResourceAccess>,
}

const READ_ONLY_ADMITTED: u8 = ClaudeAgentSdkTool::Read.bit()
    | ClaudeAgentSdkTool::Glob.bit()
    | ClaudeAgentSdkTool::Grep.bit();

const WRITE_ADMITTED: u8 = ClaudeAgentSdkTool::Edit.bit()
    | ClaudeAgentSdkTool::Write.bit()
    | ClaudeAgentSdkTool::MultiEdit.bit()
    | ClaudeAgentSdkTool::Bash.bit();

impl ClaudeAgentSdkSessionProfile {
    /// The unchanged `v0.4.0` profile: the read set under `default` mode.
    #[must_use]
    pub const fn read_only() -> Self {
        Self {
            admitted: READ_ONLY_ADMITTED,
            permission_mode: ClaudeAgentSdkPermissionMode::Default,
            effort: None,
            persist_session: false,
            same_host_registered_tool_resume: false,
            incremental_text: false,
            trusted_project: false,
            explicit_resource_access: None,
        }
    }

    /// The read set plus `Edit`, `Write`, and `MultiEdit`, which requires a
    /// read-write working-resource lease. Bash is opt-in through [`Self::new`]
    /// so adding shell mediation never widens an existing editing profile.
    #[must_use]
    pub const fn read_write(permission_mode: ClaudeAgentSdkPermissionMode) -> Self {
        Self {
            admitted: READ_ONLY_ADMITTED
                | ClaudeAgentSdkTool::Edit.bit()
                | ClaudeAgentSdkTool::Write.bit()
                | ClaudeAgentSdkTool::MultiEdit.bit(),
            permission_mode,
            effort: None,
            persist_session: false,
            same_host_registered_tool_resume: false,
            incremental_text: false,
            trusted_project: false,
            explicit_resource_access: None,
        }
    }

    /// Builds the Copy half of a registered-only session: zero native tools
    /// and an explicit working-resource lease.
    ///
    /// This is not a public native-profile constructor. Empty native admission
    /// is valid only when [`super::registered_tool::ClaudeAgentSdkRegisteredOnlyBinding`]
    /// also carries a non-empty qualified registered selection. Access is the
    /// consumer's registered-route choice; it is never inferred from MCP
    /// presence, a tool name, or [`swallowtail_runtime::RegisteredToolEffectPosture`].
    pub(crate) const fn registered_only(
        resource_access: ResourceAccess,
        permission_mode: ClaudeAgentSdkPermissionMode,
    ) -> Self {
        Self {
            admitted: 0,
            permission_mode,
            effort: None,
            persist_session: false,
            same_host_registered_tool_resume: false,
            incremental_text: false,
            trusted_project: false,
            explicit_resource_access: Some(resource_access),
        }
    }

    /// Builds a profile from an explicit tool set and permission mode.
    ///
    /// An empty set and a repeated tool are both rejected, so the admitted
    /// set the sidecar receives is always exact and canonical.
    pub fn new(
        tools: impl IntoIterator<Item = ClaudeAgentSdkTool>,
        permission_mode: ClaudeAgentSdkPermissionMode,
    ) -> Result<Self, PreparationFailure> {
        let mut admitted = 0_u8;
        for tool in tools {
            if admitted & tool.bit() != 0 {
                return Err(profile_failure(
                    "swallowtail.claude-agent.sdk.profile.tool_repeated",
                    "Claude Agent SDK preparation admits each tool at most once",
                ));
            }
            admitted |= tool.bit();
        }
        if admitted == 0 {
            return Err(profile_failure(
                "swallowtail.claude-agent.sdk.profile.tool_set_empty",
                "Claude Agent SDK preparation requires at least one admitted tool",
            ));
        }
        Ok(Self {
            admitted,
            permission_mode,
            effort: None,
            persist_session: false,
            same_host_registered_tool_resume: false,
            incremental_text: false,
            trusted_project: false,
            explicit_resource_access: None,
        })
    }

    /// Builds a profile from exact upstream names.
    ///
    /// This is the surface a consumer configuration reaches: an unknown tool
    /// name and an auto-approving permission mode both fail here, before any
    /// plan, lease, process, or provider contact exists.
    pub fn from_names<'a>(
        tools: impl IntoIterator<Item = &'a str>,
        permission_mode: &str,
    ) -> Result<Self, PreparationFailure> {
        let mut parsed = Vec::new();
        for name in tools {
            parsed.push(ClaudeAgentSdkTool::parse(name).ok_or_else(|| {
                profile_failure(
                    "swallowtail.claude-agent.sdk.profile.tool_unknown",
                    "Claude Agent SDK preparation rejects a tool outside its admitted set",
                )
            })?);
        }
        Self::new(
            parsed,
            ClaudeAgentSdkPermissionMode::parse(permission_mode)?,
        )
    }

    /// Returns the admitted tools in the exact order the sidecar receives.
    pub fn tools(&self) -> impl Iterator<Item = ClaudeAgentSdkTool> + '_ {
        ADMISSIBLE_TOOLS
            .into_iter()
            .filter(|tool| self.admits(*tool))
    }

    /// Reports whether one tool is admitted on this session.
    #[must_use]
    pub const fn admits(&self, tool: ClaudeAgentSdkTool) -> bool {
        self.admitted & tool.bit() != 0
    }

    /// Reports whether any admitted native SDK tool can mutate the working
    /// resource.
    ///
    /// Registered-only sessions admit no native tools, so this stays false
    /// even when the explicit lease is [`ResourceAccess::ReadWrite`]. Use
    /// [`Self::resource_access`] for the lease.
    #[must_use]
    pub const fn admits_writes(&self) -> bool {
        self.admitted & WRITE_ADMITTED != 0
    }

    /// Reports whether this profile is the registered-only shape: zero native
    /// SDK tools and an explicit working-resource lease.
    #[must_use]
    pub const fn is_registered_only(&self) -> bool {
        self.admitted == 0 && self.explicit_resource_access.is_some()
    }

    /// Reports whether any native SDK tool is admitted.
    #[must_use]
    pub(crate) const fn admits_any_native_tool(&self) -> bool {
        self.admitted != 0
    }

    /// Returns the permission mode this session opens with.
    #[must_use]
    pub const fn permission_mode(&self) -> ClaudeAgentSdkPermissionMode {
        self.permission_mode
    }

    /// Returns the optional opening effort selection.
    #[must_use]
    pub const fn effort(&self) -> Option<ClaudeAgentSdkEffort> {
        self.effort
    }

    /// Selects one admitted effort level for the opening SDK options.
    #[must_use]
    pub const fn with_effort(mut self, effort: ClaudeAgentSdkEffort) -> Self {
        self.effort = Some(effort);
        self
    }

    /// Returns whether the provider may retain this session for later resume.
    ///
    /// Retention is disabled by default. When enabled, the provider owns the
    /// retained store; Swallowtail never reads or rewrites that store.
    #[must_use]
    pub const fn persist_session(&self) -> bool {
        self.persist_session
    }

    /// Enables or disables provider-owned session persistence for this profile.
    ///
    /// The default remains disabled, preserving the existing sidecar behavior.
    #[must_use]
    pub const fn with_persist_session(mut self, persist_session: bool) -> Self {
        self.persist_session = persist_session;
        self
    }

    /// Reports whether this profile opts into same-host verified resume for
    /// sessions with registered tools.
    ///
    /// Disabled by default: resumed sessions with registered tools refuse with
    /// `unsupported_input` unless explicitly opted in here.
    #[must_use]
    pub const fn same_host_registered_tool_resume(&self) -> bool {
        self.same_host_registered_tool_resume
    }

    /// Opts into same-host verified resume for sessions with registered tools
    /// under Contract 063.
    ///
    /// Requires explicit provider persistence and a qualified registered-tool
    /// binding. Does not widen `resume_session_at`, cross-restart resume, or
    /// default refusal behavior.
    #[must_use]
    pub const fn with_same_host_registered_tool_resume(mut self) -> Self {
        self.same_host_registered_tool_resume = true;
        self
    }

    /// Returns this Copy profile with an owned set of declared stdio MCP
    /// servers.
    ///
    /// MCP servers cannot live inside this type without dropping `Copy` and
    /// the `v0.4.2` `const fn` accessors. The binding is the additive prepared
    /// input: native admission stays on the profile, and declared servers
    /// travel beside it.
    pub fn with_mcp_servers(
        self,
        servers: impl IntoIterator<Item = super::mcp::ClaudeAgentSdkMcpServer>,
    ) -> Result<super::mcp::ClaudeAgentSdkMcpBinding, PreparationFailure> {
        super::mcp::ClaudeAgentSdkMcpBinding::from_parts(self, servers.into_iter().collect())
    }

    /// Returns this Copy profile plus one immutable resolved selected-skill
    /// bundle as an additive prepared binding.
    ///
    /// The bundle is already resolved by Contract 062 before it reaches this
    /// route. It stays separate from session instructions and per-turn user
    /// text, and the binding keeps this profile's existing `Copy` surface.
    #[must_use]
    pub fn with_selected_skill_bundle(
        self,
        bundle: swallowtail_runtime::ResolvedSkillBundle,
    ) -> super::selected_skill::ClaudeAgentSdkSelectedSkillBinding {
        super::selected_skill::ClaudeAgentSdkSelectedSkillBinding::from_parts(self, bundle)
    }

    /// Qualifies one registered-tool preparation for this route.
    ///
    /// Native admission stays on the profile. The binding travels beside it,
    /// the same way declared MCP servers travel on `ClaudeAgentSdkMcpBinding`.
    pub fn qualify(
        preparation: RegisteredToolPreparation,
    ) -> Result<super::registered_tool::ClaudeAgentSdkRegisteredToolBinding, PreparationFailure>
    {
        super::registered_tool::ClaudeAgentSdkRegisteredToolBinding::qualify(preparation).map_err(
            |error| {
                PreparationFailure::new(
                    PreparationStage::Preflight,
                    Diagnostic::new(error.diagnostic().clone()),
                )
            },
        )
    }

    /// Returns the exact working-resource lease access this profile requires.
    ///
    /// Native profiles derive this from write-tool admission. Registered-only
    /// profiles carry the consumer's explicit `Read` or `ReadWrite` choice.
    /// A write lease without a matching host grant is refused: preparation
    /// binds this access into the plan, and the host's own lease must match
    /// it before the sidecar starts.
    #[must_use]
    pub const fn resource_access(&self) -> ResourceAccess {
        if let Some(access) = self.explicit_resource_access {
            access
        } else if self.admits_writes() {
            ResourceAccess::ReadWrite
        } else {
            ResourceAccess::Read
        }
    }

    pub(crate) fn configuration_policy(&self) -> (HarnessConfigurationPosture, HarnessRpcPolicy) {
        let one = NonZeroU32::MIN;
        let restrictive =
            HarnessRpcPolicy::restrictive(HarnessSchedulingBounds::new(one, one, one, one));
        if self.trusted_project {
            (
                HarnessConfigurationPosture::Ambient,
                restrictive.with_configuration_sources([
                    HarnessConfigurationSource::Skills,
                    HarnessConfigurationSource::ContextFiles,
                ]),
            )
        } else {
            (HarnessConfigurationPosture::ProviderSuppressed, restrictive)
        }
    }

    pub(crate) const fn provider_state_policy(&self) -> SessionProviderStatePolicy {
        if self.persist_session() {
            SessionProviderStatePolicy::DurableProviderSessionPreserved
        } else {
            SessionProviderStatePolicy::Prohibited
        }
    }

    /// Returns this profile with a different opening permission mode.
    #[must_use]
    pub const fn with_permission_mode(
        mut self,
        permission_mode: ClaudeAgentSdkPermissionMode,
    ) -> Self {
        self.permission_mode = permission_mode;
        self
    }
}

impl Default for ClaudeAgentSdkSessionProfile {
    fn default() -> Self {
        Self::read_only()
    }
}

/// Returns a typed failure when zero-native admission is not bound to a
/// registered-only selection, or when registered-only is mixed with consumer
/// MCP servers. `None` means the shape is valid.
pub(crate) const fn registered_only_shape_error(
    profile: &ClaudeAgentSdkSessionProfile,
    has_registered: bool,
    has_consumer_mcp: bool,
) -> Option<(&'static str, &'static str)> {
    if profile.same_host_registered_tool_resume() {
        if !profile.persist_session() {
            return Some((
                "swallowtail.claude-agent.sdk.resume_persistence_disabled",
                "Claude Agent SDK same-host registered-tool resume requires explicit session persistence",
            ));
        }
        if !has_registered {
            return Some((
                "swallowtail.claude-agent.sdk.profile.registered_resume_unbound",
                "Claude Agent SDK same-host registered-tool resume requires a qualified registered-tool selection",
            ));
        }
    }
    if profile.is_registered_only() {
        if profile.trusted_project {
            return Some((
                "swallowtail.claude-agent.sdk.profile.registered_only_trusted_project_conflict",
                "Claude Agent SDK registered-only preparation admits only its selected carrier tools and cannot enable native trusted-project selection",
            ));
        }
        if !has_registered {
            return Some((
                "swallowtail.claude-agent.sdk.profile.registered_only_unbound",
                "Claude Agent SDK registered-only preparation requires a qualified registered-tool selection",
            ));
        }
        if has_consumer_mcp {
            return Some((
                "swallowtail.claude-agent.sdk.profile.registered_only_mcp_conflict",
                "Claude Agent SDK registered-only preparation admits only its selected carrier tools",
            ));
        }
        return None;
    }
    if profile.admits_any_native_tool() {
        None
    } else {
        Some((
            "swallowtail.claude-agent.sdk.profile.tool_set_empty",
            "Claude Agent SDK preparation requires at least one admitted tool",
        ))
    }
}

fn profile_failure(code: &'static str, message: &'static str) -> PreparationFailure {
    preparation_failure(PreparationStage::Preflight, code, message)
}

#[cfg(test)]
mod profile_tests;
