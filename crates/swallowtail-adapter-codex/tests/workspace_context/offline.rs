use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

pub(super) const VERSION_0179: &str = "0.179.0";
pub(super) const ARTIFACT_0179: &str = "SWALLOWTAIL_CODEX_WORKSPACE_0179";
pub(super) const DIGEST_0179: &str =
    "dff4bebb18d09865a49a8175b4872cbeebeef752e60cdce0d061fa94ad5ab7bf";
pub(super) const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

// Independent guard for this test process. Keep the fixture, pinned executable
// and system runtime available. The app-server must succeed inside the guard.
const GUARD: &str = r#"(version 1)
(allow default)
(deny network*)
(deny mach-lookup (global-name "com.apple.securityd") (global-name "com.apple.secd"))
(deny file-read-data
    (subpath (param "HOST_HOME"))
    (subpath "/Users") (subpath "/Library") (subpath "/private/var/root")
    (subpath "/opt") (subpath "/usr/local") (subpath "/Volumes")
    (subpath "/private/etc/codex"))
(allow file-read-data (subpath (param "ROOT")) (literal (param "ARTIFACT")))
(deny file-write*)
(allow file-write* (subpath (param "ROOT")) (literal "/dev/null"))
"#;

pub(super) fn pinned_artifact(version: &str, variable: &str, digest: &str) -> Option<PathBuf> {
    let Some(artifact) = env::var_os(variable) else {
        eprintln!("{variable} is unset. No native {version} probe ran.");
        return None;
    };
    let artifact = PathBuf::from(artifact)
        .canonicalize()
        .expect("pinned binary path");
    let mut hasher = Sha256::new();
    let mut executable = BufReader::new(File::open(&artifact).expect("open pinned artifact"));
    loop {
        let bytes = executable.fill_buf().expect("read pinned artifact");
        if bytes.is_empty() {
            break;
        }
        hasher.update(bytes);
        let length = bytes.len();
        executable.consume(length);
    }
    assert_eq!(
        hex::encode(hasher.finalize()),
        digest,
        "pinned {version} bytes"
    );
    Some(artifact)
}

pub(super) fn guarded_arguments(root: &Path, artifact: &Path) -> Vec<OsString> {
    let guard_path = root.join("guard.sb");
    fs::write(&guard_path, GUARD).expect("write offline guard");
    let host_home = PathBuf::from(env::var_os("HOME").expect("resolve host home for guard"))
        .canonicalize()
        .expect("canonical host home");
    vec![
        "-D".into(),
        format!("ROOT={}", root.display()).into(),
        "-D".into(),
        format!("ARTIFACT={}", artifact.display()).into(),
        "-D".into(),
        format!("HOST_HOME={}", host_home.display()).into(),
        "-f".into(),
        guard_path.into(),
        artifact.into(),
    ]
}

pub(super) fn isolated_environment(
    home: &Path,
    codex_home: &Path,
    tmp: &Path,
) -> [(OsString, OsString); 8] {
    [
        ("HOME".into(), home.into()),
        ("CODEX_HOME".into(), codex_home.into()),
        ("TMPDIR".into(), tmp.into()),
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("SHELL".into(), "/bin/sh".into()),
        ("USER".into(), "offline-fixture".into()),
        ("LOGNAME".into(), "offline-fixture".into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
    ]
}
