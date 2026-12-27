//! Opt-in discovery evidence for an attached signed-in trusted project.
//!
//! The launch is ambient, so these checks compare only settings that decide
//! which project context Codex loads. See Contract 013.

use super::protocol::{
    SkillDescription, check_row_metadata, default_root_markers, describe, empty_array,
    list_refused, path_matches,
};
use super::{FileScope, SelectedSkill, SkillLocation, files, path_refused, stale};
use crate::rpc::{RpcConnection, failure};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use swallowtail_runtime::{Deadline, HostServices, ResourceLease, RuntimeFailure};

const MAX_LISTED_SKILLS: usize = 1024;

/// Selects what to verify through opt-in native Codex discovery.
///
/// Project instructions are always checked. Skills are checked only when the
/// host names them.
#[derive(Clone, Debug)]
pub struct CodexNativeDiscoveryRequest {
    deadline: Deadline,
    skills: Vec<SkillSelection>,
}

#[derive(Clone, Debug)]
struct SkillSelection {
    name: String,
    references: Vec<PathBuf>,
}

impl CodexNativeDiscoveryRequest {
    /// Creates a request that verifies project instructions by `deadline`.
    #[must_use]
    pub const fn new(deadline: Deadline) -> Self {
        Self {
            deadline,
            skills: Vec::new(),
        }
    }

    /// Selects the skill at `.agents/skills/<name>` in the checkout.
    ///
    /// The entry is a directory or one link whose lexical target is a
    /// directory in the same checkout. `references` are files relative to the
    /// skill directory that the host approves for a bounded read. Discovery
    /// refuses invalid values.
    #[must_use]
    pub fn with_skill<P: Into<PathBuf>>(
        mut self,
        name: impl Into<String>,
        references: impl IntoIterator<Item = P>,
    ) -> Self {
        self.skills.push(SkillSelection {
            name: name.into(),
            references: references.into_iter().map(Into::into).collect(),
        });
        self
    }

    pub(crate) const fn deadline(&self) -> Deadline {
        self.deadline
    }
}

/// Instruction and skill discovery observed on one attached Codex session.
///
/// Paths are relative to the checkout. The evidence shows what Codex reported
/// and which leased files matched at that moment. It proves neither prompt
/// delivery nor skill use, and it grants no authority.
#[derive(Clone)]
pub struct CodexNativeDiscoveryEvidence {
    connection: Weak<RpcConnection>,
    request: CodexNativeDiscoveryRequest,
    snapshot: Arc<Snapshot>,
    instruction_sources: Vec<PathBuf>,
    skills: Vec<CodexNativeSkillEvidence>,
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    generation: u64,
    files: files::WorkspaceFiles,
    descriptions: BTreeMap<String, SkillDescription>,
    unselected_skills: usize,
    outside_instruction_source: bool,
}

impl CodexNativeDiscoveryEvidence {
    /// Returns the checkout instruction files the thread reported loading at
    /// attachment, in load order.
    #[must_use]
    pub fn instruction_sources(&self) -> &[PathBuf] {
        &self.instruction_sources
    }

    /// Reports whether the thread also reported one instruction file at an
    /// absolute path outside the checkout. Its path and any user or other
    /// provenance are withheld.
    #[must_use]
    pub fn outside_instruction_source_observed(&self) -> bool {
        self.snapshot.outside_instruction_source
    }

    /// Returns the selected skills that Codex listed as enabled, in request
    /// order.
    #[must_use]
    pub fn skills(&self) -> &[CodexNativeSkillEvidence] {
        &self.skills
    }

    /// Returns how many other skills Codex listed, without identifying them.
    #[must_use]
    pub fn unselected_skill_count(&self) -> usize {
        self.snapshot.unselected_skills
    }

    /// Always returns `false`: discovery never shows that a model received
    /// the instructions, invoked a skill or read a reference.
    #[must_use]
    pub const fn model_invocation_verified(&self) -> bool {
        false
    }

    pub(crate) const fn request(&self) -> &CodexNativeDiscoveryRequest {
        &self.request
    }

    pub(crate) fn is_current_on(&self, connection: &Arc<RpcConnection>) -> bool {
        Weak::ptr_eq(&self.connection, &Arc::downgrade(connection))
            && connection.skills_generation() == Some(self.snapshot.generation)
    }
}

impl fmt::Debug for CodexNativeDiscoveryEvidence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CodexNativeDiscoveryEvidence")
            .field("instruction_sources", &self.instruction_sources)
            .field("skills", &self.skills)
            .field("unselected_skill_count", &self.unselected_skill_count())
            .finish_non_exhaustive()
    }
}

