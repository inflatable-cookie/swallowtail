//! Process-local proof of the host checks that would precede registered resume.

use super::{
    CountingDispatcher, OpenedRoute, open_route_with_workspace, schema_with_document,
    snapshot_with_input, start_registered_prompt, tool_id,
};
use crate::host_id;
use crate::sdk_support::{
    CleanupEvent, SdkFixtureHost, SdkScenario, cleanup_request, prepared_session,
};
use futures_executor::block_on;
use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use swallowtail_adapter_claude_agent::sdk::{
    ClaudeAgentSdkPreparedSession, ClaudeAgentSdkSessionProfile,
};
use swallowtail_core::{
    PreflightPlan, ResourceAccess, ResourceRepresentation, SessionAccessPolicy,
};
use swallowtail_host_local::{LocalHostServices, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, HostServices, InteractiveSessionHandle, RegisteredToolLimits,
    RegisteredToolSelection, RequestId, ResourceLease, RuntimeFailure, RuntimeTurnId, ScopeId,
    SessionResumeBinding, WorkingResourceRef, WorkingResourceService,
};
use swallowtail_testkit::{ScratchDir, ScriptedAdmissionPort};

struct Root {
    canonical: PathBuf,
    directory: File,
}

impl Root {
    fn observe(path: &Path) -> std::io::Result<Self> {
        let canonical = path.canonicalize()?;
        let directory = File::open(&canonical)?;
        if !directory.metadata()?.is_dir() {
            return Err(std::io::Error::from(std::io::ErrorKind::NotADirectory));
        }
        Ok(Self {
            canonical,
            directory,
        })
    }

    fn matches(&self, current: &Self) -> std::io::Result<bool> {
        let previous = self.directory.metadata()?;
        let current_metadata = current.directory.metadata()?;
        Ok(self.canonical == current.canonical
            && previous.dev() == current_metadata.dev()
            && previous.ino() == current_metadata.ino())
    }
}

/// Records the exact lease and directory from the real local resource port.
pub(in crate::claude_agent_sdk_driver) struct Workspace {
    host: Arc<LocalProcessHost>,
    path: PathBuf,
    issued: Arc<Mutex<Option<(ResourceLease, Root)>>>,
    released: Arc<Mutex<Option<ResourceLease>>>,
}

impl Workspace {
    fn new(reference: WorkingResourceRef, path: PathBuf) -> Self {
        let host = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_working_resource(reference, &path)
            .build();
        Self::observing(Arc::new(host), path)
    }

