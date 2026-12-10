use std::sync::mpsc;
use std::time::Duration;
use swallowtail_runtime::{ScopeId, ScopedTaskService};
use swallowtail_testkit::FakeTaskService;

#[test]
fn threaded_join_allows_current_thread_runtime_to_release_the_worker() {
    let service = FakeTaskService::threaded();
    let (release, wait) = mpsc::channel();
    let task = service
        .spawn(
            ScopeId::new("current-thread-join").expect("valid scope"),
            Box::pin(async move {
                // This timeout is independent of the executor being tested.
                wait.recv_timeout(Duration::from_secs(2))
                    .expect("the executor must be free to drive the peer");
            }),
        )
        .expect("worker starts");

    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("current-thread runtime")
        .block_on(async {
            let peer = tokio::spawn(async move { release.send(()) });
            task.join().await.expect("worker joins after peer runs");
            peer.await
                .expect("peer completes")
                .expect("peer releases worker");
        });
    assert_eq!(service.joined_count(), 1);
}
