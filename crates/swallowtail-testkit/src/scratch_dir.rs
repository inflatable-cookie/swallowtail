use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_SCRATCH: AtomicU64 = AtomicU64::new(0);

/// Exclusive temporary scratch directory under the active test temp root.
///
/// Each instance creates a fresh directory via [`fs::create_dir`] (never reusing
/// an existing path) and removes the directory tree on drop.
#[derive(Debug)]
pub struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    /// Creates a new uniquely named directory prefixed with `prefix` directly
    /// under the active test temp root.
    ///
    /// # Panics
    ///
    /// Panics if `prefix` is empty or contains a path separator, or if the
    /// directory cannot be created under the test temp root.
    #[must_use]
    pub fn new(prefix: &str) -> Self {
        assert!(
            !prefix.is_empty()
                && prefix != "."
                && prefix != ".."
                && !prefix.contains(['/', '\\', '\0']),
            "scratch directory prefix must be a non-empty single path component: {prefix:?}"
        );
        Self::new_in(prefix, &test_temp_root())
    }

    fn new_in(prefix: &str, base: &Path) -> Self {
        for _ in 0..100 {
            let sequence = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
            let suffix = random_suffix(sequence);
            let path = base.join(format!(
                "{prefix}-{}-{sequence}-{suffix}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self { path },
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => panic!(
                    "scratch directory {} under {} could not be created: {error}",
                    path.display(),
                    base.display()
                ),
            }
        }
        panic!(
            "unique {prefix} scratch directory under {} could not be created",
            base.display()
        );
    }

    /// Returns the filesystem path of the scratch directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for ScratchDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn test_temp_root() -> PathBuf {
    resolve_test_temp_root(std::env::var_os("NUCLEUS_TEST_TMPDIR").as_deref())
}

fn resolve_test_temp_root(override_dir: Option<&std::ffi::OsStr>) -> PathBuf {
    match override_dir {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => std::env::temp_dir(),
    }
}

fn random_suffix(sequence: u64) -> String {
    let mut bytes = [0u8; 8];
    let read_random = File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .is_ok();
    if !read_random {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let mixed = nanos
            ^ (u128::from(std::process::id()) << 64)
            ^ (u128::from(sequence) << 32)
            ^ (nanos << 1);
        bytes.copy_from_slice(&mixed.to_le_bytes()[..8]);
    }
    let mut hex = String::with_capacity(16);
    for byte in bytes {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::{ScratchDir, resolve_test_temp_root};
    use std::collections::HashSet;
    use std::ffi::OsStr;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Arc, Barrier};
    use std::thread;

    #[test]
    fn creates_unique_directory_under_test_temp_root_and_removes_on_drop() {
        let scratch = ScratchDir::new("swallowtail-testkit-scratch");
        let path = scratch.path().to_path_buf();
        assert!(path.is_dir());
        assert_eq!(path.parent(), Some(super::test_temp_root().as_path()));
        let nested = path.join("nested/file.txt");
        fs::create_dir_all(nested.parent().expect("nested parent")).expect("nested dir creates");
        fs::write(&nested, b"hello").expect("nested file writes");

        drop(scratch);
        assert!(
            !path.exists(),
            "scratch dir {} must be removed on drop",
            path.display()
        );
    }

    #[test]
    fn barrier_synchronized_threads_mint_distinct_directories() {
        const THREADS: usize = 16;
        const PER_THREAD: usize = 32;
        let barrier = Arc::new(Barrier::new(THREADS));
        let handles: Vec<_> = (0..THREADS)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    let dirs: Vec<_> = (0..PER_THREAD)
                        .map(|_| ScratchDir::new("swallowtail-testkit-barrier"))
                        .collect();
                    dirs.into_iter()
                        .map(|dir| dir.path().to_path_buf())
                        .collect::<Vec<_>>()
                })
            })
            .collect();

        let mut seen = HashSet::new();
        for handle in handles {
            for path in handle.join().expect("thread completes") {
                assert!(
                    seen.insert(path.clone()),
                    "duplicate scratch path minted: {}",
                    path.display()
                );
                assert!(
                    !path.exists(),
                    "dropped scratch path still exists: {}",
                    path.display()
                );
            }
        }
        assert_eq!(seen.len(), THREADS * PER_THREAD);
    }

    #[test]
    fn resolve_test_temp_root_prefers_non_empty_nucleus_override() {
        assert_eq!(
            resolve_test_temp_root(Some(OsStr::new("/tmp/nucleus-override"))),
            PathBuf::from("/tmp/nucleus-override")
        );
        assert_eq!(
            resolve_test_temp_root(Some(OsStr::new(""))),
            std::env::temp_dir()
        );
        assert_eq!(resolve_test_temp_root(None), std::env::temp_dir());
    }

    #[test]
    #[should_panic(expected = "scratch directory prefix must be a non-empty single path component")]
    fn rejects_path_separators_in_prefix() {
        let _ = ScratchDir::new("bad/prefix");
    }
}