/// One selected skill that Codex listed as enabled for the checkout.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexNativeSkillEvidence {
    name: String,
    descriptor: PathBuf,
    references: Vec<PathBuf>,
}

impl CodexNativeSkillEvidence {
    /// Returns the selected skill name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the canonical `SKILL.md` path relative to the checkout.
    #[must_use]
    pub fn descriptor(&self) -> &Path {
        &self.descriptor
    }

    /// Returns the canonical selected reference files relative to the
    /// checkout. The host verified the files. Codex reported nothing about
    /// them.
    #[must_use]
    pub fn references(&self) -> &[PathBuf] {
        &self.references
    }
}

/// The live connection, lease and thread provenance of an attached session.
pub(crate) struct AttachedCheckout<'a> {
    pub(crate) connection: &'a Arc<RpcConnection>,
    pub(crate) services: &'a HostServices,
    pub(crate) lease: &'a ResourceLease,
    pub(crate) root: &'a Path,
    pub(crate) instruction_sources: &'a Value,
}

impl AttachedCheckout<'_> {
    pub(crate) async fn capture(
        &self,
        request: &CodexNativeDiscoveryRequest,
        expected: Option<&CodexNativeDiscoveryEvidence>,
    ) -> Result<CodexNativeDiscoveryEvidence, RuntimeFailure> {
        let references: Vec<Vec<&Path>> = request
            .skills
            .iter()
            .map(|skill| skill.references.iter().map(PathBuf::as_path).collect())
            .collect();
        let skills: Vec<SelectedSkill<'_>> = request
            .skills
            .iter()
            .zip(&references)
            .map(|(skill, references)| SelectedSkill {
                name: &skill.name,
                location: SkillLocation::Checkout,
                references,
            })
            .collect();
        let scope = FileScope {
            lease: self.lease,
            root: self.root,
            cwd: self.root,
            skills: &skills,
        };

        let generation = self.connection.skills_generation().ok_or_else(stale)?;
        let before = files::capture(self.services, &scope).await?;
        if expected.is_some_and(|expected| expected.snapshot.files != before) {
            return Err(stale());
        }
        let config = self
            .connection
            .request(
                "config/read",
                json!({"includeLayers": false, "cwd": self.root}),
            )
            .await?;
        check_config(self.root, &config["config"], before.instruction_bytes)?;
        let outside_instruction_source = check_instruction_sources(
            self.root,
            &before.instruction_sources,
            self.instruction_sources,
        )?;
        let list = self
            .connection
            .request(
                "skills/list",
                json!({"cwds": [self.root], "forceReload": true}),
            )
            .await?;
        let (descriptions, unselected_skills) = check_list(self.root, &before.descriptors, &list)?;
        let after = files::capture(self.services, &scope).await?;
        if self.connection.skills_generation() != Some(generation) || before != after {
            return Err(stale());
        }
        let snapshot = Snapshot {
            generation,
            files: after,
            descriptions,
            unselected_skills,
            outside_instruction_source,
        };
        if expected.is_some_and(|expected| *expected.snapshot != snapshot) {
            return Err(stale());
        }
        self.evidence(request, snapshot)
    }

    fn evidence(
        &self,
        request: &CodexNativeDiscoveryRequest,
        snapshot: Snapshot,
    ) -> Result<CodexNativeDiscoveryEvidence, RuntimeFailure> {
        let relative = |path: &Path| {
            path.strip_prefix(self.root)
                .map(Path::to_owned)
                .map_err(|_| path_refused())
        };
        let instruction_sources = snapshot
            .files
            .instruction_sources
            .iter()
            .map(|path| relative(path))
            .collect::<Result<_, _>>()?;
        let skills = request
            .skills
            .iter()
            .map(|skill| {
                let descriptor = relative(
                    snapshot
                        .files
                        .descriptors
                        .get(&skill.name)
                        .ok_or_else(path_refused)?,
                )?;
                let references = skill
                    .references
                    .iter()
                    .map(|reference| descriptor.with_file_name(reference))
                    .collect();
                Ok(CodexNativeSkillEvidence {
                    name: skill.name.clone(),
                    descriptor,
                    references,
                })
            })
            .collect::<Result<_, RuntimeFailure>>()?;
        Ok(CodexNativeDiscoveryEvidence {
            connection: Arc::downgrade(self.connection),
            request: request.clone(),
            snapshot: Arc::new(snapshot),
            instruction_sources,
            skills,
        })
    }
}

