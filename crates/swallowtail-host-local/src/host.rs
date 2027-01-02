use crate::credential::LocalCredentialLeaseState;
use crate::executable_launch::LocalExecutableLaunch;
use crate::hosted::{LocalCredentialApproval, LocalEndpointApproval};
use crate::limits::{LocalMaterializationLimits, LocalProcessLimits};
use crate::materialization::LocalMaterializationState;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use swallowtail_core::{DEFAULT_MAX_WATCHERS_PER_TURN, WatcherOperationData};
use swallowtail_runtime::{
    AttachmentRef, CheckedProcessRef, CredentialRef, EndpointRef, EnvironmentRef, ExecutableRef,
    ProcessRequest, REGISTERED_TOOL_CLEANUP_BUDGET, RegisteredToolDispatcher, ResourceLeaseIssuer,
    SchemaRef, TimeService, WorkingResourceRef,
};

use crate::task::DEFAULT_TASK_REAP_CAPACITY;

type EnvironmentValues = Vec<(OsString, OsString)>;

#[derive(Default)]
pub(crate) struct LocalApprovals {
    pub(crate) macos_parent_aware_owner: Option<crate::LocalTrustedRuntime>,
    pub(crate) checked_nodes: HashMap<CheckedProcessRef, crate::LocalCheckedNodeLaunch>,
    pub(crate) executables: HashMap<ExecutableRef, LocalExecutableLaunch>,
    pub(crate) environments: HashMap<EnvironmentRef, EnvironmentValues>,
    pub(crate) working_resources: HashMap<WorkingResourceRef, PathBuf>,
    #[cfg(unix)]
    pub(crate) durable_stores:
        HashMap<swallowtail_core::ConfiguredInstanceId, crate::durable_store::StoreApproval>,
    pub(crate) attachments: HashMap<AttachmentRef, PathBuf>,
    pub(crate) schemas: HashMap<SchemaRef, PathBuf>,
    pub(crate) endpoints: HashMap<EndpointRef, LocalEndpointApproval>,
    pub(crate) credentials: HashMap<CredentialRef, LocalCredentialApproval>,
    pub(crate) watcher_operations: HashMap<WatcherOperationData, ProcessRequest>,
}

/// Builder for an allowlisted local process and materialization host.
pub struct LocalProcessHostBuilder {
    limits: LocalProcessLimits,
    materialization_limits: LocalMaterializationLimits,
    pub(crate) temporary_root: PathBuf,
    pub(crate) approvals: LocalApprovals,
    pub(crate) watcher_capacity: usize,
    pub(crate) task_reap_capacity: usize,
    pub(crate) registered_tool_dispatcher: Option<Arc<dyn RegisteredToolDispatcher>>,
    pub(crate) registered_tool_cleanup_budget: Duration,
    pub(crate) registered_tool_clock: Option<Arc<dyn TimeService>>,
}

impl LocalProcessHostBuilder {
    /// Selects the host-bundled, digest-pinned macOS process-group owner.
    ///
    /// The host must maintain executable custody through spawn. Each launch
    /// verifies the selected executable before starting it and waits for its
    /// readiness before starting the payload. This selection requires macOS
    /// 10.15 or later and an absolute approved payload program.
    #[must_use]
    pub fn with_macos_parent_aware_owner(mut self, approval: crate::LocalTrustedRuntime) -> Self {
        self.approvals.macos_parent_aware_owner = Some(approval);
        self
    }

