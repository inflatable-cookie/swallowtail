//! Process-local same-host retirement evidence for opt-in registered-tool resume.
//!
//! Contract 063's 2026-12-23 opt-in slice allows resuming a prepared
//! `claude-agent.sdk` session with registered tools only on the surviving host
//! that issued the predecessor, only after verified clean teardown of the
//! predecessor's process tree, bridge lease, listener, courier, resource lease,
//! and credential lease, and only once per retired predecessor.
//!
//! Nothing here is persisted to disk, serialized, or shared across restarts.
//! Every entry is bounded (`MAX_RETIREMENT_SLOTS` = 64, `MAX_ACTIVE_SESSIONS` =
//! 64) and tied to live `Weak` host-service identities plus the predecessor's
//! open canonical directory handle (at most 64 open handles in one host process
//! until consumed, evicted FIFO, or pruned after their host dies) so
//! replacement, drift, restart, concurrent successors, and replay all fail
//! closed. A successor that closes without a confirmed first turn consumes the
//! predecessor record and mints no new one.

use crate::sdk::failure::failure;
use crate::sdk::mcp::ClaudeAgentSdkMcpServer;
use crate::sdk::profile::ClaudeAgentSdkSessionProfile;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{ExecutionHostId, PreflightPlan, SessionAccessPolicy, SessionRef};
use swallowtail_runtime::{
    HostServices, RegisteredToolBridgeHostService, RegisteredToolLeaseGeneration,
    RegisteredToolLimits, RegisteredToolSelection, RuntimeFailure, SessionResumeBinding,
    WorkingResourceService,
};

/// Upper bound on retained retirement and replay-tombstone records in one host process.
const MAX_RETIREMENT_SLOTS: usize = 64;
/// Upper bound on concurrently tracked active opt-in registered sessions.
const MAX_ACTIVE_SESSIONS: usize = 64;

/// Surviving host-service identities for one same-host registered-tool session.
pub(in crate::sdk::driver) struct HostIssuerIdentity {
    execution_host_id: ExecutionHostId,
    bridge: Weak<dyn RegisteredToolBridgeHostService>,
    bridge_ptr: usize,
    workspace: Weak<dyn WorkingResourceService>,
    workspace_ptr: usize,
}

impl HostIssuerIdentity {
    /// Captures the surviving host-service identities from `services`.
    pub(in crate::sdk::driver) fn from_services(
        execution_host_id: &ExecutionHostId,
        services: &HostServices,
    ) -> Result<Self, RuntimeFailure> {
        let bridge = services.registered_tool_bridge().ok_or_else(|| {
            failure(
                "swallowtail.claude-agent.sdk.registered_resume_bridge_missing",
                "Claude Agent SDK registered-tool resume requires a live registered-tool bridge service",
            )
        })?;
        let workspace = services.working_resource().ok_or_else(|| {
            failure(
                "swallowtail.claude-agent.sdk.registered_resume_workspace_missing",
                "Claude Agent SDK registered-tool resume requires a live working-resource service",
            )
        })?;
        Ok(Self {
            execution_host_id: execution_host_id.clone(),
            bridge: Arc::downgrade(bridge),
            bridge_ptr: arc_data_ptr(bridge),
            workspace: Arc::downgrade(workspace),
            workspace_ptr: arc_data_ptr(workspace),
        })
    }

    fn is_alive(&self) -> bool {
        self.bridge.upgrade().is_some() && self.workspace.upgrade().is_some()
    }

    fn matches(&self, other: &Self) -> bool {
        self.execution_host_id == other.execution_host_id
            && self.bridge.upgrade().is_some()
            && other.bridge.upgrade().is_some()
            && self.bridge_ptr == other.bridge_ptr
            && self.workspace.upgrade().is_some()
            && other.workspace.upgrade().is_some()
            && self.workspace_ptr == other.workspace_ptr
    }

    fn slot_key(&self, provider_session_ref: &SessionRef) -> SlotKey {
        SlotKey {
            bridge_ptr: self.bridge_ptr,
            execution_host_id: self.execution_host_id.clone(),
            provider_session_ref: provider_session_ref.clone(),
        }
    }
}

fn arc_data_ptr<T: ?Sized>(arc: &Arc<T>) -> usize {
    Arc::as_ptr(arc).cast::<()>() as usize
}