fn check_config(root: &Path, config: &Value, instruction_bytes: u64) -> Result<(), RuntimeFailure> {
    let trusted = root
        .to_str()
        .is_some_and(|root| config["projects"][root]["trust_level"] == "trusted");
    if !trusted {
        return Err(failure(
            "swallowtail.codex.workspace_discovery.trust",
            "Codex did not report the leased checkout as a trusted project",
        ));
    }
    let fallbacks = &config["project_doc_fallback_filenames"];
    if !default_root_markers(&config["project_root_markers"])
        || !(fallbacks.is_null() || empty_array(fallbacks))
        || !config["project_doc_max_bytes"]
            .as_u64()
            .is_some_and(|limit| limit > 0 && instruction_bytes <= limit)
    {
        return Err(failure(
            "swallowtail.codex.workspace_discovery.config",
            "Codex project instruction settings are outside the verifiable profile",
        ));
    }
    Ok(())
}

/// Matches the reported sources to the leased root chain and returns whether
/// one leading file outside the checkout precedes it. A match observes only an
/// absolute outside path whose filename is `AGENTS.md` or
/// `AGENTS.override.md`; it does not prove user provenance.
fn check_instruction_sources(
    root: &Path,
    expected: &[PathBuf],
    reported: &Value,
) -> Result<bool, RuntimeFailure> {
    let refused = || {
        failure(
            "swallowtail.codex.workspace_discovery.instructions",
            "Codex thread instruction sources do not match the leased checkout",
        )
    };
    let reported = reported.as_array().ok_or_else(refused)?;
    let (outside, project) = match reported.split_first() {
        Some((first, rest)) if is_outside_instruction_file(root, first) => (true, rest),
        _ => (false, reported.as_slice()),
    };
    if project.len() == expected.len()
        && project
            .iter()
            .zip(expected)
            .all(|(value, path)| path_matches(value, path))
    {
        Ok(outside)
    } else {
        Err(refused())
    }
}

/// Recognizes one leading outside file by absolute path and instruction
/// filename only. It does not establish that the file belongs to the user or
/// attribute it to any other owner.
fn is_outside_instruction_file(root: &Path, value: &Value) -> bool {
    value.as_str().map(Path::new).is_some_and(|path| {
        path.is_absolute()
            && !path.starts_with(root)
            && [OsStr::new("AGENTS.md"), OsStr::new("AGENTS.override.md")]
                .iter()
                .any(|name| path.file_name() == Some(*name))
    })
}

fn check_list(
    cwd: &Path,
    descriptors: &BTreeMap<String, PathBuf>,
    result: &Value,
) -> Result<(BTreeMap<String, SkillDescription>, usize), RuntimeFailure> {
    let Some([entry]) = result["data"].as_array().map(Vec::as_slice) else {
        return Err(list_refused());
    };
    let rows = entry["skills"].as_array().ok_or_else(list_refused)?;
    if !path_matches(&entry["cwd"], cwd)
        || !empty_array(&entry["errors"])
        || rows.len() > MAX_LISTED_SKILLS
    {
        return Err(list_refused());
    }
    let mut descriptions = BTreeMap::new();
    let mut unselected = 0;
    for row in rows {
        let name = row["name"].as_str().ok_or_else(list_refused)?;
        let enabled = row["enabled"].as_bool().ok_or_else(list_refused)?;
        let Some(path) = descriptors.get(name) else {
            unselected += 1;
            continue;
        };
        // A repeated name leaves native selection by name ambiguous, whatever
        // the other row's scope or state.
        if rows.iter().filter(|other| other["name"] == name).count() > 1 {
            return Err(failure(
                "swallowtail.codex.workspace_discovery.skill_ambiguous",
                "Codex listed more than one skill with a selected name",
            ));
        }
        if row["scope"] != "repo" || !path_matches(&row["path"], path) {
            return Err(failure(
                "swallowtail.codex.workspace_discovery.skill_foreign",
                "Codex listed a selected skill from outside its leased canonical path",
            ));
        }
        if !enabled {
            return Err(failure(
                "swallowtail.codex.workspace_discovery.skill_disabled",
                "Codex listed a selected skill as disabled",
            ));
        }
        check_row_metadata(row)?;
        descriptions.insert(name.to_owned(), describe(row)?);
    }
    if descriptions.len() != descriptors.len() {
        return Err(failure(
            "swallowtail.codex.workspace_discovery.skill_missing",
            "Codex did not list a selected repository skill",
        ));
    }
    Ok((descriptions, unselected))
}
