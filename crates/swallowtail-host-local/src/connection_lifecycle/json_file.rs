use super::document::{JsonDocument, refuse_secret_byte_fields};
use super::state::StoreState;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{AdmittedInstanceRecord, ConfiguredInstanceId, OverlayMarker};
use swallowtail_runtime::{ConnectionLifecycleStore, ConnectionLifecycleStoreFailure};

/// JSON-file Contract 057 store. The host supplies the path.
///
/// The document persists references, enablement, labels, and overlay markers.
/// It refuses to write secret bytes.
///
/// Share one handle per document. An exclusive sibling lock is held until drop.
/// A write that returns `swallowtail.connection_lifecycle.json_durability_unconfirmed`
/// committed the new document and updated this handle, but its directory sync failed.
pub struct JsonFileConnectionLifecycleStore {
    path: PathBuf,
    document_path: PathBuf,
    state: Mutex<StoreState>,
    _writer_lock: File,
    #[cfg(test)]
    sync_parent: fn(&Path) -> io::Result<()>,
}

impl JsonFileConnectionLifecycleStore {
    /// Opens an existing document, or an empty store if the host path is absent.
    ///
    /// Creates the parent directory if needed. Fails if the document is a
    /// symlink or another open handle holds the writer lock.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, ConnectionLifecycleStoreFailure> {
        let path = path.into();
        let document_path = document_path(&path)?;
        let writer_lock = lock_writer(&document_path)?;
        let state = load_state(&document_path)?;
        Ok(Self {
            path,
            document_path,
            state: Mutex::new(state),
            _writer_lock: writer_lock,
            #[cfg(test)]
            sync_parent,
        })
    }

    #[must_use]
    /// Returns the host-owned document path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn persist(
        &self,
        state: &mut StoreState,
        next: StoreState,
    ) -> Result<(), ConnectionLifecycleStoreFailure> {
        write_state(&self.document_path, &next)?;
        *state = next;

        #[cfg(test)]
        let sync_parent = self.sync_parent;
        sync_parent(&self.document_path).map_err(|_| {
            ConnectionLifecycleStoreFailure::new(
                "swallowtail.connection_lifecycle.json_durability_unconfirmed",
                "JSON-file store committed the lifecycle document but could not sync its directory",
            )
        })
    }
}

impl ConnectionLifecycleStore for JsonFileConnectionLifecycleStore {
    fn put_instance(
        &self,
        record: AdmittedInstanceRecord,
    ) -> Result<(), ConnectionLifecycleStoreFailure> {
        let mut state = self.state.lock_unpoisoned();
        let mut next = state.clone();
        next.put_instance(record);
        self.persist(&mut state, next)
    }

    fn get_instance(
        &self,
        id: &ConfiguredInstanceId,
    ) -> Result<Option<AdmittedInstanceRecord>, ConnectionLifecycleStoreFailure> {
        Ok(self.state.lock_unpoisoned().get_instance(id))
    }

    fn list_instances(
        &self,
    ) -> Result<Vec<AdmittedInstanceRecord>, ConnectionLifecycleStoreFailure> {
        Ok(self.state.lock_unpoisoned().list_instances())
    }

    fn put_overlay_marker(
        &self,
        marker: OverlayMarker,
    ) -> Result<(), ConnectionLifecycleStoreFailure> {
        let mut state = self.state.lock_unpoisoned();
        let mut next = state.clone();
        next.put_overlay_marker(marker);
        self.persist(&mut state, next)
    }

    fn list_overlay_markers(&self) -> Result<Vec<OverlayMarker>, ConnectionLifecycleStoreFailure> {
        Ok(self.state.lock_unpoisoned().list_overlay_markers())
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

fn parent_directory(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn document_path(path: &Path) -> Result<PathBuf, ConnectionLifecycleStoreFailure> {
    let invalid_path = || {
        ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_path_unavailable",
            "JSON-file store could not resolve the lifecycle document path",
        )
    };
    let name = path.file_name().ok_or_else(invalid_path)?;
    let parent = parent_directory(path);
    fs::create_dir_all(parent).map_err(|_| invalid_path())?;
    let parent = parent.canonicalize().map_err(|_| invalid_path())?;
    Ok(parent.join(name))
}

fn lock_writer(path: &Path) -> Result<File, ConnectionLifecycleStoreFailure> {
    let lock_failed = || {
        ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_writer_lock_failed",
            "JSON-file store could not lock the lifecycle document",
        )
    };
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(sidecar_path(path, ".lock"))
        .map_err(|_| lock_failed())?;
    match crate::file_lock::acquire_exclusive(&lock, crate::file_lock::EXCLUSIVE_LOCK_BUDGET) {
        Ok(()) => Ok(lock),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
            Err(ConnectionLifecycleStoreFailure::new(
                "swallowtail.connection_lifecycle.json_writer_in_use",
                "JSON-file store already has an open writer for the lifecycle document",
            ))
        }
        Err(_) => Err(lock_failed()),
    }
}

