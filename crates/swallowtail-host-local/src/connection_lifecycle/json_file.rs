use super::document::{JsonDocument, refuse_secret_byte_fields};
use super::state::StoreState;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use swallowtail_core::{AdmittedInstanceRecord, ConfiguredInstanceId, OverlayMarker};
use swallowtail_runtime::{ConnectionLifecycleStore, ConnectionLifecycleStoreFailure};

/// JSON-file Contract 057 store. The host supplies the path.
///
/// The document persists references, enablement, labels, and overlay markers.
/// It refuses to write secret bytes.
pub struct JsonFileConnectionLifecycleStore {
    path: PathBuf,
    state: Mutex<StoreState>,
}

impl JsonFileConnectionLifecycleStore {
    /// Opens an existing document, or an empty store if the host path is absent.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, ConnectionLifecycleStoreFailure> {
        let path = path.into();
        let state = load_state(&path)?;
        Ok(Self {
            path,
            state: Mutex::new(state),
        })
    }

    #[must_use]
    /// Returns the host-owned document path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn persist(&self, state: &StoreState) -> Result<(), ConnectionLifecycleStoreFailure> {
        write_state(&self.path, state)
    }
}

impl ConnectionLifecycleStore for JsonFileConnectionLifecycleStore {
    fn put_instance(
        &self,
        record: AdmittedInstanceRecord,
    ) -> Result<(), ConnectionLifecycleStoreFailure> {
        let mut state = self.state.lock().expect("json store lock poisoned");
        let mut next = state.clone();
        next.put_instance(record);
        self.persist(&next)?;
        *state = next;
        Ok(())
    }

    fn get_instance(
        &self,
        id: &ConfiguredInstanceId,
    ) -> Result<Option<AdmittedInstanceRecord>, ConnectionLifecycleStoreFailure> {
        Ok(self
            .state
            .lock()
            .expect("json store lock poisoned")
            .get_instance(id))
    }

    fn list_instances(
        &self,
    ) -> Result<Vec<AdmittedInstanceRecord>, ConnectionLifecycleStoreFailure> {
        Ok(self
            .state
            .lock()
            .expect("json store lock poisoned")
            .list_instances())
    }

    fn put_overlay_marker(
        &self,
        marker: OverlayMarker,
    ) -> Result<(), ConnectionLifecycleStoreFailure> {
        let mut state = self.state.lock().expect("json store lock poisoned");
        let mut next = state.clone();
        next.put_overlay_marker(marker);
        self.persist(&next)?;
        *state = next;
        Ok(())
    }

    fn list_overlay_markers(&self) -> Result<Vec<OverlayMarker>, ConnectionLifecycleStoreFailure> {
        Ok(self
            .state
            .lock()
            .expect("json store lock poisoned")
            .list_overlay_markers())
    }
}

impl fmt::Debug for JsonFileConnectionLifecycleStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("JsonFileConnectionLifecycleStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

fn load_state(path: &Path) -> Result<StoreState, ConnectionLifecycleStoreFailure> {
    match fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(StoreState::default()),
        Ok(text) => {
            let document: JsonDocument = serde_json::from_str(&text).map_err(|_| {
                ConnectionLifecycleStoreFailure::new(
                    "swallowtail.connection_lifecycle.json_invalid",
                    "JSON-file store could not parse the lifecycle document",
                )
            })?;
            document.into_state()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(StoreState::default()),
        Err(_) => Err(ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_read_failed",
            "JSON-file store could not read the lifecycle document",
        )),
    }
}

fn write_state(path: &Path, state: &StoreState) -> Result<(), ConnectionLifecycleStoreFailure> {
    let document = JsonDocument::from_state(state);
    let value = serde_json::to_value(&document).map_err(|_| {
        ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_write_failed",
            "JSON-file store could not encode the lifecycle document",
        )
    })?;
    refuse_secret_byte_fields(&value)?;
    let text = serde_json::to_string_pretty(&value).map_err(|_| {
        ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_write_failed",
            "JSON-file store could not encode the lifecycle document",
        )
    })?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|_| {
            ConnectionLifecycleStoreFailure::new(
                "swallowtail.connection_lifecycle.json_write_failed",
                "JSON-file store could not write the lifecycle document",
            )
        })?;
    }
    write_durably(path, text.as_bytes()).map_err(|_| {
        ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_write_failed",
            "JSON-file store could not write the lifecycle document",
        )
    })
}

/// Replaces `path` with `bytes` so a crash leaves either the old or the new
/// document, never a torn one: write a sibling temp file, fsync it, rename it
/// over the target, then fsync the parent directory so the rename survives
/// power loss. A failed attempt removes its temp file.
fn write_durably(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let staging = staging_path(path);
    let result = write_staging(&staging, bytes)
        .and_then(|()| fs::rename(&staging, path))
        .and_then(|()| sync_parent(path));
    if result.is_err() {
        let _ = fs::remove_file(&staging);
    }
    result
}

fn write_staging(staging: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::File::create(staging)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> std::io::Result<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::File::open(parent)?.sync_all()
}

/// Windows cannot open a directory as a file; the rename itself is journaled.
#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn staging_path(path: &Path) -> PathBuf {
    match path.file_name().and_then(|name| name.to_str()) {
        Some(name) => path.with_file_name(format!(".{name}.tmp")),
        None => path.with_extension("tmp"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "swallowtail-json-file-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    #[test]
    fn a_durable_write_replaces_the_document_and_leaves_no_staging_file() {
        let dir = scratch("replace");
        let path = dir.join("lifecycle.json");
        write_durably(&path, b"first").expect("first write");
        write_durably(&path, b"second").expect("second write");
        assert_eq!(fs::read_to_string(&path).expect("read"), "second");
        assert!(!staging_path(&path).exists());
        fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn a_failed_rename_removes_the_staging_file_and_keeps_the_target() {
        let dir = scratch("failed-rename");
        // A directory at the target path makes the rename fail after the
        // staging file was written and synced.
        let path = dir.join("lifecycle.json");
        fs::create_dir(&path).expect("blocking directory");
        assert!(write_durably(&path, b"doc").is_err());
        assert!(!staging_path(&path).exists(), "staging file leaked");
        assert!(path.is_dir());
        fs::remove_dir_all(&dir).expect("cleanup");
    }
}
