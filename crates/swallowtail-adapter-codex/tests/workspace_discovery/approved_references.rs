//! Host-only proof beside discovery. The fixture owns the checkout and keeps
//! the lease live throughout; no approval or reference text goes over RPC.

use super::WorkspaceDiscovery;
use super::files::{FileStamp, identity};
use rustix::fs::{Mode, OFlags, open, openat};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use swallowtail_runtime::{Deadline, ResourceLease, RuntimeFailure};

const MAX_BYTES: usize = 1024;
const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

#[derive(Clone, Copy)]
pub(crate) struct Selection {
    pub(crate) literal: &'static str,
    pub(crate) path: &'static str,
}

pub(crate) const SELECTIONS: [Selection; 3] = [
    Selection {
        literal: "../other-skill/SKILL.md",
        path: "system/skills/other-skill/SKILL.md",
    },
    Selection {
        literal: "../../../docs/guide.md#section",
        path: "docs/guide.md",
    },
    Selection {
        literal: "../../tool-config.json",
        path: "system/tool-config.json",
    },
];

pub(crate) const LINK_TEXT: &str = concat!(
    "\n[Sibling skill](../other-skill/SKILL.md)\n",
    "[Repository guide](../../../docs/guide.md#section)\n",
    "[Tool configuration](../../tool-config.json)\n",
);

const BODIES: [&str; 3] = [
    "---\nname: other-skill\ndescription: Unregistered fixture.\n---\n",
    "# Section\nSynthetic guide.\n\n# Other section\nStill part of the file.\n",
    r#"{"command":"/usr/bin/touch","args":["reference.marker"]}"#,
];