/// Canonical filesystem root identity pinned by an open directory handle.
///
/// Keeping the directory handle open inside the bounded retirement record
/// prevents the operating system from reusing `(dev, ino)` if the directory
/// is unlinked and recreated before resume.
#[cfg(unix)]
pub(in crate::sdk) struct RootIdentity {
    canonical: PathBuf,
    directory: std::fs::File,
}

#[cfg(unix)]
impl RootIdentity {
    /// Observes the canonical path and open directory identity of `path`.
    pub(in crate::sdk::driver) fn observe(path: &Path) -> Result<Self, RuntimeFailure> {
        let canonical = path.canonicalize().map_err(|_| root_unverifiable())?;
        let directory = std::fs::File::open(&canonical).map_err(|_| root_unverifiable())?;
        let metadata = directory.metadata().map_err(|_| root_unverifiable())?;
        if !metadata.is_dir() {
            return Err(root_unverifiable());
        }
        Ok(Self {
            canonical,
            directory,
        })
    }

    /// Reports whether `current` identifies the exact same canonical directory
    /// on the same device and inode.
    pub(in crate::sdk::driver) fn matches(&self, current: &Self) -> Result<bool, RuntimeFailure> {
        use std::os::unix::fs::MetadataExt;
        let previous = self.directory.metadata().map_err(|_| root_unverifiable())?;
        let observed = current
            .directory
            .metadata()
            .map_err(|_| root_unverifiable())?;
        Ok(self.canonical == current.canonical
            && previous.dev() == observed.dev()
            && previous.ino() == observed.ino())
    }

    /// Re-observes the canonical path on disk and confirms it still refers to
    /// the exact same directory.
    pub(in crate::sdk::driver) fn verify_unchanged(&self) -> Result<bool, RuntimeFailure> {
        let current = Self::observe(&self.canonical)?;
        self.matches(&current)
    }
}

#[cfg(not(unix))]
pub(in crate::sdk) struct RootIdentity {
    _private: (),
}

#[cfg(not(unix))]
impl RootIdentity {
    pub(in crate::sdk::driver) fn observe(_path: &Path) -> Result<Self, RuntimeFailure> {
        Err(crate::sdk::failure::unsupported(
            "this execution host platform",
        ))
    }

    pub(in crate::sdk::driver) fn matches(&self, _current: &Self) -> Result<bool, RuntimeFailure> {
        Err(crate::sdk::failure::unsupported(
            "this execution host platform",
        ))
    }

    pub(in crate::sdk::driver) fn verify_unchanged(&self) -> Result<bool, RuntimeFailure> {
        Err(crate::sdk::failure::unsupported(
            "this execution host platform",
        ))
    }
}

/// Complete logical attachment identity required to match across resume.
#[derive(Clone)]
pub(in crate::sdk::driver) struct RegisteredAttachmentIdentity {
    pub(in crate::sdk::driver) plan: PreflightPlan,
    pub(in crate::sdk::driver) access_policy: SessionAccessPolicy,
    pub(in crate::sdk::driver) profile: ClaudeAgentSdkSessionProfile,
    pub(in crate::sdk::driver) mcp_servers: Vec<ClaudeAgentSdkMcpServer>,
    pub(in crate::sdk::driver) selection: RegisteredToolSelection,
    pub(in crate::sdk::driver) limits: RegisteredToolLimits,
}

/// Verified predecessor retirement record held in bounded process-local state.
pub(in crate::sdk::driver) struct RetiredRegisteredSession {
    pub(in crate::sdk::driver) issuer: HostIssuerIdentity,
    pub(in crate::sdk::driver) binding: SessionResumeBinding,
    pub(in crate::sdk::driver) attachment: RegisteredAttachmentIdentity,
    pub(in crate::sdk::driver) root: RootIdentity,
    pub(in crate::sdk::driver) predecessor_generation: RegisteredToolLeaseGeneration,
}

/// Live opt-in registered-resume state attached to one open session handle.
pub(in crate::sdk) struct RegisteredResumeSessionState {
    pub(in crate::sdk::driver) issuer: HostIssuerIdentity,
    pub(in crate::sdk::driver) attachment: RegisteredAttachmentIdentity,
    pub(in crate::sdk::driver) root: RootIdentity,
    pub(in crate::sdk::driver) generation: RegisteredToolLeaseGeneration,
    pub(in crate::sdk::driver) active_guard: Option<ActiveSessionGuard>,
}

