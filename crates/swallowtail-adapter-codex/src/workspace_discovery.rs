//! Read-only discovery on an already isolated, exact-version app-server.

use crate::rpc::{RpcConnection, failure};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use swallowtail_core::{ExecutionHostId, InterfaceVersionBinding};
use swallowtail_runtime::{
    Deadline, DeadlineBound, ResourceLease, RuntimeFailure, ScopeId, WorkingResourceRef,
    validate_session_resource_lease,
};

mod files;
mod native_context;
mod protocol;

pub(crate) use native_context::AttachedCheckout;
pub use native_context::{
    CodexNativeDiscoveryEvidence, CodexNativeDiscoveryRequest, CodexNativeSkillEvidence,
};

#[cfg(test)]
#[path = "../tests/workspace_discovery/approved_references.rs"]
pub(crate) mod approved_references;

use files::WorkspaceFiles;

const VERSION: &str = "0.179.0";
const MAX_SKILLS: usize = 32;
const MAX_REFERENCES: usize = 128;

pub(crate) enum SkillLocation {
    Repository,
    SystemLink,
    /// A repository directory or one link whose lexical target is a directory
    /// anywhere in the checkout.
    Checkout,
}

/// A host selection, independent of the rows supplied by the server.
pub(crate) struct SelectedSkill<'a> {
    pub(crate) name: &'a str,
    pub(crate) location: SkillLocation,
    pub(crate) references: &'a [&'a Path],
}

/// Startup inputs approved independently of provider responses. The caller
/// must own an isolated local connection with controlled startup layers and
/// hold the lease and repository stable across checks and use.
pub(crate) struct WorkspaceBinding<'a> {
    pub(crate) host: &'a ExecutionHostId,
    pub(crate) version: &'a InterfaceVersionBinding,
    pub(crate) scope: &'a ScopeId,
    pub(crate) resource: &'a WorkingResourceRef,
    pub(crate) lease: &'a ResourceLease,
    pub(crate) root: &'a Path,
    pub(crate) cwd: &'a Path,
    pub(crate) skills: &'a [SelectedSkill<'a>],
    pub(crate) reviewed_config: &'a Value,
}

impl<'a> WorkspaceBinding<'a> {
    const fn files(&self) -> FileScope<'a> {
        FileScope {
            lease: self.lease,
            root: self.root,
            cwd: self.cwd,
            skills: self.skills,
        }
    }
}

/// Leased paths whose files one capture may read.
struct FileScope<'a> {
    lease: &'a ResourceLease,
    root: &'a Path,
    cwd: &'a Path,
    skills: &'a [SelectedSkill<'a>],
}

pub(crate) struct WorkspaceDiscovery<'a> {
    connection: &'a RpcConnection,
    binding: WorkspaceBinding<'a>,
    snapshot: Snapshot,
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    generation: u64,
    files: WorkspaceFiles,
    descriptions: BTreeMap<String, protocol::SkillDescription>,
}

impl<'a> WorkspaceDiscovery<'a> {
    pub(crate) async fn discover(
        connection: &'a RpcConnection,
        binding: WorkspaceBinding<'a>,
        deadline: Deadline,
    ) -> Result<Self, RuntimeFailure> {
        if binding.version.axis().as_str() != crate::CODEX_CLI_AXIS
            || binding.version.version().as_str() != VERSION
        {
            return Err(failure(
                "swallowtail.codex.workspace_discovery.version",
                "Workspace discovery requires the pinned Codex app-server version",
            ));
        }
        connection.services().require_execution_host(binding.host)?;
        validate_session_resource_lease(
            binding.scope,
            &crate::codex_bounded_workspace_access_policy(),
            binding.resource,
            binding.lease,
        )?;
        let root = binding.lease.filesystem().ok_or_else(path_refused)?;
        if binding.root.as_os_str() != root.as_driver_value() {
            return Err(path_refused());
        }
        let snapshot = Self::capture(connection, &binding, deadline, None).await?;
        Ok(Self {
            connection,
            binding,
            snapshot,
        })
    }

