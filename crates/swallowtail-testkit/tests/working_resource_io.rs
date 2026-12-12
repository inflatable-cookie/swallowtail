use std::num::NonZeroUsize;
use swallowtail_runtime::{
    ResourceAccess, ResourceRepresentation, ScopeId, WorkingResourceLocator,
    WorkingResourceReadRequest, WorkingResourceRef, WorkingResourceText,
    WorkingResourceWriteRequest,
};
use swallowtail_testkit::{RecordedHostCall, RecordingHostServices, poll_immediate};

#[test]
fn recording_resource_ports_reject_foreign_leases_before_recording_io() {
    let first = RecordingHostServices::default();
    let second = RecordingHostServices::default();
    let reference = WorkingResourceRef::new("workspace.shared").expect("valid reference");
    let scope = ScopeId::new("shared-scope").expect("valid scope");
    let resolve = |host: &RecordingHostServices| {
        poll_immediate(
            host.services()
                .working_resource()
                .expect("resource port")
                .resolve(
                    scope.clone(),
                    reference.clone(),
                    ResourceAccess::ReadWrite,
                    ResourceRepresentation::Filesystem,
                ),
        )
        .expect("recording host issues the lease")
    };
    let first_lease = resolve(&first);
    let second_lease = resolve(&second);

    let io = second
        .services()
        .working_resource_io()
        .expect("resource I/O port");
    let locator = WorkingResourceLocator::new("file.txt").expect("valid locator");
    let bound = NonZeroUsize::new(64).expect("non-zero");
    let read = WorkingResourceReadRequest::new(locator.clone(), bound);
    let write = WorkingResourceWriteRequest::new(
        locator,
        WorkingResourceText::new("update".to_owned(), bound).expect("bounded text"),
    );
    let read_error = poll_immediate(io.read_text(&first_lease, read.clone()))
        .expect_err("foreign lease cannot read");
    let write_error = poll_immediate(io.write_text(&first_lease, write.clone()))
        .expect_err("foreign lease cannot write");
    for error in [read_error, write_error] {
        assert_eq!(
            error.diagnostic().code(),
            "fixture.resource_lease_issuer_mismatch"
        );
    }
    assert_eq!(second.count(RecordedHostCall::WorkingResourceReadText), 0);
    assert_eq!(second.count(RecordedHostCall::WorkingResourceWriteText), 0);
    poll_immediate(io.read_text(&second_lease, read)).expect("issuing host can read");
    poll_immediate(io.write_text(&second_lease, write)).expect("issuing host can write");
}

#[test]
fn recording_resource_io_rejects_leases_with_unsupported_access_or_representation() {
    let host = RecordingHostServices::default();
    let reference = WorkingResourceRef::new("workspace.shared").expect("valid reference");
    let scope = ScopeId::new("shared-scope").expect("valid scope");
    let resolve = |access, representation| {
        poll_immediate(
            host.services()
                .working_resource()
                .expect("resource port")
                .resolve(scope.clone(), reference.clone(), access, representation),
        )
        .expect("recording host issues the lease")
    };
    let locator = WorkingResourceLocator::new("file.txt").expect("valid locator");
    let bound = NonZeroUsize::new(64).expect("non-zero");
    let read = || WorkingResourceReadRequest::new(locator.clone(), bound);
    let write = || {
        WorkingResourceWriteRequest::new(
            locator.clone(),
            WorkingResourceText::new("update".to_owned(), bound).expect("bounded text"),
        )
    };
    let io = host
        .services()
        .working_resource_io()
        .expect("resource I/O port");

    let stream_read_lease = resolve(ResourceAccess::Read, ResourceRepresentation::Stream);
    assert_eq!(
        poll_immediate(io.read_text(&stream_read_lease, read()))
            .expect_err("reads require filesystem representation")
            .diagnostic()
            .code(),
        "fixture.resource_lease_rejected"
    );

    let read_only_lease = resolve(ResourceAccess::Read, ResourceRepresentation::Filesystem);
    assert_eq!(
        poll_immediate(io.write_text(&read_only_lease, write()))
            .expect_err("writes require read-write access")
            .diagnostic()
            .code(),
        "fixture.resource_lease_rejected"
    );

    let bounded_bytes_lease = resolve(
        ResourceAccess::ReadWrite,
        ResourceRepresentation::BoundedBytes,
    );
    assert_eq!(
        poll_immediate(io.write_text(&bounded_bytes_lease, write()))
            .expect_err("writes require filesystem representation")
            .diagnostic()
            .code(),
        "fixture.resource_lease_rejected"
    );
    assert_eq!(host.count(RecordedHostCall::WorkingResourceReadText), 0);
    assert_eq!(host.count(RecordedHostCall::WorkingResourceWriteText), 0);
}