    pub(in crate::claude_agent_sdk_driver) fn observing(
        host: Arc<LocalProcessHost>,
        path: PathBuf,
    ) -> Self {
        Self {
            host,
            path,
            issued: Arc::default(),
            released: Arc::default(),
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(in crate::claude_agent_sdk_driver) fn assert_released(&self) {
        let issued = self.issued.lock().unwrap();
        let (lease, _) = issued.as_ref().expect("predecessor acquired resource");
        assert_eq!(self.released.lock().unwrap().as_ref(), Some(lease));
    }
}

impl WorkingResourceService for Workspace {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        let resolve = self.host.resolve(scope, reference, access, representation);
        let issued = Arc::clone(&self.issued);
        Box::pin(async move {
            let lease = resolve.await?;
            let path = lease.filesystem().expect("fixture has a filesystem lease");
            let root = Root::observe(Path::new(path.as_host_value())).expect("observe leased root");
            let previous = issued.lock().unwrap().replace((lease.clone(), root));
            assert!(previous.is_none(), "one workspace lease per predecessor");
            Ok(lease)
        })
    }

    fn create_temporary(
        &self,
        scope: ScopeId,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        self.host.create_temporary(scope, access, representation)
    }

    fn release(&self, lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        let release = self.host.release(lease.clone());
        let released = Arc::clone(&self.released);
        Box::pin(async move {
            let outcome = release.await;
            if matches!(
                outcome,
                CleanupOutcome::Clean | CleanupOutcome::NotApplicable
            ) {
                let previous = released.lock().unwrap().replace(lease);
                assert!(previous.is_none(), "one workspace release per predecessor");
            }
            outcome
        })
    }
}

#[derive(Clone)]
struct Attachment {
    plan: PreflightPlan,
    access: SessionAccessPolicy,
    profile: ClaudeAgentSdkSessionProfile,
    selection: RegisteredToolSelection,
    limits: RegisteredToolLimits,
}

impl Attachment {
    fn from_prepared(prepared: &ClaudeAgentSdkPreparedSession) -> Self {
        let registered = prepared.registered_tools().expect("registered tools");
        Self {
            plan: prepared.plan().clone(),
            access: prepared.request().access_policy().clone(),
            profile: prepared.session_profile(),
            selection: registered.selection().clone(),
            limits: registered.preparation().limits(),
        }
    }
}

// The durable binding carries no receipt, generation or callback approval.
#[derive(Clone)]
struct RetirementReceipt {
    witness: Arc<()>,
    generation: u64,
}

enum Retirement {
    Pending,
    Unconfirmed(CleanupOutcome),
    Joined(Arc<()>),
    Consumed,
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    CleanupPending,
    CleanupUnconfirmed,
    ReceiptMissing,
    ReceiptForeign,
    ReceiptReplayed,
    ConversationChanged,
    PlanChanged,
    PolicyChanged,
    DefinitionsChanged,
    WorkspaceLeaseReplaced,
    RootChanged,
}

struct Predecessor {
    binding: SessionResumeBinding,
    prepared: ClaudeAgentSdkPreparedSession,
    attachment: Attachment,
    workspace: Arc<Workspace>,
    local: LocalHostServices,
    services: HostServices,
    bridge_turn: RuntimeTurnId,
    generation: u64,
    opened: Option<OpenedRoute>,
    retirement: Retirement,
    _scratch: ScratchDir,
}

impl Predecessor {
    fn seed(fixture: SdkFixtureHost) -> Self {
        let scratch = ScratchDir::new("claude-registered-resume");
        let root = scratch.path().join("workspace");
        fs::create_dir(&root).unwrap();
        let host = host_id("claude-agent-sdk.fixture.registered-resume-prerequisites");
        let ordinary = prepared_session(host.clone());
        let reference = ordinary.request().working_resource().unwrap().clone();
        let workspace = Arc::new(Workspace::new(reference, root));
        let calls = Arc::new(AtomicUsize::new(0));
        let (mut opened, prepared) = open_route_with_workspace(
            host,
            Arc::new(CountingDispatcher {
                calls: Arc::clone(&calls),
            }),
            Arc::new(ScriptedAdmissionPort::current()),
            fixture,
            RegisteredToolLimits::ceiling(),
            ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true),
            Some(workspace.clone()),
        );
        start_registered_prompt(&mut opened, "seed", "Seed the synthetic session").decide(false);
        assert!(opened.fixture.forwarded_registered_results().is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let binding = opened
            .session
            .resume_binding()
            .expect("issued after seed")
            .clone();
        assert_eq!(
            opened.session.provider_session_ref(),
            Some(binding.provider_session_ref())
        );
        assert!(binding.matches_attachment(
            prepared.plan(),
            prepared.request().working_resource().unwrap(),
            prepared.request().access_policy(),
        ));
        {
            let inputs = opened.fixture.inputs();
            let open = inputs
                .iter()
                .find(|input| input["command"] == "open")
                .unwrap();
            let issued = workspace.issued.lock().unwrap();
            let (lease, _) = issued.as_ref().expect("host resolved the seed workspace");
            assert_eq!(Some(lease.reference()), binding.working_resource());
            assert_eq!(
                open["params"]["cwd"],
                lease.filesystem().unwrap().as_host_value()
            );
        }

        let bridge_turn = RuntimeTurnId::new(format!(
            "claude-agent-sdk:registered:{}",
            prepared.request().request_id().as_str()
        ))
        .unwrap();
        let observed = opened.local.operation_bridge_generations(&bridge_turn);
        let [("registered-tool", generation)] = observed.as_slice() else {
            panic!("expected one owned registered generation, got {observed:?}");
        };
        Self {
            binding,
            attachment: Attachment::from_prepared(&prepared),
            prepared,
            workspace,
            local: opened.local.clone(),
            services: opened.services.clone(),
            bridge_turn,
            generation: *generation,
            opened: Some(opened),
            retirement: Retirement::Pending,
            _scratch: scratch,
        }
    }