/// Pre-acquisition retirement claim held across successor open.
///
/// Dropping this guard before transferring `active_guard` to a live session
/// handle clears the active slot without restoring the retired record, so a
/// failed resume can never be replayed.
pub(in crate::sdk::driver) struct ClaimedRetirement {
    pub(in crate::sdk::driver) predecessor_generation: RegisteredToolLeaseGeneration,
    pub(in crate::sdk::driver) predecessor_root: RootIdentity,
    pub(in crate::sdk::driver) active_guard: ActiveSessionGuard,
}

/// RAII token tracking one active opt-in registered session.
///
/// Dropping without calling [`retire_verified`] clears the active slot without
/// issuing any retirement record.
pub(in crate::sdk) struct ActiveSessionGuard {
    token: Option<u64>,
}

impl ActiveSessionGuard {
    const fn new(token: u64) -> Self {
        Self { token: Some(token) }
    }

    fn take_token(&mut self) -> Option<u64> {
        self.token.take()
    }
}

impl Drop for ActiveSessionGuard {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            let mut store = REGISTRY.lock_unpoisoned();
            store.remove_active(token);
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
struct SlotKey {
    bridge_ptr: usize,
    execution_host_id: ExecutionHostId,
    provider_session_ref: SessionRef,
}

struct ActiveEntry {
    token: u64,
    key: SlotKey,
    bridge: Weak<dyn RegisteredToolBridgeHostService>,
}

enum SlotEntry {
    Retired(Box<RetiredRegisteredSession>),
    Consumed {
        bridge: Weak<dyn RegisteredToolBridgeHostService>,
    },
}

struct SlotRecord {
    key: SlotKey,
    entry: SlotEntry,
}

struct RegisteredResumeStore {
    next_token: u64,
    active: Vec<ActiveEntry>,
    slots: VecDeque<SlotRecord>,
}

impl RegisteredResumeStore {
    const fn new() -> Self {
        Self {
            next_token: 1,
            active: Vec::new(),
            slots: VecDeque::new(),
        }
    }

    fn prune_dead(&mut self) {
        self.active.retain(|entry| entry.bridge.upgrade().is_some());
        self.slots.retain(|record| match &record.entry {
            SlotEntry::Retired(retired) => retired.issuer.is_alive(),
            SlotEntry::Consumed { bridge } => bridge.upgrade().is_some(),
        });
    }

    fn remove_active(&mut self, token: u64) {
        self.active.retain(|entry| entry.token != token);
    }

    fn remove_slot(&mut self, key: &SlotKey) {
        self.slots.retain(|record| &record.key != key);
    }

    fn allocate_token(&mut self) -> u64 {
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1).max(1);
        token
    }

    fn push_slot(&mut self, key: SlotKey, entry: SlotEntry) {
        self.remove_slot(&key);
        while self.slots.len() >= MAX_RETIREMENT_SLOTS {
            self.slots.pop_front();
        }
        self.slots.push_back(SlotRecord { key, entry });
    }
}

static REGISTRY: LazyLock<Mutex<RegisteredResumeStore>> =
    LazyLock::new(|| Mutex::new(RegisteredResumeStore::new()));

/// Registers one live seed session after its first turn confirms a provider
/// conversation identity.
pub(in crate::sdk::driver) fn register_active_seed(
    issuer: &HostIssuerIdentity,
    provider_session_ref: &SessionRef,
) -> Result<ActiveSessionGuard, RuntimeFailure> {
    let mut store = REGISTRY.lock_unpoisoned();
    store.prune_dead();
    let key = issuer.slot_key(provider_session_ref);
    if store.active.len() >= MAX_ACTIVE_SESSIONS {
        return Err(failure(
            "swallowtail.claude-agent.sdk.registered_resume_capacity_exceeded",
            "Claude Agent SDK registered-tool resume tracking reached its active session bound",
        ));
    }
    // A fresh seed supersedes any prior retired/consumed record for the same
    // key on this host.
    store.remove_slot(&key);
    let token = store.allocate_token();
    store.active.push(ActiveEntry {
        token,
        key,
        bridge: Weak::clone(&issuer.bridge),
    });
    Ok(ActiveSessionGuard::new(token))
}

