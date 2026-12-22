use super::*;
use crate::workspace_discovery::approved_references::{
    LINK_TEXT, Manifest, Refusal, Selection, expected_receipts,
};

const GUIDE: Selection = SELECTIONS[1];

#[derive(Clone, Copy)]
enum Case {
    ReadAndResume,
    Authority,
    Replacement,
    DuringRevalidation,
    FileLink,
    DirectoryLink,
    HardLink,
    TooLarge,
    Invalidated,
}

#[test]
fn exact_host_reads_use_the_canonical_descriptor_and_recheck_resume() {
    run(Case::ReadAndResume);
}

#[test]
fn host_reference_grants_require_exact_live_approval_and_binding() {
    run(Case::Authority);
}

#[test]
fn host_reference_reads_refuse_replaced_linked_and_oversized_files() {
    for case in [
        Case::Replacement,
        Case::DuringRevalidation,
        Case::FileLink,
        Case::DirectoryLink,
        Case::HardLink,
        Case::TooLarge,
        Case::Invalidated,
    ] {
        run(case);
    }
}

fn run(case: Case) {
    let fixture = Fixture::new();
    approved_references::seed(&fixture.root).unwrap();
    let descriptor = fixture.target.join("SKILL.md");
    let body = fs::read_to_string(&descriptor).unwrap();
    fs::write(&descriptor, format!("{body}{LINK_TEXT}")).unwrap();
    let guide = fixture.root.join(GUIDE.path);
    let process = Arc::new(fixture.peer_with_list_hook(
        fixture.config_reply(),
        vec![fixture.list_reply()],
        matches!(case, Case::Invalidated).then_some(2),
        move |count| {
            if matches!(case, Case::DuringRevalidation) && count == 2 {
                fs::write(&guide, "Changed during the fresh skills/list.").unwrap();
            }
        },
    ));
    let clock = Arc::new(FakeClock::default());
    let connection = RpcConnection::new(
        process.clone(),
        fixture.services.clone().with_time(clock.clone()),
    );
    let refs = [Path::new(REFERENCE)];
    let skills = selection(&refs);
    block_on(async {
        let work = async {
            let snapshot =
                WorkspaceDiscovery::discover(&connection, fixture.binding(&skills), deadline())
                    .await
                    .unwrap();
            match case {
                Case::ReadAndResume => read_and_resume(&fixture, &snapshot).await,
                Case::Authority => {
                    authority(&fixture, &connection, &skills, &snapshot, &clock).await
                }
                _ => changed_target(case, &fixture, &snapshot).await,
            }
            process.close_output();
        };
        futures_util::join!(work, connection.clone().pump());
    });
    assert_eq!(connection.cleanup_outcome(), CleanupOutcome::Clean);
    assert!(!fixture.root.join("reference.marker").exists());
    fixture.release();
}

async fn read_and_resume(fixture: &Fixture, snapshot: &WorkspaceDiscovery<'_>) {
    let mut manifest = Manifest::approve(snapshot, SKILL, &SELECTIONS, deadline()).unwrap();
    let expected = expected_receipts();
    assert_eq!(
        manifest
            .read(snapshot, &fixture.lease, SELECTIONS[0].literal, None)
            .await
            .unwrap(),
        expected[0],
    );
    // Simulate resumed thread provenance without sending a native resume or turn.
    let thread = fixture.instructions();
    snapshot
        .revalidate(deadline(), Some(&thread))
        .await
        .unwrap();
    assert!(matches!(
        manifest
            .read(
                snapshot,
                &fixture.lease,
                SELECTIONS[0].literal,
                Some(&thread)
            )
            .await,
        Err(Refusal::Unapproved)
    ));
    for (selection, expected) in SELECTIONS[1..].iter().zip(&expected[1..]) {
        assert_eq!(
            manifest
                .read(snapshot, &fixture.lease, selection.literal, Some(&thread))
                .await
                .unwrap(),
            *expected,
        );
    }
}