fn load_state(path: &Path) -> Result<StoreState, ConnectionLifecycleStoreFailure> {
    let read_failure = || {
        ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_read_failed",
            "JSON-file store could not read the lifecycle document",
        )
    };
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => return Err(read_failure()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(StoreState::default()),
        Err(_) => return Err(read_failure()),
    }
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
        Err(_) => Err(read_failure()),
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
    replace_document(path, text.as_bytes()).map_err(|_| {
        ConnectionLifecycleStoreFailure::new(
            "swallowtail.connection_lifecycle.json_write_failed",
            "JSON-file store could not write the lifecycle document",
        )
    })
}

/// Commits by renaming a synced sibling file over the target.
fn replace_document(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let staging = sidecar_path(path, ".tmp");
    let result = write_staging(&staging, bytes).and_then(|()| fs::rename(&staging, path));
    if result.is_err() {
        let _ = fs::remove_file(&staging);
    }
    result
}

fn write_staging(staging: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(staging)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> io::Result<()> {
    File::open(parent_directory(path))?.sync_all()
}

/// Windows cannot open a directory as a file; the rename itself is journaled.
#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> io::Result<()> {
    Ok(())
}

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(suffix);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use swallowtail_core::ModelId;
    use swallowtail_testkit::ScratchDir;

    fn marker(model: &str) -> OverlayMarker {
        OverlayMarker::without_provider(
            ConfiguredInstanceId::new("instance").expect("instance id"),
            ModelId::new(model).expect("model id"),
        )
    }

    #[test]
    fn a_failed_directory_sync_keeps_the_committed_document_and_open_handle_in_step() {
        let dir = ScratchDir::new("swallowtail-json-file-failed-sync");
        let path = dir.path().join("lifecycle.json");
        let mut store = JsonFileConnectionLifecycleStore::open(&path).expect("open store");
        store.sync_parent = |_| Err(io::Error::other("fixture directory sync failure"));

        let first = marker("first");
        let error = store
            .put_overlay_marker(first.clone())
            .expect_err("the caller learns that durability is unconfirmed");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.connection_lifecycle.json_durability_unconfirmed"
        );
        let committed = std::slice::from_ref(&first);
        assert_eq!(
            store
                .list_overlay_markers()
                .expect("in-memory state")
                .as_slice(),
            committed
        );
        assert_eq!(
            load_state(&path)
                .expect("committed document")
                .list_overlay_markers()
                .as_slice(),
            committed
        );

        store.sync_parent = sync_parent;
        let second = marker("second");
        store
            .put_overlay_marker(second.clone())
            .expect("next write");
        drop(store);
        let reopened = JsonFileConnectionLifecycleStore::open(&path).expect("reopen store");
        assert_eq!(
            reopened.list_overlay_markers().expect("durable state"),
            [first, second]
        );
    }

    #[test]
    fn a_commit_replaces_the_document_and_leaves_no_staging_file() {
        let dir = ScratchDir::new("swallowtail-json-file-replace");
        let path = dir.path().join("lifecycle.json");
        replace_document(&path, b"first").expect("first write");
        replace_document(&path, b"second").expect("second write");
        assert_eq!(fs::read_to_string(&path).expect("read"), "second");
        assert!(!sidecar_path(&path, ".tmp").exists());
    }

    #[test]
    fn a_failed_rename_removes_the_staging_file_and_keeps_the_target() {
        let dir = ScratchDir::new("swallowtail-json-file-failed-rename");
        // A directory at the target path makes the rename fail after the
        // staging file was written and synced.
        let path = dir.path().join("lifecycle.json");
        let store = JsonFileConnectionLifecycleStore::open(&path).expect("open store");
        fs::create_dir(&path).expect("blocking directory");
        let error = store
            .put_overlay_marker(marker("first"))
            .expect_err("rename fails");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.connection_lifecycle.json_write_failed"
        );
        assert!(
            store
                .list_overlay_markers()
                .expect("in-memory state")
                .is_empty()
        );
        assert!(!sidecar_path(&path, ".tmp").exists(), "staging file leaked");
        assert!(path.is_dir());
    }

    #[test]
    fn reopen_absorbs_a_lingering_writer_lock_duplicate() {
        let dir = ScratchDir::new("swallowtail-json-file-relock");
        let path = dir.path().join("lifecycle.json");
        let store = JsonFileConnectionLifecycleStore::open(&path).expect("open store");
        // A spawn on another thread inherits exactly this kind of duplicate
        // across fork; until that child execs, the owner's close cannot free
        // the description, so the immediate reopen must wait it out.
        let duplicate = store
            ._writer_lock
            .try_clone()
            .expect("duplicate descriptor");
        drop(store);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(50));
                drop(duplicate);
            });
            JsonFileConnectionLifecycleStore::open(&path).expect("transient holder is absorbed");
        });
    }
}
