use crate::host::LocalProcessHost;
use crate::output::failure;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use swallowtail_runtime::{
    BoxFuture, LeaseCleanupAuthority, ResourceAccess, ResourceLease, ResourceRepresentation,
    RuntimeFailure, WorkingResourceIoService, WorkingResourceReadRequest, WorkingResourceText,
    WorkingResourceWriteRequest,
};

const MAXIMUM_READ_BYTES: usize = 1024 * 1024;
const MAXIMUM_WRITE_BYTES: usize = 1024 * 1024;

impl WorkingResourceIoService for LocalProcessHost {
    fn read_text(
        &self,
        lease: &ResourceLease,
        request: WorkingResourceReadRequest,
    ) -> BoxFuture<'static, Result<WorkingResourceText, RuntimeFailure>> {
        let result = self.read_working_resource_text(lease, &request);
        Box::pin(async move { result })
    }

    fn write_text(
        &self,
        lease: &ResourceLease,
        request: WorkingResourceWriteRequest,
    ) -> BoxFuture<'static, Result<(), RuntimeFailure>> {
        let result = self.write_working_resource_text(lease, &request);
        Box::pin(async move { result })
    }
}

impl LocalProcessHost {
    fn read_working_resource_text(
        &self,
        lease: &ResourceLease,
        request: &WorkingResourceReadRequest,
    ) -> Result<WorkingResourceText, RuntimeFailure> {
        if !self.resource_lease_issuer.owns(lease)
            || !matches!(
                lease.access(),
                ResourceAccess::Read | ResourceAccess::ReadWrite
            )
            || lease.representation() != ResourceRepresentation::Filesystem
        {
            return Err(failure(
                "swallowtail.local_resource_io.lease_rejected",
                "Working-resource read requires a filesystem read lease from this host",
            ));
        }
        if request.maximum_bytes().get() > MAXIMUM_READ_BYTES {
            return Err(failure(
                "swallowtail.local_resource_io.byte_limit_rejected",
                "Working-resource read exceeds the local host byte limit",
            ));
        }
        if request.line() == Some(0) || request.limit() == Some(0) {
            return Err(failure(
                "swallowtail.local_resource_io.line_range_rejected",
                "Working-resource line ranges are one-based and non-zero",
            ));
        }
        let root = self.approved_root(lease)?;
        let locator = Path::new(request.locator().as_host_value());
        let candidate = if locator.is_absolute() {
            locator.to_path_buf()
        } else {
            root.join(locator)
        };
        let target = candidate.canonicalize().map_err(|_| {
            failure(
                "swallowtail.local_resource_io.file_unavailable",
                "Working-resource file is unavailable",
            )
        })?;
        if !target.starts_with(&root) || !target.is_file() {
            return Err(failure(
                "swallowtail.local_resource_io.boundary_rejected",
                "Working-resource read escaped the approved filesystem boundary",
            ));
        }
        let file = fs::File::open(target).map_err(|_| {
            failure(
                "swallowtail.local_resource_io.file_unavailable",
                "Working-resource file is unavailable",
            )
        })?;
        let maximum = request.maximum_bytes().get();
        let bytes = read_working_resource_bytes(file.take((maximum + 1) as u64))?;
        if bytes.len() > maximum {
            return Err(failure(
                "swallowtail.local_resource_io.byte_limit_exceeded",
                "Working-resource file exceeds the approved read limit",
            ));
        }
        let content = decode_working_resource_text(bytes)?;
        let content = select_lines(&content, request.line(), request.limit());
        WorkingResourceText::new(content, request.maximum_bytes()).map_err(|_| {
            failure(
                "swallowtail.local_resource_io.byte_limit_exceeded",
                "Working-resource result exceeds the approved read limit",
            )
        })
    }

    fn write_working_resource_text(
        &self,
        lease: &ResourceLease,
        request: &WorkingResourceWriteRequest,
    ) -> Result<(), RuntimeFailure> {
        if !self.resource_lease_issuer.owns(lease)
            || lease.access() != ResourceAccess::ReadWrite
            || lease.representation() != ResourceRepresentation::Filesystem
        {
            return Err(failure(
                "swallowtail.local_resource_io.lease_rejected",
                "Working-resource write requires a filesystem read-write lease from this host",
            ));
        }
        if request.content().byte_len() > MAXIMUM_WRITE_BYTES {
            return Err(failure(
                "swallowtail.local_resource_io.byte_limit_rejected",
                "Working-resource write exceeds the local host byte limit",
            ));
        }
        let root = self.approved_root(lease)?;
        let locator = Path::new(request.locator().as_host_value());
        reject_parent_components(locator)?;
        let private = lease.cleanup_authority() == LeaseCleanupAuthority::OperationScope;
        let parent = write_parent_within_root(&root, locator, private)?;
        let file_name = locator.file_name().ok_or_else(|| {
            failure(
                "swallowtail.local_resource_io.boundary_rejected",
                "Working-resource write target is invalid",
            )
        })?;
        let target = parent.join(file_name);
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(failure(
                    "swallowtail.local_resource_io.boundary_rejected",
                    "Working-resource write target is not a regular file",
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(failure(
                    "swallowtail.local_resource_io.file_unavailable",
                    "Working-resource write target is unavailable",
                ));
            }
        }
        if private {
            crate::materialization::create_or_replace_private_file(
                &target,
                request.content().as_driver_value().as_bytes(),
            )?;
        } else {
            fs::write(&target, request.content().as_driver_value()).map_err(|_| {
                failure(
                    "swallowtail.local_resource_io.write_failed",
                    "Working-resource text replacement failed",
                )
            })?;
        }
        Ok(())
    }

    fn approved_root(&self, lease: &ResourceLease) -> Result<PathBuf, RuntimeFailure> {
        let root = self
            .approvals
            .working_resources
            .get(lease.reference())
            .cloned()
            .or_else(|| {
                self.materialization
                    .working_resource_path(lease.scope(), lease.reference())
            })
            .ok_or_else(|| {
                failure(
                    "swallowtail.local_resource_io.resource_not_approved",
                    "Working-resource lease is not approved for this scope",
                )
            })?;
        canonical_directory(&root)
    }
}

fn read_working_resource_bytes(mut reader: impl Read) -> Result<Vec<u8>, RuntimeFailure> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).map_err(|_| {
        failure(
            "swallowtail.local_resource_io.read_failed",
            "Working-resource file could not be read",
        )
    })?;
    Ok(bytes)
}

fn decode_working_resource_text(bytes: Vec<u8>) -> Result<String, RuntimeFailure> {
    String::from_utf8(bytes).map_err(|_| {
        failure(
            "swallowtail.local_resource_io.text_unavailable",
            "Working-resource file is not available as UTF-8 text",
        )
    })
}

include!("working_resource_io/path.rs");

#[cfg(test)]
mod tests {
    use super::{decode_working_resource_text, read_working_resource_bytes};
    use std::io::{self, Read};

    struct FailingReader;

    impl Read for FailingReader {
        fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("fixture read failure"))
        }
    }

    #[test]
    fn read_io_failures_have_a_distinct_diagnostic_from_invalid_utf8() {
        let read_error =
            read_working_resource_bytes(FailingReader).expect_err("reader failure is reported");
        let text_error = decode_working_resource_text(vec![0xff])
            .expect_err("invalid UTF-8 remains unavailable as text");

        assert_eq!(
            read_error.diagnostic().code(),
            "swallowtail.local_resource_io.read_failed"
        );
        assert_eq!(
            text_error.diagnostic().code(),
            "swallowtail.local_resource_io.text_unavailable"
        );
    }
}
