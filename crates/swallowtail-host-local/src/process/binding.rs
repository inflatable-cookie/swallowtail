use crate::executable_launch::LocalExecutableLaunch;
use crate::host::LocalProcessHost;
use crate::output::failure;
use crate::trusted_runtime::digest_file;
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use swallowtail_runtime::{EXECUTABLE_NOT_FOUND_CODE, ExecutableRef, RuntimeFailure};

const PREFIX: &str = "swallowtail.local.bound-v1:";

impl LocalProcessHost {
    pub(super) fn approved_launch(
        &self,
        executable: &ExecutableRef,
    ) -> Result<&LocalExecutableLaunch, RuntimeFailure> {
        self.approvals.executables.get(executable).ok_or_else(|| {
            failure(
                "swallowtail.local_process.executable_not_approved",
                "Local executable reference is not approved",
            )
        })
    }

    pub(super) fn require_ordinary_launch(
        &self,
        executable: &ExecutableRef,
    ) -> Result<(), RuntimeFailure> {
        if self
            .approvals
            .checked_nodes
            .values()
            .any(|checked| checked.executable == *executable)
        {
            Err(crate::checked_node::denied())
        } else {
            Ok(())
        }
    }

    pub(super) fn bind_launch(
        &self,
        executable: &ExecutableRef,
    ) -> Result<ExecutableRef, RuntimeFailure> {
        let (reference, bound) = resolve(executable)?;
        self.require_ordinary_launch(&reference)?;
        let launch = self.approved_launch(&reference)?;
        if let Some(expected) = bound {
            verify(launch, expected)?;
            return Ok(executable.clone());
        }
        let digest = fingerprint(launch).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                failure(EXECUTABLE_NOT_FOUND_CODE, "Local executable was not found")
            } else {
                failure(
                    "swallowtail.local_process.executable_binding_unavailable",
                    "Local executable artifact could not be bound",
                )
            }
        })?;
        ExecutableRef::new(format!("{PREFIX}{digest}:{}", reference.as_host_value()))
            .map_err(|_| drift())
    }
}

pub(super) fn resolve(
    executable: &ExecutableRef,
) -> Result<(ExecutableRef, Option<&str>), RuntimeFailure> {
    let Some(value) = executable.as_host_value().strip_prefix(PREFIX) else {
        return Ok((executable.clone(), None));
    };
    let (digest, reference) = value.split_once(':').ok_or_else(drift)?;
    let reference = ExecutableRef::new(reference).map_err(|_| drift())?;
    Ok((reference, Some(digest)))
}

pub(super) fn verify(launch: &LocalExecutableLaunch, expected: &str) -> Result<(), RuntimeFailure> {
    match fingerprint(launch) {
        Ok(actual) if actual == expected => Ok(()),
        _ => Err(drift()),
    }
}

fn fingerprint(launch: &LocalExecutableLaunch) -> io::Result<String> {
    let mut digest = Sha256::new();
    hash_file(&mut digest, launch.program())?;
    digest.update([u8::from(launch.script().is_some())]);
    if let Some(script) = launch.script() {
        hash_file(&mut digest, script)?;
    }
    digest.update(launch.prefix_arguments().len().to_le_bytes());
    for argument in launch.prefix_arguments() {
        hash_value(&mut digest, argument);
    }
    for (key, value) in launch.bootstrap_environment() {
        hash_value(&mut digest, key);
        hash_value(&mut digest, value);
    }
    digest.update([u8::from(launch.rejects_node_startup_environment())]);
    let mut encoded = String::with_capacity(64);
    for byte in digest.finalize() {
        let _ = write!(encoded, "{byte:02x}");
    }
    Ok(encoded)
}

fn hash_file(digest: &mut Sha256, path: &Path) -> io::Result<()> {
    if !path.is_absolute() || !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "executable is not an absolute regular file",
        ));
    }
    let mut file = File::open(path)?;
    hash_value(digest, path.as_os_str());
    digest.update(digest_file(&mut file)?);
    Ok(())
}

fn hash_value(digest: &mut Sha256, value: &OsStr) {
    let bytes = value.as_encoded_bytes();
    digest.update(bytes.len().to_le_bytes());
    digest.update(bytes);
}

fn drift() -> RuntimeFailure {
    failure(
        "swallowtail.local_process.executable_binding_mismatch",
        "Local executable no longer matches the bound artifact",
    )
}