/// Records verified retirement evidence after a clean predecessor close.
pub(in crate::sdk::driver) fn retire_verified(
    mut guard: ActiveSessionGuard,
    retired: RetiredRegisteredSession,
) {
    let mut store = REGISTRY.lock_unpoisoned();
    if let Some(token) = guard.take_token() {
        store.remove_active(token);
    }
    store.prune_dead();
    if !retired.issuer.is_alive() {
        return;
    }
    let key = retired
        .issuer
        .slot_key(retired.binding.provider_session_ref());
    store.push_slot(key, SlotEntry::Retired(Box::new(retired)));
}

/// Atomically verifies and consumes a single-use retirement record for one
/// successor resume attempt.
pub(in crate::sdk::driver) fn claim_for_resume(
    issuer: &HostIssuerIdentity,
    binding: &SessionResumeBinding,
    attachment: &RegisteredAttachmentIdentity,
) -> Result<ClaimedRetirement, RuntimeFailure> {
    let mut store = REGISTRY.lock_unpoisoned();
    store.prune_dead();
    let key = issuer.slot_key(binding.provider_session_ref());
    if store.active.iter().any(|entry| entry.key == key) {
        return Err(failure(
            "swallowtail.claude-agent.sdk.registered_resume_predecessor_active",
            "Claude Agent SDK registered-tool predecessor session is still active",
        ));
    }
    let Some(position) = store.slots.iter().position(|record| record.key == key) else {
        return Err(failure(
            "swallowtail.claude-agent.sdk.registered_resume_retirement_missing",
            "Claude Agent SDK registered-tool resume requires verified same-host predecessor retirement",
        ));
    };
    match &store.slots[position].entry {
        SlotEntry::Consumed { .. } => {
            return Err(failure(
                "swallowtail.claude-agent.sdk.registered_resume_replayed",
                "Claude Agent SDK registered-tool predecessor retirement was already consumed",
            ));
        }
        SlotEntry::Retired(retired) => {
            if !retired.issuer.matches(issuer) {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.registered_resume_host_mismatch",
                    "Claude Agent SDK registered-tool resume requires the same surviving host and workspace issuer",
                ));
            }
            if &retired.binding != binding {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.registered_resume_conversation_mismatch",
                    "Claude Agent SDK registered-tool resume binding does not match the retired conversation",
                ));
            }
            if retired.attachment.plan != attachment.plan {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.registered_resume_plan_mismatch",
                    "Claude Agent SDK registered-tool resume plan does not match the retired predecessor",
                ));
            }
            if retired.attachment.access_policy != attachment.access_policy
                || retired.attachment.profile != attachment.profile
                || retired.attachment.mcp_servers != attachment.mcp_servers
                || retired.attachment.limits != attachment.limits
            {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.registered_resume_policy_mismatch",
                    "Claude Agent SDK registered-tool resume policy does not match the retired predecessor",
                ));
            }
            if retired.attachment.selection != attachment.selection {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.registered_resume_definitions_mismatch",
                    "Claude Agent SDK registered-tool resume definitions do not match the retired predecessor",
                ));
            }
            if !retired.root.verify_unchanged().unwrap_or(false) {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.registered_resume_root_mismatch",
                    "Claude Agent SDK registered-tool resume root directory identity changed",
                ));
            }
            if store.active.len() >= MAX_ACTIVE_SESSIONS {
                return Err(failure(
                    "swallowtail.claude-agent.sdk.registered_resume_capacity_exceeded",
                    "Claude Agent SDK registered-tool resume tracking reached its active session bound",
                ));
            }
        }
    }
    let SlotEntry::Retired(retired) = std::mem::replace(
        &mut store.slots[position].entry,
        SlotEntry::Consumed {
            bridge: Weak::clone(&issuer.bridge),
        },
    ) else {
        unreachable!("verified retired entry above");
    };
    let token = store.allocate_token();
    store.active.push(ActiveEntry {
        token,
        key,
        bridge: Weak::clone(&issuer.bridge),
    });
    Ok(ClaimedRetirement {
        predecessor_generation: retired.predecessor_generation,
        predecessor_root: retired.root,
        active_guard: ActiveSessionGuard::new(token),
    })
}

