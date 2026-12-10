use crate::block_on_fixture;
use std::task::{Context, Waker};
use swallowtail_core::{ConfiguredInstanceId, HostServiceKind};
use swallowtail_runtime::{
    DurableStoreDeletionService, DurableStoreError, DurableStoreIdentity, HostServices,
    ProcessHandle, ProcessRequest, ScopeId,
};

/// Exercises a durable-store host and a separately authorized deletion port.
///
/// Each composition must use the same persistent backing and approve
/// `instance`. The process must stay live until `finish` makes it exit.
pub fn assert_durable_store_lifecycle(
    instance: ConfiguredInstanceId,
    compose: impl Fn() -> (HostServices, Box<dyn DurableStoreDeletionService>),
    request: ProcessRequest,
    finish: impl FnOnce(&dyn ProcessHandle),
) {
    let (services, _) = compose();
    assert!(
        services
            .available_kinds()
            .contains(&HostServiceKind::DurableStore)
    );
    let service = services
        .durable_store()
        .expect("durable store service is registered");
    let unknown = ConfiguredInstanceId::new("fixture.unapproved").expect("valid fixture instance");
    assert_eq!(
        block_on_fixture(service.open(unknown.clone())),
        Err(DurableStoreError::InstanceNotApproved),
    );
    let store = block_on_fixture(service.open(instance.clone())).expect("store opens");
    let wrong_instance =
        DurableStoreIdentity::new(unknown, store.id().clone(), store.generation().clone());
    let scope = ScopeId::new("fixture.durable-store").expect("valid fixture scope");
    let process = block_on_fixture(service.launch(scope.clone(), store.clone(), request.clone()))
        .expect("process starts with custody");

    let mut wait = process.wait();
    assert!(
        wait.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    drop(wait);
    drop(services);

    let (services, deletion) = compose();
    let service = services.durable_store().expect("recomposed store service");
    assert_eq!(
        block_on_fixture(deletion.delete(wrong_instance)),
        Err(DurableStoreError::InstanceNotApproved)
    );
    assert_eq!(
        block_on_fixture(service.open(instance.clone())),
        Err(DurableStoreError::InUse)
    );
    assert!(matches!(
        block_on_fixture(service.launch(scope.clone(), store.clone(), request.clone())),
        Err(DurableStoreError::InUse)
    ));
    assert_eq!(
        block_on_fixture(deletion.delete(store.clone())),
        Err(DurableStoreError::InUse)
    );
    finish(process.as_ref());
    block_on_fixture(process.wait()).expect("exit is observed");
    assert_eq!(
        block_on_fixture(service.open(instance.clone())),
        Ok(store.clone())
    );

    block_on_fixture(deletion.delete(store.clone())).expect("authorized deletion succeeds");
    let replacement = block_on_fixture(service.open(instance)).expect("replacement opens");
    assert_eq!(replacement.id(), store.id());
    assert_ne!(replacement.generation(), store.generation());
    assert!(matches!(
        block_on_fixture(service.launch(scope, store.clone(), request)),
        Err(DurableStoreError::StaleGeneration)
    ));
    assert_eq!(
        block_on_fixture(deletion.delete(store)),
        Err(DurableStoreError::StaleGeneration)
    );
    assert_eq!(
        block_on_fixture(service.open(replacement.instance().clone())),
        Ok(replacement)
    );
}