async fn authority(
    fixture: &Fixture,
    connection: &RpcConnection,
    skills: &[SelectedSkill<'_>],
    snapshot: &WorkspaceDiscovery<'_>,
    clock: &FakeClock,
) {
    fs::write(
        fixture._scratch.path().join("outside.md"),
        "Outside the lease.",
    )
    .unwrap();
    for selection in [
        Selection {
            literal: "../../../../outside.md",
            path: "outside.md",
        },
        Selection {
            literal: "/docs/guide.md",
            path: GUIDE.path,
        },
    ] {
        assert!(matches!(
            Manifest::approve(snapshot, SKILL, &[selection], deadline()),
            Err(Refusal::Path)
        ));
    }
    let decoy = Selection {
        literal: SELECTIONS[2].literal,
        path: ".agents/tool-config.json",
    };
    assert!(matches!(
        Manifest::approve(snapshot, SKILL, &[decoy], deadline()),
        Err(Refusal::Unapproved)
    ));

    let mut manifest =
        Manifest::approve(snapshot, SKILL, &[GUIDE, SELECTIONS[2]], deadline()).unwrap();
    for literal in [
        SELECTIONS[0].literal,
        "../../../docs/guide.md",
        "../../../docs/guide.md#other",
        "../../../docs/unapproved.sh",
    ] {
        assert!(matches!(
            manifest.read(snapshot, &fixture.lease, literal, None).await,
            Err(Refusal::Unapproved)
        ));
    }
    let other_host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_working_resource(fixture.resource.clone(), &fixture.root)
        .build();
    let swapped_lease = other_host
        .resolve(
            fixture.scope.clone(),
            fixture.resource.clone(),
            ResourceAccess::ReadWrite,
            ResourceRepresentation::Filesystem,
        )
        .await
        .unwrap();
    assert!(matches!(
        manifest
            .read(snapshot, &swapped_lease, GUIDE.literal, None)
            .await,
        Err(Refusal::Binding)
    ));
    assert_eq!(
        other_host.release(swapped_lease).await,
        CleanupOutcome::NotApplicable
    );

    let fresh = WorkspaceDiscovery::discover(connection, fixture.binding(skills), deadline())
        .await
        .unwrap();
    assert!(matches!(
        manifest
            .read(&fresh, &fixture.lease, GUIDE.literal, None)
            .await,
        Err(Refusal::Binding)
    ));

    manifest.revoke(GUIDE.literal);
    assert!(matches!(
        manifest
            .read(
                snapshot,
                &fixture.lease,
                GUIDE.literal,
                Some(&fixture.instructions())
            )
            .await,
        Err(Refusal::Unapproved)
    ));
    clock.advance_to(deadline().instant().ticks());
    assert!(matches!(
        manifest
            .read(snapshot, &fixture.lease, SELECTIONS[2].literal, None)
            .await,
        Err(Refusal::Expired)
    ));
}

async fn changed_target(case: Case, fixture: &Fixture, snapshot: &WorkspaceDiscovery<'_>) {
    let mut manifest = Manifest::approve(snapshot, SKILL, &[GUIDE], deadline()).unwrap();
    let path = fixture.root.join(GUIDE.path);
    match case {
        Case::Replacement => {
            // Even the exact approved bytes in a new inode are a replacement.
            fs::copy(&path, path.with_extension("replacement")).unwrap();
            fs::rename(path.with_extension("replacement"), &path).unwrap();
        }
        Case::FileLink => {
            fs::rename(&path, path.with_extension("original")).unwrap();
            symlink(path.with_extension("original"), &path).unwrap();
        }
        Case::DirectoryLink => {
            fs::rename(fixture.root.join("docs"), fixture.root.join("moved")).unwrap();
            symlink("moved", fixture.root.join("docs")).unwrap();
        }
        Case::HardLink => fs::hard_link(&path, path.with_extension("alias")).unwrap(),
        Case::TooLarge => fs::write(&path, "x".repeat(1025)).unwrap(),
        Case::DuringRevalidation | Case::Invalidated => {}
        _ => unreachable!(),
    }
    let result = manifest
        .read(
            snapshot,
            &fixture.lease,
            GUIDE.literal,
            Some(&fixture.instructions()),
        )
        .await;
    match case {
        Case::Replacement | Case::DuringRevalidation => {
            assert!(matches!(result, Err(Refusal::Drift)))
        }
        Case::Invalidated => {
            let Err(Refusal::Discovery(failure)) = result else {
                panic!("expected discovery invalidation, got {result:?}");
            };
            refused::<()>(Err(failure), "stale");
        }
        _ => assert!(matches!(result, Err(Refusal::Path))),
    }
}
