use super::{
    FileScope, MAX_REFERENCES, MAX_SKILLS, SkillLocation, path_refused, skill_metadata_refused,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::num::NonZeroUsize;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use swallowtail_runtime::{
    HostServices, RuntimeFailure, WorkingResourceIoService, WorkingResourceLocator,
    WorkingResourceReadRequest,
};

const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_PATH_BYTES: usize = 4096;
const MAX_DEPTH: usize = 32;

#[derive(PartialEq, Eq)]
pub(super) struct WorkspaceFiles {
    pub(super) descriptors: BTreeMap<String, PathBuf>,
    pub(super) instruction_sources: Vec<PathBuf>,
    pub(super) instruction_bytes: u64,
    directories: Vec<(u64, u64)>,
    files: BTreeMap<PathBuf, (FileStamp, [u8; 32])>,
    links: BTreeMap<PathBuf, FileStamp>,
    repository_marker: (u64, u64),
}

#[derive(PartialEq, Eq)]
pub(super) struct FileStamp {
    identity: (u64, u64),
    changed: (i64, i64),
    modified: (i64, i64),
    bytes: u64,
}

impl From<&Metadata> for FileStamp {
    fn from(metadata: &Metadata) -> Self {
        Self {
            identity: identity(metadata),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            bytes: metadata.len(),
        }
    }
}

pub(super) async fn capture(
    services: &HostServices,
    binding: &FileScope<'_>,
) -> Result<WorkspaceFiles, RuntimeFailure> {
    let cwd = binding
        .cwd
        .strip_prefix(binding.root)
        .map_err(|_| path_refused())?;
    if !binding.root.is_absolute()
        || !path_text_valid(binding.root)
        || !path_text_valid(binding.cwd)
        || !relative_path_valid(cwd, true)
        || binding.skills.len() > MAX_SKILLS
        || binding
            .skills
            .iter()
            .map(|skill| skill.references.len())
            .sum::<usize>()
            > MAX_REFERENCES
    {
        return Err(path_refused());
    }

    let root = binding.root.canonicalize().map_err(|_| path_refused())?;
    if root.as_os_str() != binding.root.as_os_str() {
        return Err(path_refused());
    }
    let root_metadata = fs::symlink_metadata(&root).map_err(|_| path_refused())?;
    if !root_metadata.is_dir() {
        return Err(path_refused());
    }
    let marker = fs::symlink_metadata(root.join(".git")).map_err(|_| path_refused())?;
    if !marker.is_dir() && !regular_file(&marker) {
        return Err(path_refused());
    }
    let io = services.working_resource_io().ok_or_else(path_refused)?;
    let mut files = WorkspaceFiles {
        descriptors: BTreeMap::new(),
        instruction_sources: Vec::new(),
        instruction_bytes: 0,
        directories: vec![identity(&root_metadata)],
        files: BTreeMap::new(),
        links: BTreeMap::new(),
        repository_marker: identity(&marker),
    };
    files
        .capture_instructions(binding, io.as_ref(), cwd)
        .await?;
    files.capture_skills(binding, io.as_ref()).await?;
    Ok(files)
}

impl WorkspaceFiles {
    #[cfg(test)]
    pub(super) fn root_identity(&self) -> (u64, u64) {
        self.directories[0]
    }

    async fn capture_instructions(
        &mut self,
        binding: &FileScope<'_>,
        io: &dyn WorkingResourceIoService,
        cwd: &Path,
    ) -> Result<(), RuntimeFailure> {
        let mut directory = binding.root.to_owned();
        self.capture_instruction(binding, io, &directory).await?;
        for component in cwd.components() {
            directory.push(component);
            self.directories.push(checked_directory(&directory)?);
            if optional_metadata(&directory.join(".git"))?.is_some() {
                return Err(path_refused());
            }
            self.capture_instruction(binding, io, &directory).await?;
        }
        if directory
            .canonicalize()
            .map_err(|_| path_refused())?
            .as_os_str()
            != binding.cwd.as_os_str()
        {
            return Err(path_refused());
        }
        Ok(())
    }

    async fn capture_instruction(
        &mut self,
        binding: &FileScope<'_>,
        io: &dyn WorkingResourceIoService,
        directory: &Path,
    ) -> Result<(), RuntimeFailure> {
        for name in ["AGENTS.override.md", "AGENTS.md"] {
            let path = directory.join(name);
            if optional_metadata(&path)?.is_some() {
                let (bytes, has_text) = self.capture_file(binding, io, &path).await?;
                if has_text {
                    self.instruction_bytes += bytes;
                    self.instruction_sources.push(path);
                }
                break;
            }
        }
        Ok(())
    }

    async fn capture_skills(
        &mut self,
        binding: &FileScope<'_>,
        io: &dyn WorkingResourceIoService,
    ) -> Result<(), RuntimeFailure> {
        for skill in binding.skills {
            if skill.name.is_empty()
                || skill.name.len() > 128
                || !skill
                    .name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
                || self.descriptors.contains_key(skill.name)
            {
                return Err(path_refused());
            }
            let entry = binding.root.join(".agents/skills").join(skill.name);
            self.directories.extend(check_directories(
                binding.root,
                Path::new(".agents/skills"),
            )?);
            let directory = match skill.location {
                SkillLocation::Repository => entry,
                SkillLocation::SystemLink => {
                    let target = binding.root.join("system/skills").join(skill.name);
                    let relative_target = Path::new("../../system/skills").join(skill.name);
                    let metadata = fs::symlink_metadata(&entry).map_err(|_| path_refused())?;
                    if !metadata.is_symlink() {
                        return Err(path_refused());
                    }
                    let link = fs::read_link(&entry).map_err(|_| path_refused())?;
                    if link.as_os_str() != target.as_os_str()
                        && link.as_os_str() != relative_target.as_os_str()
                    {
                        return Err(path_refused());
                    }
                    self.links.insert(entry, FileStamp::from(&metadata));
                    target
                }
                SkillLocation::Checkout => {
                    let metadata = fs::symlink_metadata(&entry).map_err(|_| path_refused())?;
                    if metadata.is_symlink() {
                        let target = direct_link_target(&entry)?;
                        self.links.insert(entry, FileStamp::from(&metadata));
                        target
                    } else {
                        entry
                    }
                }
            };
            let relative = directory
                .strip_prefix(binding.root)
                .map_err(|_| path_refused())?;
            self.directories
                .extend(check_directories(binding.root, relative)?);
            require_no_skill_metadata(&directory)?;
            let descriptor = directory.join("SKILL.md");
            if !self.capture_file(binding, io, &descriptor).await?.1 {
                return Err(path_refused());
            }
            self.descriptors.insert(skill.name.to_owned(), descriptor);

            for reference in skill.references {
                if !relative_path_valid(reference, false) {
                    return Err(path_refused());
                }
                let parent = reference.parent().ok_or_else(path_refused)?;
                self.directories
                    .extend(check_directories(&directory, parent)?);
                self.capture_file(binding, io, &directory.join(reference))
                    .await?;
            }
        }
        Ok(())
    }

    async fn capture_file(
        &mut self,
        binding: &FileScope<'_>,
        io: &dyn WorkingResourceIoService,
        path: &Path,
    ) -> Result<(u64, bool), RuntimeFailure> {
        if !path_text_valid(path) || self.files.contains_key(path) {
            return Err(path_refused());
        }
        let before = checked_file(path)?;
        let locator = WorkingResourceLocator::new(path.to_str().ok_or_else(path_refused)?)
            .map_err(|_| path_refused())?;
        let limit = NonZeroUsize::new(MAX_FILE_BYTES).ok_or_else(path_refused)?;
        let text = io
            .read_text(
                binding.lease,
                WorkingResourceReadRequest::new(locator, limit),
            )
            .await
            .map_err(|_| path_refused())?;
        if text.byte_len() as u64 != before.bytes || checked_file(path)? != before {
            return Err(path_refused());
        }
        let value = text.as_driver_value();
        let bytes = before.bytes;
        self.files.insert(
            path.to_owned(),
            (before, Sha256::digest(value.as_bytes()).into()),
        );
        Ok((bytes, !value.trim().is_empty()))
    }
}

/// Resolves one link target lexically. Components are applied in order, so an
/// intermediate symlink followed by `..` is popped without consulting its
/// on-disk target. The caller validates only the resulting lexical path under
/// the root and reads that path through the lease. A provider-reported
/// canonical path that differs from it is refused separately.
fn direct_link_target(entry: &Path) -> Result<PathBuf, RuntimeFailure> {
    let link = fs::read_link(entry).map_err(|_| path_refused())?;
    let mut target = if link.is_absolute() {
        PathBuf::new()
    } else {
        entry.parent().ok_or_else(path_refused)?.to_owned()
    };
    for component in link.components() {
        match component {
            Component::ParentDir => {
                if !target.pop() {
                    return Err(path_refused());
                }
            }
            Component::CurDir => {}
            other => target.push(other),
        }
    }
    Ok(target)
}

fn require_no_skill_metadata(directory: &Path) -> Result<(), RuntimeFailure> {
    let agents = directory.join("agents");
    let Some(metadata) = optional_metadata(&agents)? else {
        return Ok(());
    };
    if !metadata.is_dir() || optional_metadata(&agents.join("openai.yaml"))?.is_some() {
        return Err(skill_metadata_refused());
    }
    Ok(())
}

fn check_directories(root: &Path, relative: &Path) -> Result<Vec<(u64, u64)>, RuntimeFailure> {
    let mut path = root.to_owned();
    relative
        .components()
        .map(|component| {
            path.push(component);
            checked_directory(&path)
        })
        .collect()
}

fn checked_directory(path: &Path) -> Result<(u64, u64), RuntimeFailure> {
    if !path_text_valid(path) {
        return Err(path_refused());
    }
    let metadata = fs::symlink_metadata(path).map_err(|_| path_refused())?;
    if !metadata.is_dir() {
        return Err(path_refused());
    }
    Ok(identity(&metadata))
}

fn checked_file(path: &Path) -> Result<FileStamp, RuntimeFailure> {
    let metadata = fs::symlink_metadata(path).map_err(|_| path_refused())?;
    if !regular_file(&metadata) || metadata.len() > MAX_FILE_BYTES as u64 {
        return Err(path_refused());
    }
    Ok(FileStamp::from(&metadata))
}

fn regular_file(metadata: &Metadata) -> bool {
    metadata.is_file() && metadata.nlink() == 1
}

fn optional_metadata(path: &Path) -> Result<Option<Metadata>, RuntimeFailure> {
    if !path_text_valid(path) {
        return Err(path_refused());
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(path_refused()),
    }
}

pub(super) fn identity(metadata: &Metadata) -> (u64, u64) {
    (metadata.dev(), metadata.ino())
}

fn path_text_valid(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|text| text.len() <= MAX_PATH_BYTES && !text.chars().any(char::is_control))
}

fn relative_path_valid(path: &Path, allow_empty: bool) -> bool {
    path_text_valid(path)
        && (allow_empty || !path.as_os_str().is_empty())
        && path.components().count() <= MAX_DEPTH
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && path.iter().collect::<PathBuf>().as_os_str() == path.as_os_str()
}