    /// Registers one exact captured Node launch under an opaque host reference.
    ///
    /// The executable recipe must already be approved. Duplicate references or
    /// executable registrations and mismatched runtime/prefixes fail closed.
    /// Calling this is execution-host policy authority, never renderer input.
    pub fn approve_checked_node(
        mut self,
        reference: CheckedProcessRef,
        checked: crate::LocalCheckedNodeLaunch,
    ) -> Result<Self, std::io::Error> {
        let launch = self
            .approvals
            .executables
            .get(&checked.executable)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "checked executable is not approved",
                )
            })?;
        checked
            .recipe
            .verify_trusted_launch(&checked.runtime, launch)?;
        if self.approvals.checked_nodes.contains_key(&reference)
            || self
                .approvals
                .checked_nodes
                .values()
                .any(|value| value.executable == checked.executable)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "duplicate checked registration",
            ));
        }
        self.approvals.checked_nodes.insert(reference, checked);
        Ok(self)
    }

    /// Approves one exact executable path behind an opaque reference.
    #[must_use]
    pub fn approve_executable(
        mut self,
        reference: ExecutableRef,
        path: impl Into<PathBuf>,
    ) -> Self {
        self.approvals
            .executables
            .insert(reference, LocalExecutableLaunch::new(path));
        self
    }

    /// Approves one exact native or interpreted launch behind an opaque
    /// executable reference.
    #[must_use]
    pub fn approve_executable_launch(
        mut self,
        reference: ExecutableRef,
        launch: LocalExecutableLaunch,
    ) -> Self {
        self.approvals.executables.insert(reference, launch);
        self
    }

    /// Approves an exact environment binding behind an opaque reference.
    #[must_use]
    pub fn approve_environment(
        mut self,
        reference: EnvironmentRef,
        values: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        self.approvals
            .environments
            .insert(reference, values.into_iter().collect());
        self
    }

    /// Approves an existing working-resource path behind an opaque reference.
    #[must_use]
    pub fn approve_working_resource(
        mut self,
        reference: WorkingResourceRef,
        path: impl Into<PathBuf>,
    ) -> Self {
        self.approvals
            .working_resources
            .insert(reference, path.into());
        self
    }

    /// Approves an attachment path behind an opaque reference.
    #[must_use]
    pub fn approve_attachment(
        mut self,
        reference: AttachmentRef,
        path: impl Into<PathBuf>,
    ) -> Self {
        self.approvals.attachments.insert(reference, path.into());
        self
    }

    /// Approves a structured-output schema path behind an opaque reference.
    #[must_use]
    pub fn approve_schema(mut self, reference: SchemaRef, path: impl Into<PathBuf>) -> Self {
        self.approvals.schemas.insert(reference, path.into());
        self
    }

    /// Approves one exact watcher operation-data value and its host-owned
    /// process recipe.
    ///
    /// Callers can submit only the operation-data value to the watcher
    /// service. The process request remains private to this host policy.
    #[must_use]
    pub fn approve_watcher_operation(
        mut self,
        operation_data: WatcherOperationData,
        request: ProcessRequest,
    ) -> Self {
        self.approvals
            .watcher_operations
            .insert(operation_data, request);
        self
    }

    /// Replaces the positive per-turn watcher capacity.
    #[must_use]
    pub fn with_watcher_capacity(mut self, capacity: usize) -> Self {
        self.watcher_capacity = capacity;
        self
    }

    /// Replaces the per-host capacity for live task-reap reservations.
    #[must_use]
    pub fn with_task_reap_capacity(mut self, capacity: usize) -> Self {
        self.task_reap_capacity = capacity;
        self
    }

    /// Mounts one linked Contract 063 dispatch and validation implementation.
    ///
    /// Omitting the dispatcher leaves the optional registered-tool bridge port
    /// unregistered and preserves every previous composition behavior.
    #[must_use]
    pub fn with_registered_tool_dispatcher(
        mut self,
        dispatcher: Arc<dyn RegisteredToolDispatcher>,
    ) -> Self {
        self.registered_tool_dispatcher = Some(dispatcher);
        self
    }

    /// Replaces the bounded joined-cleanup budget for registered-tool leases.
    ///
    /// The budget bounds one normal join attempt. It is never a licence to
    /// detach an uncooperative dispatcher.
    #[must_use]
    pub fn with_registered_tool_cleanup_budget(mut self, budget: Duration) -> Self {
        self.registered_tool_cleanup_budget = budget;
        self
    }

    /// Replaces the clock the registered-tool bridge enforces deadlines with.
    ///
    /// Deterministic conformance supplies a virtual clock here. Omitting it
    /// keeps this host's ordinary monotonic clock.
    #[must_use]
    pub fn with_registered_tool_clock(mut self, clock: Arc<dyn TimeService>) -> Self {
        self.registered_tool_clock = Some(clock);
        self
    }

    /// Replaces the default attachment and schema materialization limits.
    #[must_use]
    pub fn with_materialization_limits(mut self, limits: LocalMaterializationLimits) -> Self {
        self.materialization_limits = limits;
        self
    }

    /// Builds the local host without composing a complete service registry.
    #[must_use]
    pub fn build(self) -> LocalProcessHost {
        LocalProcessHost {
            limits: self.limits,
            materialization_limits: self.materialization_limits,
            approvals: Arc::new(self.approvals),
            materialization: Arc::new(LocalMaterializationState::new(self.temporary_root)),
            resource_lease_issuer: ResourceLeaseIssuer::new(),
            credential_leases: Arc::new(LocalCredentialLeaseState::default()),
            watcher_capacity: self.watcher_capacity,
            task_reap_capacity: self.task_reap_capacity,
            registered_tool_dispatcher: self.registered_tool_dispatcher,
            registered_tool_cleanup_budget: self.registered_tool_cleanup_budget,
            registered_tool_clock: self.registered_tool_clock,
            monotonic_origin: Instant::now(),
        }
    }
}

