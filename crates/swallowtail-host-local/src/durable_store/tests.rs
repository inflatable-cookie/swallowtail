#![allow(clippy::expect_used, reason = "tests assert by panicking")]

use super::*;
use crate::LocalProcessLimits;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use swallowtail_testkit::{ScratchDir, block_on_fixture as run};

fn fixture() -> (ScratchDir, LocalProcessHost, DurableStoreIdentity) {
    let root = ScratchDir::new("durable-store-record");
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).expect("private root");
    let instance = ConfiguredInstanceId::new("fixture.instance").expect("instance");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_durable_store(
            instance.clone(),
            root.path(),
            ExecutableRef::new("fixture.executable").expect("executable"),
        )
        .expect("store approval")
        .build();
    let store = run(host.open(instance)).expect("store opens");
    (root, host, store)
}

#[test]
fn launch_intent_without_a_pid_refuses_launch_and_deletion() {
    let (_root, host, store) = fixture();
    let approval = host.store_approval(store.instance()).expect("approval");
    let mut slot = approval.lock(store.instance(), false).expect("locked slot");
    let State::Ready(generation, _) = slot.state() else {
        panic!("ready generation")
    };
    slot.set_state(State::Ready(generation, Custody::Starting))
        .expect("simulate interrupted start");
    drop(slot);

    assert_eq!(
        run(host.open(store.instance().clone())),
        Err(Error::CustodyUnverified)
    );
    let scope = ScopeId::new("fixture.scope").expect("scope");
    assert!(matches!(
        run(host.launch(
            scope,
            store.clone(),
            ProcessRequest::new(approval.executable.clone())
        )),
        Err(Error::CustodyUnverified)
    ));
    assert_eq!(
        run(host.durable_store_deletion().delete(store)),
        Err(Error::CustodyUnverified)
    );
}

#[test]
fn deletion_marked_before_unlink_requires_retry_with_the_same_generation() {
    let (_root, host, store) = fixture();
    let mut slot = host
        .store_approval(store.instance())
        .expect("approval")
        .lock(store.instance(), false)
        .expect("locked slot");
    let State::Ready(generation, _) = slot.state() else {
        panic!("ready generation")
    };
    slot.set_state(State::Deleting(generation))
        .expect("begin deletion");
    fs::remove_dir_all(slot.generation_path(generation.token))
        .expect("simulate interrupted deletion");
    drop(slot);

    assert_eq!(
        run(host.open(store.instance().clone())),
        Err(Error::DeletionInProgress)
    );
    let deletion = host.durable_store_deletion();
    let stale = DurableStoreIdentity::new(
        store.instance().clone(),
        store.id().clone(),
        swallowtail_runtime::DurableStoreGeneration::new("stale").expect("stale generation"),
    );
    assert_eq!(run(deletion.delete(stale)), Err(Error::StaleGeneration));
    run(deletion.delete(store.clone())).expect("retry completes authorized deletion");
    let replacement = run(host.open(store.instance().clone())).expect("store reopens");
    assert_eq!(replacement.id(), store.id());
    assert_ne!(replacement.generation(), store.generation());
}
