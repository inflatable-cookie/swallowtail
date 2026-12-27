use super::{WorkspaceBinding, WorkspaceFiles};
use crate::rpc::failure;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use swallowtail_runtime::RuntimeFailure;

const MAX_TEXT_BYTES: usize = 1024;
const MAX_INSTRUCTION_BYTES: u64 = 64 * 1024;
const SKILL_ROW_FIELDS: &[&str] = &[
    "name",
    "description",
    "shortDescription",
    "path",
    "scope",
    "enabled",
    "dependencies",
    "interface",
    "pluginId",
];

#[derive(PartialEq, Eq)]
pub(super) struct SkillDescription {
    full: String,
    short: Option<String>,
}

pub(super) fn check_config(
    reviewed: &Value,
    response: &Value,
    instruction_bytes: u64,
) -> Result<(), RuntimeFailure> {
    let config = &response["config"];
    let model = config["model"].as_str().filter(|value| bounded_text(value));
    if model.is_none() || response["origins"]["model"]["name"]["type"] != "sessionFlags" {
        return Err(failure(
            "swallowtail.codex.workspace_discovery.model",
            "Codex workspace discovery requires an explicitly selected startup model",
        ));
    }
    let sandbox = &config["sandbox_workspace_write"];
    let features = &config["features"];
    let doc_limit = config["project_doc_max_bytes"].as_u64();
    let markers = &config["project_root_markers"];
    let default_markers = default_root_markers(markers);
    if config["approval_policy"] != "never"
        || config["sandbox_mode"] != "workspace-write"
        || config["web_search"] != "disabled"
        || sandbox["network_access"] != false
        || sandbox["exclude_tmpdir_env_var"] != true
        || sandbox["exclude_slash_tmp"] != true
        || !empty_array(&sandbox["writable_roots"])
        || !config["default_permissions"].is_null()
        || !default_markers
        || !(config["project_doc_fallback_filenames"].is_null()
            || empty_array(&config["project_doc_fallback_filenames"]))
        || !doc_limit.is_some_and(|limit| {
            (1..=MAX_INSTRUCTION_BYTES).contains(&limit) && instruction_bytes <= limit
        })
        || ["hooks", "apps", "plugins", "remote_plugin"]
            .iter()
            .any(|name| features[*name] != false)
        || !config["mcp_servers"]
            .as_object()
            .is_some_and(|servers| servers.values().all(|server| server["enabled"] == false))
        || config != reviewed
    {
        return Err(failure(
            "swallowtail.codex.workspace_discovery.config",
            "Codex workspace configuration is unsafe or differs from the reviewed startup settings",
        ));
    }
    Ok(())
}

pub(super) fn check_list(
    cwd: &Path,
    descriptors: &BTreeMap<String, PathBuf>,
    result: &Value,
) -> Result<BTreeMap<String, SkillDescription>, RuntimeFailure> {
    let Some([entry]) = result["data"].as_array().map(Vec::as_slice) else {
        return Err(list_refused());
    };
    let rows = entry["skills"].as_array().ok_or_else(list_refused)?;
    if !path_matches(&entry["cwd"], cwd)
        || !empty_array(&entry["errors"])
        || rows.len() != descriptors.len()
    {
        return Err(list_refused());
    }
    let mut descriptions = BTreeMap::new();
    for row in rows {
        check_row_metadata(row)?;
        let name = row["name"].as_str().ok_or_else(list_refused)?;
        let path = descriptors.get(name).ok_or_else(list_refused)?;
        let description = describe(row)?;
        if row["scope"] != "repo"
            || row["enabled"] != true
            || !path_matches(&row["path"], path)
            || descriptions.insert(name.to_owned(), description).is_some()
        {
            return Err(list_refused());
        }
    }
    Ok(descriptions)
}

pub(super) fn describe(row: &Value) -> Result<SkillDescription, RuntimeFailure> {
    let full = row["description"]
        .as_str()
        .filter(|value| bounded_text(value))
        .ok_or_else(list_refused)?
        .to_owned();
    let short = match &row["shortDescription"] {
        Value::Null => None,
        Value::String(text) if bounded_text(text) => Some(text.clone()),
        _ => return Err(list_refused()),
    };
    Ok(SkillDescription { full, short })
}

pub(super) fn check_row_metadata(row: &Value) -> Result<(), RuntimeFailure> {
    let fields = row.as_object().ok_or_else(list_refused)?;
    let dependencies = &row["dependencies"];
    let no_dependencies = dependencies.is_null()
        || dependencies.as_object().is_some_and(|object| {
            object.len() == 1 && object.get("tools").is_some_and(empty_array)
        });
    if !no_dependencies
        || !row["interface"].is_null()
        || !row["pluginId"].is_null()
        || fields
            .keys()
            .any(|key| !SKILL_ROW_FIELDS.contains(&key.as_str()))
    {
        return Err(super::skill_metadata_refused());
    }
    Ok(())
}

pub(super) fn check_instruction_sources(
    binding: &WorkspaceBinding<'_>,
    files: &WorkspaceFiles,
    response: &Value,
) -> Result<(), RuntimeFailure> {
    let roots = response["runtimeWorkspaceRoots"]
        .as_array()
        .map(Vec::as_slice);
    let sources = response["instructionSources"].as_array();
    let expected = &files.instruction_sources;
    if !path_matches(&response["cwd"], binding.cwd)
        || !matches!(roots, Some([root]) if path_matches(root, binding.root))
        || !sources.is_some_and(|sources| {
            sources.len() == expected.len()
                && sources
                    .iter()
                    .zip(expected)
                    .all(|(value, path)| path_matches(value, path))
        })
    {
        return Err(failure(
            "swallowtail.codex.workspace_discovery.instructions",
            "Codex thread did not report the expected leased workspace and instruction sources",
        ));
    }
    Ok(())
}

/// The pinned release projects its packaged default explicitly. Its loader
/// also falls back to this same single marker when omitted.
pub(super) fn default_root_markers(markers: &Value) -> bool {
    markers.is_null()
        || matches!(markers.as_array().map(Vec::as_slice), Some([marker]) if marker == ".git")
}

pub(super) fn path_matches(value: &Value, path: &Path) -> bool {
    path.to_str()
        .is_some_and(|expected| value.as_str() == Some(expected))
}

pub(super) fn empty_array(value: &Value) -> bool {
    value.as_array().is_some_and(Vec::is_empty)
}

fn bounded_text(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_TEXT_BYTES && !text.contains('\0')
}

pub(super) fn list_refused() -> RuntimeFailure {
    failure(
        "swallowtail.codex.workspace_discovery.list",
        "Codex skills list did not match the approved cwd and repository descriptors",
    )
}