/// Local implementation of process, materialization, credential, and network services.
#[derive(Clone)]
pub struct LocalProcessHost {
    pub(crate) limits: LocalProcessLimits,
    pub(crate) materialization_limits: LocalMaterializationLimits,
    pub(crate) approvals: Arc<LocalApprovals>,
    pub(crate) materialization: Arc<LocalMaterializationState>,
    pub(crate) resource_lease_issuer: ResourceLeaseIssuer,
    pub(crate) credential_leases: Arc<LocalCredentialLeaseState>,
    pub(crate) watcher_capacity: usize,
    pub(crate) task_reap_capacity: usize,
    pub(crate) registered_tool_dispatcher: Option<Arc<dyn RegisteredToolDispatcher>>,
    pub(crate) registered_tool_cleanup_budget: Duration,
    pub(crate) registered_tool_clock: Option<Arc<dyn TimeService>>,
    pub(crate) monotonic_origin: Instant,
}

impl LocalProcessHost {
    /// Returns the approved native program path for one executable reference.
    ///
    /// Interpreted launches with a nonempty prefix are not one spawnable
    /// command path and stay unresolved here.
    #[must_use]
    pub fn approved_executable_path(&self, reference: &ExecutableRef) -> Option<&Path> {
        let launch = self.approvals.executables.get(reference)?;
        if !launch.prefix_arguments().is_empty() {
            return None;
        }
        Some(launch.program())
    }

    /// Returns the approved environment bindings for one environment reference.
    #[must_use]
    pub fn approved_environment(
        &self,
        reference: &EnvironmentRef,
    ) -> Option<&[(OsString, OsString)]> {
        self.approvals
            .environments
            .get(reference)
            .map(Vec::as_slice)
    }

    /// Starts a builder with explicit process limits and conservative defaults.
    #[must_use]
    pub fn builder(limits: LocalProcessLimits) -> LocalProcessHostBuilder {
        LocalProcessHostBuilder {
            limits,
            materialization_limits: LocalMaterializationLimits::default(),
            temporary_root: std::env::temp_dir(),
            approvals: LocalApprovals::default(),
            watcher_capacity: DEFAULT_MAX_WATCHERS_PER_TURN,
            task_reap_capacity: DEFAULT_TASK_REAP_CAPACITY,
            registered_tool_dispatcher: None,
            registered_tool_cleanup_budget: REGISTERED_TOOL_CLEANUP_BUDGET,
            registered_tool_clock: None,
        }
    }
}