    fn retire(&mut self) -> Option<RetirementReceipt> {
        let opened = self.opened.take().expect("close the bound session once");
        let outcome = block_on(Box::new(opened.session).close(cleanup_request(), opened.services));
        let issued = self.workspace.issued.lock().unwrap();
        let released = self.workspace.released.lock().unwrap();
        let (lease, _) = issued.as_ref().expect("actual predecessor lease");
        if outcome != CleanupOutcome::Clean
            || !opened
                .fixture
                .cleanup_events()
                .contains(&CleanupEvent::ProcessWait)
            || opened.fixture.spawned_registered_courier().is_some()
            || !opened
                .local
                .operation_bridge_generations(&self.bridge_turn)
                .is_empty()
            || opened.local.registered_tool_lease_count() != 0
            || opened.local.operation_bridge_listener_count() != 0
            || released.as_ref() != Some(lease)
        {
            self.retirement = Retirement::Unconfirmed(outcome);
            return None;
        }
        let witness = Arc::new(());
        self.retirement = Retirement::Joined(witness.clone());
        Some(RetirementReceipt {
            witness,
            generation: self.generation,
        })
    }

    fn verify(
        &mut self,
        binding: &SessionResumeBinding,
        candidate: &Attachment,
        workspace: &Arc<Workspace>,
        receipt: Option<&RetirementReceipt>,
    ) -> Result<(), Refusal> {
        let witness = match &self.retirement {
            Retirement::Pending => return Err(Refusal::CleanupPending),
            Retirement::Unconfirmed(_) => return Err(Refusal::CleanupUnconfirmed),
            Retirement::Consumed => return Err(Refusal::ReceiptReplayed),
            Retirement::Joined(witness) => witness,
        };
        let receipt = receipt.ok_or(Refusal::ReceiptMissing)?;
        if !Arc::ptr_eq(witness, &receipt.witness) || receipt.generation != self.generation {
            return Err(Refusal::ReceiptForeign);
        }
        if &self.binding != binding {
            return Err(Refusal::ConversationChanged);
        }
        if self.attachment.plan != candidate.plan {
            return Err(Refusal::PlanChanged);
        }
        if self.attachment.access != candidate.access
            || self.attachment.profile != candidate.profile
            || self.attachment.limits != candidate.limits
        {
            return Err(Refusal::PolicyChanged);
        }
        if self.attachment.selection != candidate.selection {
            return Err(Refusal::DefinitionsChanged);
        }
        if !Arc::ptr_eq(&self.workspace, workspace) {
            return Err(Refusal::WorkspaceLeaseReplaced);
        }
        let issued = self.workspace.issued.lock().unwrap();
        let (_, previous) = issued.as_ref().expect("actual predecessor root");
        let same = Root::observe(&workspace.path).and_then(|current| previous.matches(&current));
        if !same.unwrap_or(false) {
            return Err(Refusal::RootChanged);
        }

        // This consumes only the fixture's retirement witness.
        self.retirement = Retirement::Consumed;
        Ok(())
    }

    fn assert_fresh_generation_unavailable(&self) {
        let successor = SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission);
        let services = self
            .services
            .clone()
            .with_process(Arc::new(successor.clone()))
            .with_credential(Arc::new(successor.clone()))
            .with_working_resource(Arc::new(successor.clone()));
        let request = RequestId::new("resume-prerequisites").unwrap();
        let turn = RuntimeTurnId::new(format!("claude-agent-sdk:registered:{}", request.as_str()))
            .unwrap();
        let resume = self
            .prepared
            .resume_session(request, self.binding.clone(), services)
            .expect("issued binding forms a resume request");
        let Err(error) = block_on(resume) else {
            panic!("the matching control must still refuse public resume");
        };
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.unsupported_input"
        );
        assert!(self.local.operation_bridge_generations(&turn).is_empty());
        assert_eq!(self.local.registered_tool_lease_count(), 0);
        assert_eq!(self.local.operation_bridge_listener_count(), 0);
        assert_eq!(successor.credential_acquisitions(), 0);
        assert_eq!(successor.resource_resolutions(), 0);
        assert!(successor.process_environment_refs().is_empty());
        assert!(successor.inputs().is_empty());
    }
}

fn fixture() -> SdkFixtureHost {
    SdkFixtureHost::new(SdkScenario::RegisteredToolAdmission).attesting_empty_owned_tree()
}

