use std::sync::Arc;
use swallowtail_core::ConfiguredInstanceId;
use swallowtail_runtime::{ExecutableRef, ProcessExit, ProcessRequest};
use swallowtail_testkit::{
    FakeDurableStore, FakeHost, ScriptedProcess, ScriptedProcessService,
    assert_durable_store_lifecycle,
};

#[test]
fn fake_host_obeys_durable_store_contract() {
    let process = ScriptedProcess::new().with_wait_pending();
    let processes = Arc::new(ScriptedProcessService::with_process(process.clone()));
    let instance = ConfiguredInstanceId::new("fixture.durable-store").expect("instance");
    let store = Arc::new(FakeDurableStore::new([instance.clone()], processes.clone()));
    assert_durable_store_lifecycle(
        instance,
        || {
            let services = FakeHost::new()
                .with_process_service(processes.clone())
                .with_durable_store(store.clone())
                .services();
            (services, Box::new(store.deletion()))
        },
        ProcessRequest::new(ExecutableRef::new("fixture.process").expect("executable")),
        |_| process.complete_wait(Ok(ProcessExit::new(true, Some(0)))),
    );
    assert_eq!(processes.start_count(), 1);
}
