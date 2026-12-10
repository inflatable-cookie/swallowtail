use futures_executor::block_on;
use std::fs;
use std::num::NonZeroUsize;
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    ResourceAccess, ResourceRepresentation, ScopeId, WorkingResourceIoService,
    WorkingResourceLocator, WorkingResourceReadRequest, WorkingResourceRef, WorkingResourceService,
    WorkingResourceText, WorkingResourceWriteRequest,
};
use swallowtail_testkit::ScratchDir;

#[test]
fn working_resource_ports_reject_leases_from_another_host_instance() {
    let first = ScratchDir::new("swallowtail-resource-issuer-first");
    let second = ScratchDir::new("swallowtail-resource-issuer-second");
    fs::write(first.path().join("file.txt"), "first").expect("first file");
    fs::write(second.path().join("file.txt"), "second").expect("second file");

    let reference = WorkingResourceRef::new("workspace.shared").expect("valid reference");
    let scope = ScopeId::new("shared-scope").expect("valid scope");
    let build_host = |root| {
        LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_working_resource(reference.clone(), root)
            .build()
    };
    let first_host = build_host(first.path());
    let second_host = build_host(second.path());
    let first_lease = block_on(first_host.resolve(
        scope.clone(),
        reference.clone(),
        ResourceAccess::ReadWrite,
        ResourceRepresentation::Filesystem,
    ))
    .expect("first host issues a lease");
    let second_lease = block_on(second_host.resolve(
        scope,
        reference,
        ResourceAccess::ReadWrite,
        ResourceRepresentation::Filesystem,
    ))
    .expect("second host issues a lease for the same reference");

    let locator = WorkingResourceLocator::new("file.txt").expect("valid locator");
    let bound = NonZeroUsize::new(6).expect("non-zero");
    let read = WorkingResourceReadRequest::new(locator.clone(), bound);
    let write = WorkingResourceWriteRequest::new(
        locator,
        WorkingResourceText::new("update".to_owned(), bound).expect("bounded text"),
    );
    assert_eq!(
        block_on(second_host.read_text(&first_lease, read.clone()))
            .expect_err("foreign lease cannot read the second workspace")
            .diagnostic()
            .code(),
        "swallowtail.local_resource_io.lease_rejected"
    );
    assert_eq!(
        block_on(second_host.write_text(&first_lease, write))
            .expect_err("foreign lease cannot change the second workspace")
            .diagnostic()
            .code(),
        "swallowtail.local_resource_io.lease_rejected"
    );
    let second_clone = second_host.clone();
    assert_eq!(
        block_on(second_clone.read_text(&second_lease, read))
            .expect("the issuing host can read up to the exact bound")
            .as_driver_value(),
        "second"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn reads_enforce_the_bound_when_the_file_contains_more_than_its_metadata_reports() {
    // procfs reports a size of zero for status, whose first line fits the byte
    // limit but whose full contents do not.
    let root = std::path::Path::new("/proc/self");
    assert_eq!(
        fs::metadata(root.join("status"))
            .expect("procfs status")
            .len(),
        0
    );
    let reference = WorkingResourceRef::new("workspace.proc-fixture").expect("valid reference");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(reference.clone(), root)
        .build();
    let lease = block_on(host.resolve(
        ScopeId::new("bounded-read").expect("valid scope"),
        reference,
        ResourceAccess::Read,
        ResourceRepresentation::Filesystem,
    ))
    .expect("approved lease");

    let request = WorkingResourceReadRequest::new(
        WorkingResourceLocator::new("status").expect("valid locator"),
        NonZeroUsize::new(128).expect("non-zero"),
    )
    .with_lines(Some(1), Some(1));
    assert_eq!(
        block_on(host.read_text(&lease, request))
            .expect_err("the entire file must fit even for a single-line request")
            .diagnostic()
            .code(),
        "swallowtail.local_resource_io.byte_limit_exceeded"
    );
}

#[test]
fn reads_stay_bounded_by_the_approved_canonical_root() {
    let fixture = ScratchDir::new("swallowtail-working-resource-io");
    let root = fixture.path().join("workspace");
    let outside = fixture.path().join("outside.txt");
    fs::create_dir_all(root.join("src")).expect("fixture directory is created");
    fs::write(root.join("src/lib.rs"), "one\ntwo\nthree\n").expect("fixture source is written");
    fs::write(&outside, "private outside text").expect("outside fixture is written");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("escaped-link"))
        .expect("fixture symlink is created");

    let reference = WorkingResourceRef::new("workspace.fixture").expect("valid reference");
    let scope = ScopeId::new("working-resource-io-fixture").expect("valid scope");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(reference.clone(), &root)
        .build();
    let lease = block_on(host.resolve(
        scope,
        reference,
        ResourceAccess::Read,
        ResourceRepresentation::Filesystem,
    ))
    .expect("approved lease resolves");

    let read = WorkingResourceReadRequest::new(
        WorkingResourceLocator::new("src/lib.rs").expect("valid locator"),
        NonZeroUsize::new(64).expect("non-zero"),
    )
    .with_lines(Some(2), Some(1));
    let content = block_on(host.read_text(&lease, read)).expect("bounded read succeeds");
    assert_eq!(content.as_driver_value(), "two\n");

    let smaller_bound = WorkingResourceReadRequest::new(
        WorkingResourceLocator::new("src/lib.rs").expect("valid locator"),
        NonZeroUsize::new(4).expect("non-zero"),
    )
    .with_lines(Some(2), Some(1));
    assert_eq!(
        block_on(host.read_text(&lease, smaller_bound))
            .expect_err("the file exceeds the bound even though the selected line fits")
            .diagnostic()
            .code(),
        "swallowtail.local_resource_io.byte_limit_exceeded"
    );

    let traversal = WorkingResourceReadRequest::new(
        WorkingResourceLocator::new("../outside.txt").expect("valid locator"),
        NonZeroUsize::new(64).expect("non-zero"),
    );
    assert_eq!(
        block_on(host.read_text(&lease, traversal))
            .expect_err("traversal fails")
            .diagnostic()
            .code(),
        "swallowtail.local_resource_io.boundary_rejected"
    );

    #[cfg(unix)]
    {
        let symlink = WorkingResourceReadRequest::new(
            WorkingResourceLocator::new("escaped-link").expect("valid locator"),
            NonZeroUsize::new(64).expect("non-zero"),
        );
        assert_eq!(
            block_on(host.read_text(&lease, symlink))
                .expect_err("symlink escape fails")
                .diagnostic()
                .code(),
            "swallowtail.local_resource_io.boundary_rejected"
        );
    }
}

#[test]
fn writes_replace_or_create_regular_files_inside_the_approved_root() {
    let fixture = ScratchDir::new("swallowtail-working-resource-io");
    let root = fixture.path().join("workspace");
    fs::create_dir_all(root.join("src")).expect("fixture directory is created");
    fs::write(root.join("src/existing.rs"), "old").expect("fixture source is written");
    let outside = fixture.path().join("outside.txt");
    fs::write(&outside, "outside").expect("outside fixture is written");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("src/escaped-link"))
        .expect("fixture symlink is created");

    let reference = WorkingResourceRef::new("workspace.write-fixture").expect("valid reference");
    let scope = ScopeId::new("working-resource-write-fixture").expect("valid scope");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(reference.clone(), &root)
        .build();
    let lease = block_on(host.resolve(
        scope,
        reference,
        ResourceAccess::ReadWrite,
        ResourceRepresentation::Filesystem,
    ))
    .expect("approved lease resolves");
    let maximum = NonZeroUsize::new(64).expect("non-zero");

    for (locator, content) in [
        ("src/existing.rs", "replacement"),
        ("src/new.rs", "new file"),
    ] {
        let request = WorkingResourceWriteRequest::new(
            WorkingResourceLocator::new(locator).expect("valid locator"),
            WorkingResourceText::new(content.to_owned(), maximum).expect("bounded content"),
        );
        block_on(host.write_text(&lease, request)).expect("bounded write succeeds");
        assert_eq!(
            fs::read_to_string(root.join(locator)).expect("file is readable"),
            content
        );
    }

    let traversal = WorkingResourceWriteRequest::new(
        WorkingResourceLocator::new("../outside.txt").expect("valid locator"),
        WorkingResourceText::new("changed".to_owned(), maximum).expect("bounded content"),
    );
    assert_eq!(
        block_on(host.write_text(&lease, traversal))
            .expect_err("traversal fails")
            .diagnostic()
            .code(),
        "swallowtail.local_resource_io.boundary_rejected"
    );
    assert_eq!(
        fs::read_to_string(&outside).expect("outside is readable"),
        "outside"
    );

    #[cfg(unix)]
    {
        let symlink = WorkingResourceWriteRequest::new(
            WorkingResourceLocator::new("src/escaped-link").expect("valid locator"),
            WorkingResourceText::new("changed".to_owned(), maximum).expect("bounded content"),
        );
        assert_eq!(
            block_on(host.write_text(&lease, symlink))
                .expect_err("symlink fails")
                .diagnostic()
                .code(),
            "swallowtail.local_resource_io.boundary_rejected"
        );
    }
}