fn root_unverifiable() -> RuntimeFailure {
    failure(
        "swallowtail.claude-agent.sdk.registered_resume_root_unverifiable",
        "Claude Agent SDK registered-tool resume could not verify the canonical working directory identity",
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "unit test proofs")]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use swallowtail_core::{HostServiceKind, InstanceRevision};
    use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
    use swallowtail_runtime::{
        EnvironmentRef, ExecutableRef, REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION,
        RegisteredServerId, RegisteredServerRevision, RegisteredToolAttachment,
        RegisteredToolBounds, RegisteredToolCall, RegisteredToolDeclaration,
        RegisteredToolDispatchContext, RegisteredToolDispatcher, RegisteredToolEffectPosture,
        RegisteredToolExecutionKind, RegisteredToolId, RegisteredToolLocalName,
        RegisteredToolNamespace, RegisteredToolOutcome, RegisteredToolProtocolVersion,
        RegisteredToolProxyRecipe, RegisteredToolRetryPosture, RegisteredToolSchema,
        RegisteredToolSchemaDialect, RegisteredToolSchemaDigest, RegisteredToolSchemaDocument,
        RegisteredToolSchemaMediaType, RegisteredToolSchemaNamespace, RegisteredToolSnapshot,
        RegisteredToolSnapshotInput, RegisteredToolSource, RegisteredToolSourceId,
        RegisteredToolTransport, RegisteredToolTransportSupport, WorkingResourceRef,
    };
    use swallowtail_testkit::ScratchDir;

    static REGISTRY_TEST_LOCK: Mutex<()> = Mutex::new(());

    struct NoopDispatcher;
    impl RegisteredToolDispatcher for NoopDispatcher {
        fn dispatch(
            &self,
            _call: RegisteredToolCall,
            _context: RegisteredToolDispatchContext,
        ) -> swallowtail_runtime::BoxFuture<'_, Result<RegisteredToolOutcome, RuntimeFailure>>
        {
            Box::pin(std::future::ready(Err(failure("test.noop", "noop"))))
        }
    }

    fn test_attachment(
        host: &ExecutionHostId,
    ) -> (
        RegisteredAttachmentIdentity,
        WorkingResourceRef,
        SessionAccessPolicy,
    ) {
        let prepared = crate::sdk_support::prepared_session(host.clone());
        let working_resource = prepared.request().working_resource().unwrap().clone();
        let access_policy = prepared.request().access_policy().clone();
        let tool = RegisteredToolId::new(
            RegisteredToolNamespace::new("desktop").unwrap(),
            RegisteredToolLocalName::new("reconcile").unwrap(),
        );
        let schema = RegisteredToolSchema::new(
            RegisteredToolSchemaNamespace::new("desktop/reconcile").unwrap(),
            RegisteredToolSchemaMediaType::new("application/json").unwrap(),
            RegisteredToolSchemaDialect::new("https://json-schema.org/draft/2020-12/schema")
                .unwrap(),
            RegisteredServerRevision::new("rev-1").unwrap(),
            RegisteredToolSchemaDigest::new("sha256:input").unwrap(),
            RegisteredToolSchemaDocument::new(r#"{"type":"object"}"#).unwrap(),
        );
        let executable = ExecutableRef::new("fixture.courier").unwrap();
        let environment = EnvironmentRef::new("fixture.env").unwrap();
        let bounds = RegisteredToolBounds::ceiling();
        let snapshot = Arc::new(
            RegisteredToolSnapshot::new(RegisteredToolSnapshotInput {
                server_id: RegisteredServerId::new("desktop-server").unwrap(),
                revision: RegisteredServerRevision::new("rev-1").unwrap(),
                execution_host_id: host.clone(),
                declarations: vec![
                    RegisteredToolDeclaration::new(
                        tool.clone(),
                        RegisteredToolExecutionKind::Mcp,
                        schema.clone(),
                        schema,
                        RegisteredToolEffectPosture::ReadOnly,
                        RegisteredToolRetryPosture::ConsumerRetryable,
                        bounds,
                    )
                    .unwrap(),
                ],
                transports: vec![
                    RegisteredToolTransportSupport::new(
                        RegisteredToolTransport::PrivateLoopbackHttp,
                        [RegisteredToolProtocolVersion::new(
                            REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION,
                        )
                        .unwrap()],
                    )
                    .unwrap(),
                ],
                required_services: BTreeSet::from([HostServiceKind::Process]),
                credential_references: Vec::new(),
                executable_recipes: vec![executable.clone()],
                environment_recipes: vec![environment.clone()],
                bounds,
                source: RegisteredToolSource::new(
                    RegisteredToolSourceId::new("fixture-source").unwrap(),
                    swallowtail_runtime::MonotonicInstant::from_ticks(1),
                ),
            })
            .unwrap(),
        );
        let selection = RegisteredToolSelection::new(
            snapshot,
            [tool],
            RegisteredToolTransport::PrivateLoopbackHttp,
            RegisteredToolProtocolVersion::new(REGISTERED_TOOL_CONFORMANCE_PROTOCOL_VERSION)
                .unwrap(),
        )
        .unwrap()
        .with_proxy_recipe(
            RegisteredToolProxyRecipe::new(
                executable,
                environment,
                swallowtail_runtime::REGISTERED_TOOL_PROXY_WIRE_TAG,
            )
            .unwrap(),
        );
        assert_eq!(
            selection.attachment(),
            RegisteredToolAttachment::MediatedStdioProxy
        );
        let attachment = RegisteredAttachmentIdentity {
            plan: prepared.plan().clone(),
            access_policy: access_policy.clone(),
            profile: ClaudeAgentSdkSessionProfile::read_only()
                .with_persist_session(true)
                .with_same_host_registered_tool_resume(),
            mcp_servers: Vec::new(),
            selection,
            limits: RegisteredToolLimits::ceiling(),
        };
        (attachment, working_resource, access_policy)
    }

    #[test]
    fn retirement_store_evicts_oldest_slot_fifo_and_fails_closed() {
        let _serial = REGISTRY_TEST_LOCK.lock().unwrap();
        let scratch = ScratchDir::new("registered-resume-fifo");
        let root_path = scratch.path().join("workspace");
        std::fs::create_dir(&root_path).unwrap();
        let host = ExecutionHostId::new("test.registered-resume.fifo").unwrap();
        let (attachment, working_resource, access_policy) = test_attachment(&host);
        let local = LocalProcessHost::builder(LocalProcessLimits::default())
            .with_registered_tool_dispatcher(Arc::new(NoopDispatcher))
            .build_services(host.clone());
        let services = local.services().clone();
        let issuer = HostIssuerIdentity::from_services(&host, &services).unwrap();

        let mut bindings = Vec::new();
        for index in 0..=MAX_RETIREMENT_SLOTS {
            let session_ref = SessionRef::new(format!("fifo-session-{index}")).unwrap();
            let binding = SessionResumeBinding::new(
                &attachment.plan,
                session_ref.clone(),
                working_resource.clone(),
                access_policy.clone(),
            );
            let guard = register_active_seed(&issuer, &session_ref).unwrap();
            retire_verified(
                guard,
                RetiredRegisteredSession {
                    issuer: HostIssuerIdentity::from_services(&host, &services).unwrap(),
                    binding: binding.clone(),
                    attachment: attachment.clone(),
                    root: RootIdentity::observe(&root_path).unwrap(),
                    predecessor_generation: RegisteredToolLeaseGeneration::new((index as u64) + 1)
                        .unwrap(),
                },
            );
            bindings.push(binding);
        }

        // The oldest slot (index 0) was evicted and must fail closed as missing.
        let evicted = claim_for_resume(&issuer, &bindings[0], &attachment)
            .err()
            .expect("evicted slot must fail closed");
        assert_eq!(
            evicted.diagnostic().code(),
            "swallowtail.claude-agent.sdk.registered_resume_retirement_missing"
        );

        // The newest slot remains claimable once and then refuses replay.
        let latest = &bindings[MAX_RETIREMENT_SLOTS];
        let claimed = claim_for_resume(&issuer, latest, &attachment)
            .expect("latest slot within bound is claimable");
        drop(claimed);
        let replayed = claim_for_resume(&issuer, latest, &attachment)
            .err()
            .expect("consumed slot refuses replay");
        assert_eq!(
            replayed.diagnostic().code(),
            "swallowtail.claude-agent.sdk.registered_resume_replayed"
        );
    }

    #[test]
    fn active_session_tracking_enforces_upper_bound_and_releases_on_drop() {
        let _serial = REGISTRY_TEST_LOCK.lock().unwrap();
        let host = ExecutionHostId::new("test.registered-resume.active-bound").unwrap();
        let local = LocalProcessHost::builder(LocalProcessLimits::default())
            .with_registered_tool_dispatcher(Arc::new(NoopDispatcher))
            .build_services(host.clone());
        let issuer = HostIssuerIdentity::from_services(&host, local.services()).unwrap();

        let mut guards = Vec::new();
        for index in 0..MAX_ACTIVE_SESSIONS {
            let session_ref = SessionRef::new(format!("active-bound-{index}")).unwrap();
            guards.push(register_active_seed(&issuer, &session_ref).unwrap());
        }
        let overflow =
            register_active_seed(&issuer, &SessionRef::new("active-bound-overflow").unwrap())
                .err()
                .expect("exceeding active bound must fail closed");
        assert_eq!(
            overflow.diagnostic().code(),
            "swallowtail.claude-agent.sdk.registered_resume_capacity_exceeded"
        );

        // Dropping one active guard restores capacity for one new entry.
        guards.pop();
        let recovered =
            register_active_seed(&issuer, &SessionRef::new("active-bound-recovered").unwrap())
                .expect("dropping a guard frees active capacity");
        drop(recovered);
        drop(guards);
    }

    #[test]
    fn claim_for_resume_does_not_consume_on_plan_or_conversation_mismatch() {
        let _serial = REGISTRY_TEST_LOCK.lock().unwrap();
        let scratch = ScratchDir::new("registered-resume-non-consuming");
        let root_path = scratch.path().join("workspace");
        std::fs::create_dir(&root_path).unwrap();
        let host = ExecutionHostId::new("test.registered-resume.non-consuming").unwrap();
        let (mut attachment, working_resource, access_policy) = test_attachment(&host);
        let pair =
            crate::sdk::ClaudeAgentSdkPackageNativePair::from_package_version("0.3.337").unwrap();
        let prepare = |input| {
            crate::sdk::prepare_claude_agent_sdk_session(
                input,
                swallowtail_runtime::SessionOptions::default(),
            )
            .unwrap()
        };
        let input = || crate::sdk_support::preparation(host.clone()).with_package_native_pair(pair);
        attachment.plan = prepare(input()).plan().clone();
        let local = LocalProcessHost::builder(LocalProcessLimits::default())
            .with_registered_tool_dispatcher(Arc::new(NoopDispatcher))
            .build_services(host.clone());
        let services = local.services().clone();
        let issuer = HostIssuerIdentity::from_services(&host, &services).unwrap();

        let session_ref = SessionRef::new("non-consuming-session").unwrap();
        let binding = SessionResumeBinding::new(
            &attachment.plan,
            session_ref.clone(),
            working_resource.clone(),
            access_policy.clone(),
        );
        let guard = register_active_seed(&issuer, &session_ref).unwrap();
        retire_verified(
            guard,
            RetiredRegisteredSession {
                issuer: HostIssuerIdentity::from_services(&host, &services).unwrap(),
                binding: binding.clone(),
                attachment: attachment.clone(),
                root: RootIdentity::observe(&root_path).unwrap(),
                predecessor_generation: RegisteredToolLeaseGeneration::new(1).unwrap(),
            },
        );

        let mut alt_prep = input();
        alt_prep.instance_revision = InstanceRevision::new("rev-other").unwrap();
        let alt_prepared = prepare(alt_prep);
        let alt_binding = SessionResumeBinding::new(
            alt_prepared.plan(),
            session_ref,
            working_resource,
            access_policy,
        );
        assert_ne!(alt_binding, binding);
        let conv_err = claim_for_resume(&issuer, &alt_binding, &attachment)
            .err()
            .expect("independent binding for same session ref must fail");
        assert_eq!(
            conv_err.diagnostic().code(),
            "swallowtail.claude-agent.sdk.registered_resume_conversation_mismatch"
        );

        // The genuine issued binding cannot adopt an incremental-text plan
        // for the same package/native pair after the predecessor retired.
        let incremental = prepare(input().with_incremental_text());
        for prepared in [alt_prepared, incremental] {
            let mut alt_attachment = attachment.clone();
            alt_attachment.plan = prepared.plan().clone();
            let plan_err = claim_for_resume(&issuer, &binding, &alt_attachment)
                .err()
                .expect("drifted plan must fail");
            assert_eq!(
                plan_err.diagnostic().code(),
                "swallowtail.claude-agent.sdk.registered_resume_plan_mismatch"
            );
        }

        // The rejected attempts did not consume the retired record.
        let claimed = claim_for_resume(&issuer, &binding, &attachment)
            .expect("legitimate binding still claims after mismatches");
        drop(claimed);
    }
}