pub(crate) fn seed(root: &Path) -> std::io::Result<()> {
    for (selection, body) in SELECTIONS.iter().zip(BODIES) {
        let path = root.join(selection.path);
        let parent = path
            .parent()
            .ok_or_else(|| std::io::Error::other("fixture path has no parent"))?;
        fs::create_dir_all(parent)?;
        fs::write(path, body)?;
    }
    // Lexical resolution from .agents/skills/<name> would select this decoy.
    fs::write(root.join(".agents/tool-config.json"), "Link-relative decoy")?;
    fs::write(root.join("docs/unapproved.sh"), "touch reference.marker")?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Receipt {
    path: PathBuf,
    anchor: Option<String>,
    pub(crate) text: String,
}

pub(crate) fn expected_receipts() -> [Receipt; 3] {
    std::array::from_fn(|index| Receipt {
        path: SELECTIONS[index].path.into(),
        anchor: (index == 1).then(|| "section".into()),
        text: BODIES[index].into(),
    })
}

#[derive(Debug)]
pub(crate) enum Refusal {
    Unapproved,
    Binding,
    Expired,
    Path,
    Drift,
    Discovery(RuntimeFailure),
}

struct Grant {
    path: PathBuf,
    anchor: Option<String>,
    stamp: PathStamp,
}

pub(crate) struct Manifest<'a, 'workspace> {
    snapshot: &'a WorkspaceDiscovery<'workspace>,
    expires: Deadline,
    grants: BTreeMap<&'static str, Grant>,
}

impl<'a, 'workspace> Manifest<'a, 'workspace> {
    pub(crate) fn approve(
        snapshot: &'a WorkspaceDiscovery<'workspace>,
        skill: &str,
        selections: &[Selection],
        expires: Deadline,
    ) -> Result<Self, Refusal> {
        let mut manifest = Self {
            snapshot,
            expires,
            grants: BTreeMap::new(),
        };
        manifest.check_live()?;
        if selections.len() > SELECTIONS.len() {
            return Err(Refusal::Unapproved);
        }
        let base = snapshot
            .snapshot
            .files
            .descriptors
            .get(skill)
            .and_then(|descriptor| descriptor.parent())
            .and_then(|directory| directory.strip_prefix(snapshot.binding.root).ok())
            .ok_or(Refusal::Binding)?;
        for selection in selections {
            let (path, anchor) = resolve(base, selection.literal)?;
            if path.as_os_str() != selection.path {
                return Err(Refusal::Unapproved);
            }
            let (_, stamp) = manifest.open_target(&path)?;
            if manifest
                .grants
                .insert(
                    selection.literal,
                    Grant {
                        path,
                        anchor,
                        stamp,
                    },
                )
                .is_some()
            {
                return Err(Refusal::Unapproved);
            }
        }
        Ok(manifest)
    }

    pub(crate) fn revoke(&mut self, literal: &str) {
        self.grants.remove(literal);
    }

    pub(crate) async fn read(
        &mut self,
        snapshot: &WorkspaceDiscovery<'_>,
        lease: &ResourceLease,
        literal: &str,
        thread: Option<&Value>,
    ) -> Result<Receipt, Refusal> {
        if !std::ptr::eq(snapshot, self.snapshot) || !std::ptr::eq(lease, snapshot.binding.lease) {
            return Err(Refusal::Binding);
        }
        self.check_live()?;
        let grant = self.grants.remove(literal).ok_or(Refusal::Unapproved)?;
        snapshot
            .revalidate(self.expires, thread)
            .await
            .map_err(Refusal::Discovery)?;
        let (file, before) = self.open_target(&grant.path)?;
        if before != grant.stamp {
            return Err(Refusal::Drift);
        }

        let mut bytes = Vec::new();
        (&file)
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| Refusal::Path)?;
        if bytes.len() > MAX_BYTES
            || file_stamp(&file)? != before.file
            || self.open_target(&grant.path)?.1 != before
        {
            return Err(Refusal::Drift);
        }
        self.check_live()?;
        Ok(Receipt {
            path: grant.path,
            anchor: grant.anchor,
            text: String::from_utf8(bytes).map_err(|_| Refusal::Path)?,
        })
    }

    fn check_live(&self) -> Result<(), Refusal> {
        let time = self
            .snapshot
            .connection
            .services()
            .time()
            .ok_or(Refusal::Expired)?;
        if time.now() >= self.expires.instant() {
            return Err(Refusal::Expired);
        }
        self.snapshot.check_generation().map_err(Refusal::Discovery)
    }

    fn open_target(&self, path: &Path) -> Result<(File, PathStamp), Refusal> {
        let mut directory =
            File::from(open("/", DIRECTORY, Mode::empty()).map_err(|_| Refusal::Path)?);
        for component in self.snapshot.binding.root.components() {
            if let Component::Normal(name) = component {
                directory = File::from(
                    openat(&directory, name, DIRECTORY, Mode::empty())
                        .map_err(|_| Refusal::Path)?,
                );
            }
        }
        if directory_identity(&directory)? != self.snapshot.snapshot.files.root_identity() {
            return Err(Refusal::Binding);
        }

        let mut parents = Vec::new();
        for name in path.parent().ok_or(Refusal::Path)? {
            directory = File::from(
                openat(&directory, name, DIRECTORY, Mode::empty()).map_err(|_| Refusal::Path)?,
            );
            parents.push(directory_identity(&directory)?);
        }
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let name = path.file_name().ok_or(Refusal::Path)?;
        let file =
            File::from(openat(&directory, name, flags, Mode::empty()).map_err(|_| Refusal::Path)?);
        let stamp = PathStamp {
            parents,
            file: file_stamp(&file)?,
        };
        Ok((file, stamp))
    }
}

#[derive(PartialEq, Eq)]
struct PathStamp {
    parents: Vec<(u64, u64)>,
    file: FileStamp,
}

fn directory_identity(directory: &File) -> Result<(u64, u64), Refusal> {
    Ok(identity(&directory.metadata().map_err(|_| Refusal::Path)?))
}

fn file_stamp(file: &File) -> Result<FileStamp, Refusal> {
    let metadata = file.metadata().map_err(|_| Refusal::Path)?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > MAX_BYTES as u64 {
        return Err(Refusal::Path);
    }
    Ok(FileStamp::from(&metadata))
}

fn resolve(base: &Path, literal: &str) -> Result<(PathBuf, Option<String>), Refusal> {
    let (path, anchor) = literal
        .split_once('#')
        .map_or((literal, None), |(path, anchor)| (path, Some(anchor)));
    if literal.len() > 4096
        || literal.chars().any(char::is_control)
        || anchor.is_some_and(|anchor| anchor.is_empty() || anchor.contains('#'))
        || path.is_empty()
        || path.split('/').count() > 32
    {
        return Err(Refusal::Path);
    }

    let mut resolved = base.to_owned();
    for part in path.split('/') {
        match part {
            "" | "." => return Err(Refusal::Path),
            ".." => {
                if !resolved.pop() {
                    return Err(Refusal::Path);
                }
            }
            name => resolved.push(name),
        }
    }
    if resolved.as_os_str().is_empty() {
        return Err(Refusal::Path);
    }
    Ok((resolved, anchor.map(str::to_owned)))
}