#[test]
fn writes_create_nested_relative_parents_inside_the_approved_root() {
    let fixture = ScratchDir::new("swallowtail-working-resource-io");
    let root = fixture.path().join("workspace");
    fs::create_dir_all(&root).expect("fixture directory is created");
    let reference = WorkingResourceRef::new("workspace.nested-write").expect("valid reference");
    let scope = ScopeId::new("working-resource-nested-write").expect("valid scope");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(reference.clone(), &root)
        .build();
    let lease = block_on(host.resolve(
        scope,
        reference,
        ResourceAccess::ReadWrite,
        ResourceRepresentation::Filesystem,
    ))
    .expect("approved lease resolves");
    let request = WorkingResourceWriteRequest::new(
        WorkingResourceLocator::new(".claude/skills/example/SKILL.md").expect("valid locator"),
        WorkingResourceText::new(
            "nested skill".to_owned(),
            NonZeroUsize::new(64).expect("non-zero"),
        )
        .expect("bounded content"),
    );
    block_on(host.write_text(&lease, request)).expect("nested write succeeds");
    assert_eq!(
        fs::read_to_string(root.join(".claude/skills/example/SKILL.md")).expect("file is readable"),
        "nested skill"
    );
}

#[cfg(unix)]
#[test]
fn temporary_material_is_private_on_a_shared_configured_root() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = ScratchDir::new("swallowtail-working-resource-io");
    let fixture = scratch.path().join("shared-root");
    fs::create_dir(&fixture).expect("shared root is created");
    fs::set_permissions(&fixture, fs::Permissions::from_mode(0o777))
        .expect("shared root is world-accessible");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .with_temporary_root(&fixture)
        .build();
    let scope = ScopeId::new("working-resource-private-temp").expect("valid scope");
    let lease = block_on(host.create_temporary(
        scope,
        ResourceAccess::ReadWrite,
        ResourceRepresentation::Filesystem,
    ))
    .expect("temporary resource is created");
    let root = std::path::PathBuf::from(
        lease
            .filesystem()
            .expect("filesystem path")
            .as_driver_value(),
    );
    assert_eq!(
        fs::metadata(&root)
            .expect("root metadata")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    let request = WorkingResourceWriteRequest::new(
        WorkingResourceLocator::new(".claude/skills/example/SKILL.md").expect("valid locator"),
        WorkingResourceText::new(
            "nested skill".to_owned(),
            NonZeroUsize::new(64).expect("non-zero"),
        )
        .expect("bounded content"),
    );
    block_on(host.write_text(&lease, request)).expect("nested write succeeds");
    let skill = root.join(".claude/skills/example/SKILL.md");
    assert_eq!(
        fs::metadata(root.join(".claude"))
            .expect("claude dir")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(root.join(".claude/skills"))
            .expect("skills dir")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&skill)
            .expect("skill file")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}
