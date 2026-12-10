use std::future::Future;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::task::{Context, Waker};
use std::thread;
use std::time::{Duration, Instant};
use swallowtail_core::ExecutionHostId;
use swallowtail_host_local::{LocalHostServices, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{JoinedTask, ScopeId, ScopedTaskService, TaskRelinquishOutcome};
use swallowtail_testkit::{FakeTaskService, block_on_fixture};

const WAIT: Duration = Duration::from_secs(2);

enum Host {
    Local(Box<LocalHostServices>),
    Fake(FakeTaskService),
}

impl Host {
    fn local() -> Self {
        Self::Local(Box::new(
            LocalProcessHost::builder(LocalProcessLimits::default()).build_services(host_id()),
        ))
    }

    fn fake() -> Self {
        Self::Fake(FakeTaskService::threaded().with_execution_host(host_id()))
    }

    fn tasks(&self) -> &dyn ScopedTaskService {
        match self {
            Self::Local(host) => host.task_service().as_ref(),
            Self::Fake(tasks) => tasks,
        }
    }

    fn settle(&self) {
        match self {
            Self::Local(host) => host.shutdown_task_reapers().expect("local reapers settle"),
            Self::Fake(tasks) => tasks.reap_wait_all(),
        }
    }
}

#[test]
fn same_id_cannot_substitute_a_different_reap_owner() {
    for create in [Host::local as fn() -> Host, Host::fake] {
        let host = create();
        let foreign = create();
        let owning_scope = scope("owner");
        let reservation = host
            .tasks()
            .reserve_reap(owning_scope.clone())
            .expect("reservation");
        assert!(
            foreign
                .tasks()
                .spawn_reapable(reservation, Box::pin(async {}))
                .is_err(),
            "a different lifecycle cannot use the reservation"
        );

        let (task, release, _) = stalled_task(&host, &owning_scope);
        let mut slot = Some(task);
        assert!(
            foreign
                .tasks()
                .relinquish(&owning_scope, &mut slot)
                .is_err(),
            "the execution host ID alone does not convey custody"
        );
        assert!(slot.is_some(), "the caller keeps the task on rejection");
        assert!(host.tasks().relinquish(&scope("other"), &mut slot).is_err());
        assert!(
            slot.is_some(),
            "the caller keeps the task on scope mismatch"
        );
        assert_eq!(
            host.tasks()
                .relinquish(&owning_scope, &mut slot)
                .expect("owner accepts"),
            TaskRelinquishOutcome::AcceptedForReap
        );
        assert!(slot.is_none(), "the accepted handoff clears the slot");
        assert!(host.tasks().relinquish(&owning_scope, &mut slot).is_err());
        release.send(()).expect("release accepted task");
        host.settle();
        foreign.settle();
    }
}

#[test]
fn finished_reserved_tasks_keep_their_join_evidence() {
    for create in [Host::local as fn() -> Host, Host::fake] {
        let host = create();
        let scope = scope("finished");
        let (task, release, _) = stalled_task(&host, &scope);
        release.send(()).expect("release task");
        let deadline = Instant::now() + WAIT;
        while !task.is_finished() {
            assert!(Instant::now() < deadline, "task did not finish");
            thread::yield_now();
        }
        let mut slot = Some(task);
        assert!(host.tasks().relinquish(&scope, &mut slot).is_err());
        block_on_fixture(slot.take().expect("caller retains finished task").join())
            .expect("finished task remains joinable");
        host.settle();
    }
}

#[test]
fn abandoning_an_unpolled_reserved_join_preserves_host_custody() {
    for create in [Host::local as fn() -> Host, Host::fake] {
        assert_join_abandonment_keeps_custody(create(), false);
    }
}

#[test]
fn abandoning_a_pending_reserved_join_preserves_host_custody() {
    for create in [Host::local as fn() -> Host, Host::fake] {
        assert_join_abandonment_keeps_custody(create(), true);
    }
}

fn assert_join_abandonment_keeps_custody(host: Host, poll_once: bool) {
    let (task, release, finished) = stalled_task(&host, &scope("cancelled-join"));
    let (observed, observation) = mpsc::channel();
    let observer = thread::spawn(move || {
        let mut join = task.join();
        let pending = !poll_once
            || Future::poll(join.as_mut(), &mut Context::from_waker(Waker::noop())).is_pending();
        drop(join);
        let _ = observed.send(pending);
    });
    let observed = observation.recv_timeout(WAIT);
    if observed != Ok(true) {
        let _ = release.send(());
    }
    observer.join().expect("observer thread joins");
    assert_eq!(observed, Ok(true), "observer can depart without blocking");

    let (settling, start) = mpsc::channel();
    let (settled, settlement) = mpsc::channel();
    let owner = thread::spawn(move || {
        settling.send(()).expect("test awaits host settlement");
        host.settle();
        let _ = settled.send(());
    });
    start.recv_timeout(WAIT).expect("host starts settling");
    let early_settlement = settlement.recv_timeout(Duration::from_millis(100));
    release.send(()).expect("release task");
    finished.recv_timeout(WAIT).expect("released task finishes");
    if early_settlement == Err(RecvTimeoutError::Timeout) {
        settlement
            .recv_timeout(WAIT)
            .expect("host settles after task exits");
    }
    owner.join().expect("owner thread joins");
    assert_eq!(
        early_settlement,
        Err(RecvTimeoutError::Timeout),
        "the host must still hold its shutdown barrier after the observer departs"
    );
}

fn stalled_task(
    host: &Host,
    scope: &ScopeId,
) -> (Box<dyn JoinedTask>, mpsc::Sender<()>, mpsc::Receiver<()>) {
    let (release, wait) = mpsc::channel();
    let (finished, completion) = mpsc::channel();
    let reservation = host
        .tasks()
        .reserve_reap(scope.clone())
        .expect("reservation");
    let task = host
        .tasks()
        .spawn_reapable(
            reservation,
            Box::pin(async move {
                if wait.recv_timeout(WAIT * 3).is_ok() {
                    let _ = finished.send(());
                }
            }),
        )
        .expect("reserved task starts");
    (task, release, completion)
}

fn host_id() -> ExecutionHostId {
    ExecutionHostId::new("fixture.host.reserved-tasks").expect("valid execution host")
}

fn scope(name: &str) -> ScopeId {
    ScopeId::new(name).expect("valid task scope")
}