#[test]
fn registered_resume_prerequisites_refuse_pending_and_failed_cleanup() {
    let mut predecessor = Predecessor::seed(fixture().without_observable_exit());
    let binding = predecessor.binding.clone();
    let attachment = predecessor.attachment.clone();
    let workspace = predecessor.workspace.clone();
    assert_eq!(
        predecessor.verify(&binding, &attachment, &workspace, None),
        Err(Refusal::CleanupPending)
    );
    assert!(predecessor.retire().is_none());
    let Retirement::Unconfirmed(CleanupOutcome::Failed(diagnostic)) = &predecessor.retirement
    else {
        panic!("expected the host to report failed cleanup");
    };
    assert_eq!(
        diagnostic.code(),
        "swallowtail.claude-agent.sdk.close_root_unconfirmed"
    );
    assert_eq!(
        predecessor.verify(&binding, &attachment, &workspace, None),
        Err(Refusal::CleanupUnconfirmed)
    );
}

#[test]
fn registered_resume_prerequisites_bind_receipt_plan_workspace_and_definitions() {
    let mut predecessor = Predecessor::seed(fixture());
    let mut foreign = Predecessor::seed(fixture());
    let binding = predecessor.binding.clone();
    let attachment = predecessor.attachment.clone();
    let workspace = predecessor.workspace.clone();
    let retired = predecessor.retire().expect("joined predecessor");
    assert_eq!(
        binding, foreign.binding,
        "fixture bindings reuse the same labels"
    );
    let foreign = foreign.retire().expect("joined foreign session");
    assert_eq!(
        predecessor.verify(&binding, &attachment, &workspace, Some(&foreign)),
        Err(Refusal::ReceiptForeign)
    );
    assert_eq!(
        predecessor.verify(&binding, &attachment, &workspace, None),
        Err(Refusal::ReceiptMissing)
    );

    let replacement = Arc::new(Workspace::new(
        binding.working_resource().unwrap().clone(),
        workspace.path.clone(),
    ));
    assert_eq!(
        predecessor.verify(&binding, &attachment, &replacement, Some(&retired)),
        Err(Refusal::WorkspaceLeaseReplaced)
    );

    let mut candidate = attachment.clone();
    let selected = &attachment.selection;
    let recipe = selected.proxy_recipe().unwrap();
    let drift = snapshot_with_input(
        binding.execution_host_id(),
        recipe.executable().clone(),
        recipe.environment().clone(),
        schema_with_document("sha256:input", r#"{"type":"object","required":["new"]}"#),
    );
    candidate.selection = RegisteredToolSelection::new(
        Arc::new(drift),
        [tool_id()],
        selected.transport(),
        selected.protocol_version().clone(),
    )
    .unwrap()
    .with_proxy_recipe(recipe.clone());
    assert_eq!(selected.selected(), candidate.selection.selected());
    assert_eq!(
        selected.snapshot().revision(),
        candidate.selection.snapshot().revision()
    );
    assert_eq!(
        predecessor.verify(&binding, &candidate, &workspace, Some(&retired)),
        Err(Refusal::DefinitionsChanged)
    );
    candidate = attachment.clone();
    candidate.plan = prepared_session(host_id("claude-agent-sdk.fixture.other-plan"))
        .plan()
        .clone();
    assert_eq!(
        predecessor.verify(&binding, &candidate, &workspace, Some(&retired)),
        Err(Refusal::PlanChanged)
    );
    candidate = attachment.clone();
    candidate.profile = candidate.profile.with_persist_session(false);
    assert_eq!(
        predecessor.verify(&binding, &candidate, &workspace, Some(&retired)),
        Err(Refusal::PolicyChanged)
    );

    let moved = workspace.path.with_file_name("original");
    fs::rename(&workspace.path, &moved).unwrap();
    fs::create_dir(&workspace.path).unwrap();
    assert_eq!(
        predecessor.verify(&binding, &attachment, &workspace, Some(&retired)),
        Err(Refusal::RootChanged)
    );
    fs::remove_dir(&workspace.path).unwrap();
    fs::rename(moved, &workspace.path).unwrap();

    assert_eq!(
        predecessor.verify(&binding, &attachment, &workspace, Some(&retired)),
        Ok(())
    );
    predecessor.assert_fresh_generation_unavailable();
    assert_eq!(
        predecessor.verify(&binding, &attachment, &workspace, Some(&retired.clone())),
        Err(Refusal::ReceiptReplayed)
    );
}