    /// Recheck the same lease, paths, references and provider evidence for
    /// use or resume. Accept thread provenance only when it matches this
    /// snapshot. The caller owns the lifetime of the connection and thread.
    pub(crate) async fn revalidate(
        &self,
        deadline: Deadline,
        thread_evidence: Option<&Value>,
    ) -> Result<(), RuntimeFailure> {
        self.check_generation()?;
        let current = Self::capture(
            self.connection,
            &self.binding,
            deadline,
            Some(&self.snapshot.files),
        )
        .await?;
        if current != self.snapshot {
            return Err(stale());
        }
        if let Some(thread) = thread_evidence {
            protocol::check_instruction_sources(&self.binding, &current.files, thread)?;
        }
        self.check_generation()
    }

    fn check_generation(&self) -> Result<(), RuntimeFailure> {
        if self.connection.skills_generation() != Some(self.snapshot.generation) {
            return Err(stale());
        }
        Ok(())
    }

    async fn capture(
        connection: &RpcConnection,
        binding: &WorkspaceBinding<'_>,
        deadline: Deadline,
        expected: Option<&WorkspaceFiles>,
    ) -> Result<Snapshot, RuntimeFailure> {
        let time = connection.services().time().ok_or_else(deadline_refused)?;
        let bound = DeadlineBound::new(time.clone(), deadline);
        if bound.expired() {
            return Err(deadline_refused());
        }
        let result = bound
            .run(Self::capture_inner(connection, binding, expected, &bound))
            .await
            .ok_or_else(deadline_refused)?;
        if bound.expired() {
            return Err(deadline_refused());
        }
        result
    }

    async fn capture_inner(
        connection: &RpcConnection,
        binding: &WorkspaceBinding<'_>,
        expected: Option<&WorkspaceFiles>,
        deadline: &DeadlineBound,
    ) -> Result<Snapshot, RuntimeFailure> {
        let generation = connection.skills_generation().ok_or_else(stale)?;
        let before = files::capture(connection.services(), &binding.files()).await?;
        if expected.is_some_and(|expected| expected != &before) {
            return Err(stale());
        }
        if deadline.expired() {
            return Err(deadline_refused());
        }
        let config = connection
            .request("config/read", json!({"cwd": binding.cwd}))
            .await?;
        protocol::check_config(binding.reviewed_config, &config, before.instruction_bytes)?;
        if deadline.expired() {
            return Err(deadline_refused());
        }
        let list = connection
            .request(
                "skills/list",
                json!({"cwds": [binding.cwd], "forceReload": true}),
            )
            .await?;
        let descriptions = protocol::check_list(binding.cwd, &before.descriptors, &list)?;
        let after = files::capture(connection.services(), &binding.files()).await?;
        if Some(generation) != connection.skills_generation() || before != after {
            return Err(stale());
        }
        Ok(Snapshot {
            generation,
            files: after,
            descriptions,
        })
    }
}

pub(crate) fn stale() -> RuntimeFailure {
    failure(
        "swallowtail.codex.workspace_discovery.stale",
        "Codex workspace evidence changed or was invalidated",
    )
}

fn path_refused() -> RuntimeFailure {
    failure(
        "swallowtail.codex.workspace_discovery.path",
        "Codex workspace path or leased file could not be verified",
    )
}

fn skill_metadata_refused() -> RuntimeFailure {
    failure(
        "swallowtail.codex.workspace_discovery.skill_metadata",
        "Codex workspace discovery requires descriptor-only skills without tool dependencies",
    )
}

pub(crate) fn deadline_refused() -> RuntimeFailure {
    failure(
        "swallowtail.codex.workspace_discovery.deadline",
        "Codex workspace discovery requires an unexpired host deadline",
    )
}
