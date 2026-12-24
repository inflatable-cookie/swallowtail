use super::support::block_on;
use super::{operation_data, runtime_turn, watcher_host, watcher_owning_turn};
use std::future::Future;
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use swallowtail_core::{
    WatcherCleanupCause, WatcherLifecyclePhase, WatcherRequester, WatcherTerminalCause,
};
use swallowtail_runtime::{CleanupOutcome, WatcherWaitOptions, WatcherWaitRepresentation};

#[test]
fn watcher_stop_is_idempotent_and_wait_reports_the_joined_stop() {
    let local = watcher_host("wait-for-eof", 2);
    let watcher = local
        .services()
        .watcher()
        .expect("local composition includes watcher");
    let turn = runtime_turn("turn-stop");
    let owning_turn = watcher_owning_turn("turn-stop");
    let watcher_id = block_on(watcher.accept_start(
        turn,
        WatcherRequester::Model,
        operation_data("wait-for-eof-operation"),
    ))
    .expect("stoppable watcher starts")
    .watcher_id()
    .clone();

    let (acknowledgement, stopped) =
        block_on(watcher.request_stop(owning_turn.clone(), watcher_id.clone()))
            .expect("first stop is accepted");
    assert_eq!(
        acknowledgement,
        swallowtail_runtime::WatcherStopAcknowledgement::Stopped
    );
    assert_eq!(stopped.phase(), WatcherLifecyclePhase::Terminal);
    assert_eq!(
        stopped.terminal_cause(),
        Some(WatcherTerminalCause::Stopped)
    );
    let (repeat, repeated_snapshot) =
        block_on(watcher.request_stop(owning_turn.clone(), watcher_id.clone()))
            .expect("repeated stop is idempotent");
    assert_eq!(
        repeat,
        swallowtail_runtime::WatcherStopAcknowledgement::AlreadyTerminal(
            WatcherTerminalCause::Stopped
        )
    );
    assert_eq!(repeated_snapshot.phase(), WatcherLifecyclePhase::Terminal);
    assert_eq!(
        block_on(watcher.wait(owning_turn, watcher_id, WatcherWaitOptions::default(),))
            .expect("stop joins before wait resolves"),
        WatcherWaitRepresentation::Satisfied(WatcherTerminalCause::Stopped)
    );
}

#[test]
fn watcher_operator_stop_is_idempotent_against_the_same_registry() {
    let local = watcher_host("wait-for-eof", 2);
    let watcher = local
        .services()
        .watcher()
        .expect("local composition includes watcher");
    let turn = runtime_turn("turn-operator-stop");
    let owning_turn = watcher_owning_turn("turn-operator-stop");
    let watcher_id = block_on(watcher.accept_start(
        turn,
        WatcherRequester::Operator,
        operation_data("wait-for-eof-operation"),
    ))
    .expect("operator-started watcher starts")
    .watcher_id()
    .clone();

    let (acknowledgement, stopped) =
        block_on(watcher.request_stop(owning_turn.clone(), watcher_id.clone()))
            .expect("operator stop is accepted");
    assert_eq!(
        acknowledgement,
        swallowtail_runtime::WatcherStopAcknowledgement::Stopped
    );
    assert_eq!(stopped.phase(), WatcherLifecyclePhase::Terminal);
    assert_eq!(
        stopped.terminal_cause(),
        Some(WatcherTerminalCause::Stopped)
    );
    let (repeat, repeated_snapshot) =
        block_on(watcher.request_stop(owning_turn.clone(), watcher_id.clone()))
            .expect("repeated operator stop is idempotent");
    assert_eq!(
        repeat,
        swallowtail_runtime::WatcherStopAcknowledgement::AlreadyTerminal(
            WatcherTerminalCause::Stopped
        )
    );
    assert_eq!(repeated_snapshot.phase(), WatcherLifecyclePhase::Terminal);
    assert_eq!(
        block_on(watcher.wait(owning_turn, watcher_id, WatcherWaitOptions::default(),))
            .expect("operator stop joins before wait resolves"),
        WatcherWaitRepresentation::Satisfied(WatcherTerminalCause::Stopped)
    );
}

#[test]
fn watcher_capacity_and_foreign_stop_fail_closed() {
    let local = watcher_host("wait-for-eof", 1);
    let watcher = local
        .services()
        .watcher()
        .expect("local composition includes watcher");
    let operation = operation_data("wait-for-eof-operation");
    let turn = runtime_turn("turn-capacity");
    let first =
        block_on(watcher.accept_start(turn.clone(), WatcherRequester::Operator, operation.clone()))
            .expect("first watcher starts");
    let capacity = block_on(watcher.accept_start(turn, WatcherRequester::Model, operation))
        .expect_err("second watcher must exceed the host turn bound");
    assert_eq!(
        capacity.diagnostic().code(),
        "swallowtail.local_watcher.capacity_rejected"
    );

    let foreign_started = block_on(watcher.accept_start(
        runtime_turn("turn-foreign"),
        WatcherRequester::Model,
        operation_data("wait-for-eof-operation"),
    ))
    .expect("foreign turn watcher starts");
    let foreign = block_on(watcher.request_stop(
        watcher_owning_turn("turn-foreign"),
        first.watcher_id().clone(),
    ))
    .expect_err("foreign owning turn cannot stop a watcher");
    assert_eq!(
        foreign.diagnostic().code(),
        "swallowtail.local_watcher.identity_rejected"
    );

    let (snapshots, cleanup) = block_on(watcher.stop_and_join_all(
        runtime_turn("turn-capacity"),
        WatcherCleanupCause::Cancelled,
    ))
    .expect("turn cleanup joins the owned watcher");
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].phase(), WatcherLifecyclePhase::Joined);
    assert_eq!(
        snapshots[0].terminal_cause(),
        Some(WatcherTerminalCause::Cancelled)
    );
    let (_, foreign_cleanup) = block_on(
        watcher.stop_and_join_all(runtime_turn("turn-foreign"), WatcherCleanupCause::Cancelled),
    )
    .expect("foreign turn cleanup joins its own watcher");
    assert_eq!(foreign_cleanup, CleanupOutcome::Clean);
    assert_eq!(foreign_started.accepted_by(), WatcherRequester::Model);
}

#[test]
fn watcher_stop_and_join_retires_owned_identities() {
    let local = watcher_host("wait-for-eof", 2);
    let watcher = local
        .services()
        .watcher()
        .expect("local composition includes watcher");
    let turn = runtime_turn("turn-tree");
    let owning_turn = watcher_owning_turn("turn-tree");
    let watcher_id = block_on(watcher.accept_start(
        turn.clone(),
        WatcherRequester::Operator,
        operation_data("wait-for-eof-operation"),
    ))
    .expect("managed watcher starts")
    .watcher_id()
    .clone();

    let (snapshots, cleanup) =
        block_on(watcher.stop_and_join_all(turn, WatcherCleanupCause::TimedOut))
            .expect("deadline cleanup stops and joins managed work");
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert_eq!(snapshots[0].watcher_id(), &watcher_id);
    assert_eq!(snapshots[0].phase(), WatcherLifecyclePhase::Joined);
    assert_eq!(
        snapshots[0].terminal_cause(),
        Some(WatcherTerminalCause::TimedOut)
    );
    let failure = block_on(watcher.inspect(owning_turn.clone(), watcher_id.clone()))
        .expect_err("retired turn rejects stale inspect controls");
    assert_eq!(
        failure.diagnostic().code(),
        "swallowtail.local_watcher.turn_retired"
    );
    let failure = block_on(watcher.list(owning_turn.clone()))
        .expect_err("retired turn rejects stale list controls");
    assert_eq!(
        failure.diagnostic().code(),
        "swallowtail.local_watcher.turn_retired"
    );
    let failure = block_on(watcher.wait(
        owning_turn.clone(),
        watcher_id.clone(),
        WatcherWaitOptions::default(),
    ))
    .expect_err("retired turn rejects stale wait controls");
    assert_eq!(
        failure.diagnostic().code(),
        "swallowtail.local_watcher.turn_retired"
    );
    let failure = block_on(watcher.request_stop(owning_turn, watcher_id))
        .expect_err("retired turn rejects stale stop controls");
    assert_eq!(
        failure.diagnostic().code(),
        "swallowtail.local_watcher.turn_retired"
    );
    local
        .shutdown_task_reapers()
        .expect("watcher host task reapers shut down");
}

#[test]
fn watcher_wait_is_pending_before_poll_and_drop_allows_deadline_cleanup() {
    let local = watcher_host("wait-for-eof", 2);
    let watcher = local
        .services()
        .watcher()
        .expect("local composition includes watcher");
    let turn = runtime_turn("turn-wait-pending");
    let owning_turn = watcher_owning_turn("turn-wait-pending");
    let watcher_id = block_on(watcher.accept_start(
        turn.clone(),
        WatcherRequester::Model,
        operation_data("wait-for-eof-operation"),
    ))
    .expect("watcher starts")
    .watcher_id()
    .clone();

    let started = std::time::Instant::now();
    let mut wait = Box::pin(watcher.wait(owning_turn, watcher_id, WatcherWaitOptions::default()));
    let waker = Waker::noop();
    let mut context = Context::from_waker(waker);
    assert!(matches!(wait.as_mut().poll(&mut context), Poll::Pending));
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "wait construction and its first poll must not join synchronously"
    );
    drop(wait);

    let (snapshots, cleanup) =
        block_on(watcher.stop_and_join_all(turn, WatcherCleanupCause::TimedOut))
            .expect("deadline cleanup joins the dropped wait's watcher");
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert_eq!(snapshots[0].phase(), WatcherLifecyclePhase::Joined);
}

#[test]
fn watcher_process_groups_are_foreign_safe() {
    let local = watcher_host("wait-for-eof", 2);
    let watcher = local
        .services()
        .watcher()
        .expect("local composition includes watcher");
    let first_turn = runtime_turn("turn-foreign-group-a");
    let second_turn = runtime_turn("turn-foreign-group-b");
    let first = block_on(watcher.accept_start(
        first_turn.clone(),
        WatcherRequester::Model,
        operation_data("wait-for-eof-operation"),
    ))
    .expect("first watcher starts");
    let second = block_on(watcher.accept_start(
        second_turn.clone(),
        WatcherRequester::Model,
        operation_data("wait-for-eof-operation"),
    ))
    .expect("second watcher starts");

    let (_, first_cleanup) =
        block_on(watcher.stop_and_join_all(first_turn, WatcherCleanupCause::Cancelled))
            .expect("first group cleans up");
    assert_eq!(first_cleanup, CleanupOutcome::Clean);
    let (acknowledgement, snapshot) = block_on(watcher.request_stop(
        watcher_owning_turn("turn-foreign-group-b"),
        second.watcher_id().clone(),
    ))
    .expect("first group cleanup cannot stop the foreign group");
    assert_eq!(
        acknowledgement,
        swallowtail_runtime::WatcherStopAcknowledgement::Stopped
    );
    assert_eq!(snapshot.watcher_id(), second.watcher_id());
    let (_, second_cleanup) =
        block_on(watcher.stop_and_join_all(second_turn, WatcherCleanupCause::Cancelled))
            .expect("second group cleans up");
    assert_eq!(second_cleanup, CleanupOutcome::Clean);
    assert_ne!(first.watcher_id(), second.watcher_id());
}

#[cfg(unix)]
#[test]
fn watcher_cleanup_stops_cooperative_child_processes() {
    use std::time::{Duration, Instant};
    use swallowtail_core::ExecutionHostId;
    use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
    use swallowtail_runtime::{ProcessRequest, WorkingResourceRef};

    let resource_directory = super::support::temporary_resource();
    let executable = super::support::executable_ref();
    let environment = super::support::environment_ref();
    let resource = WorkingResourceRef::new("fixture.watcher.cooperative-child")
        .expect("working resource is valid");
    let operation = operation_data("sleep-with-cooperative-child-operation");
    let request = ProcessRequest::new(executable.clone())
        .with_arguments(super::support::fixture_arguments())
        .with_environment([environment.clone()])
        .with_working_resource(resource.clone());
    let local = LocalProcessHost::builder(LocalProcessLimits::default())
        .with_watcher_capacity(1)
        .approve_executable(
            executable,
            std::env::current_exe().expect("watcher fixture executable"),
        )
        .approve_environment(
            environment,
            super::support::fixture_environment("sleep-with-cooperative-child"),
        )
        .approve_working_resource(resource, resource_directory.path())
        .approve_watcher_operation(operation.clone(), request)
        .build_services(
            ExecutionHostId::new("fixture.host.watcher.cooperative-child")
                .expect("watcher host id is valid"),
        );
    let watcher = local
        .services()
        .watcher()
        .expect("local composition includes watcher");
    let turn = runtime_turn("turn-cooperative-child");
    let _watcher_id =
        block_on(watcher.accept_start(turn.clone(), WatcherRequester::Operator, operation))
            .expect("cooperative-child watcher starts")
            .watcher_id()
            .clone();

    let pid_path = resource_directory.path().join("cooperative-child.pid");
    let deadline = Instant::now() + Duration::from_secs(2);
    let pid = loop {
        if let Ok(contents) = std::fs::read_to_string(&pid_path) {
            break contents
                .trim()
                .parse::<u32>()
                .expect("cooperative child pid is numeric");
        }
        assert!(
            Instant::now() < deadline,
            "cooperative child pid file was not written"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let initial = query_process(pid)
        .expect("ps observation succeeds before watcher cleanup")
        .expect("cooperative child is present before watcher cleanup");
    assert!(
        !initial.is_zombie(),
        "cooperative child must be live before watcher cleanup: {initial:?}"
    );
    assert!(
        initial.command.ends_with("sleep"),
        "cooperative child identity must be sleep before watcher cleanup: {initial:?}"
    );

    let (snapshots, cleanup) =
        block_on(watcher.stop_and_join_all(turn, WatcherCleanupCause::Cancelled))
            .expect("watcher cleanup joins the managed process group");
    assert_eq!(cleanup, CleanupOutcome::Clean);
    assert_eq!(snapshots[0].phase(), WatcherLifecyclePhase::Joined);
    await_cooperative_child_stopped(&initial, Duration::from_secs(2))
        .expect("cooperative child is stopped with the owned process group");
}

#[cfg(unix)]
#[test]
fn cooperative_child_observation_distinguishes_live_zombie_reused_and_errors() {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    struct ChildGuard(Option<Child>);

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take() {
                if let Ok(pid) = i32::try_from(child.id()) {
                    let _ = kill(Pid::from_raw(pid), Signal::SIGKILL);
                }
                let _ = child.wait();
            }
        }
    }

    // Negative control: a genuinely live child stays LiveSameChild and fails
    // bounded teardown with diagnostic details.
    let live_guard = ChildGuard(Some(
        Command::new("/bin/sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("live control child starts"),
    ));
    let live_pid = live_guard.0.as_ref().expect("live control child").id();
    let live_initial = query_process(live_pid)
        .expect("live control query succeeds")
        .expect("live control child is present");
    match observe_cooperative_child(&live_initial).expect("live control observation succeeds") {
        ChildObservation::LiveSameChild(observed) => {
            assert!(
                observed.matches_identity(&live_initial) && !observed.is_zombie(),
                "live control identity must match: expected={live_initial:?}, observed={observed:?}"
            );
        }
        other => panic!("expected LiveSameChild for live control, got {other:?}"),
    }
    let live_error = await_cooperative_child_stopped(&live_initial, Duration::from_millis(80))
        .expect_err("genuinely live child must fail bounded teardown");
    assert!(
        live_error.message.contains(&live_pid.to_string())
            && live_error.message.contains("remained live"),
        "failure diagnostic must report the live child: {live_error:?}"
    );

    // PID-reuse / identity-mismatch control: a live process at the same PID
    // with a different PGID or start time is classified as PidReused, not live.
    let mismatched_expected = ObservedProcess {
        pgid: live_initial.pgid.wrapping_add(1),
        ..live_initial.clone()
    };
    match observe_cooperative_child(&mismatched_expected)
        .expect("mismatched identity observation succeeds")
    {
        ChildObservation::PidReused(observed) => {
            assert!(
                observed.matches_identity(&live_initial),
                "reused control must return the live process: expected={live_initial:?}, observed={observed:?}"
            );
        }
        other => panic!("expected PidReused for mismatched identity, got {other:?}"),
    }
    drop(live_guard);

    // Exited unreaped PID (zombie) control: a zombie is classified as
    // ExitedZombie (not live) and succeeds immediately, then becomes Absent
    // once reaped.
    let mut zombie_guard = ChildGuard(Some(
        Command::new("/usr/bin/true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("zombie control child starts"),
    ));
    let zombie_pid = zombie_guard.0.as_ref().expect("zombie control child").id();
    let zombie_deadline = Instant::now() + Duration::from_secs(2);
    let zombie_record = loop {
        if let Some(record) = query_process(zombie_pid).expect("zombie query succeeds")
            && record.is_zombie()
        {
            break record;
        }
        assert!(
            Instant::now() < zombie_deadline,
            "zombie control child {zombie_pid} did not enter zombie state"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let zombie_expected = ObservedProcess {
        stat: "S".to_owned(),
        command: "/bin/sleep".to_owned(),
        ..zombie_record.clone()
    };
    match observe_cooperative_child(&zombie_expected).expect("zombie observation succeeds") {
        ChildObservation::ExitedZombie(observed) => {
            assert_eq!(observed.pid, zombie_pid);
            assert!(observed.is_zombie());
        }
        other => panic!("expected ExitedZombie for zombie control, got {other:?}"),
    }
    match await_cooperative_child_stopped(&zombie_expected, Duration::from_millis(100))
        .expect("zombie satisfies cooperative child teardown")
    {
        ChildObservation::ExitedZombie(observed) => {
            assert_eq!(observed.pid, zombie_pid);
            assert!(observed.is_zombie());
        }
        other => panic!("expected ExitedZombie from bounded teardown, got {other:?}"),
    }
    zombie_guard
        .0
        .take()
        .expect("zombie control child")
        .wait()
        .expect("zombie control child reaps");
    assert_eq!(
        observe_cooperative_child(&zombie_expected).expect("reaped observation succeeds"),
        ChildObservation::Absent
    );

    // Observation error control: a failing ps invocation is an error, never
    // silently treated as process disappearance.
    let missing_binary = query_process_with("/nonexistent/swallowtail-ps", std::process::id())
        .expect_err("missing ps binary must return an observation error");
    assert!(
        missing_binary.message.contains("failed to invoke"),
        "observation error diagnostic must report spawn failure: {missing_binary:?}"
    );
    let malformed = parse_ps_row("12345 1 1 S+ incomplete")
        .expect_err("malformed ps row must return an observation error");
    assert!(
        malformed.message.contains("missing expected columns"),
        "malformed row diagnostic must explain parse failure: {malformed:?}"
    );
}

#[cfg(unix)]
#[derive(Clone, Debug, Eq, PartialEq)]
struct ObservedProcess {
    pid: u32,
    ppid: u32,
    pgid: u32,
    stat: String,
    lstart: String,
    command: String,
}

#[cfg(unix)]
impl ObservedProcess {
    fn is_zombie(&self) -> bool {
        self.stat.starts_with('Z')
    }

    fn matches_identity(&self, expected: &Self) -> bool {
        self.pid == expected.pid
            && self.pgid == expected.pgid
            && self.lstart == expected.lstart
            && self.command == expected.command
    }
}

#[cfg(unix)]
#[derive(Clone, Debug, Eq, PartialEq)]
enum ChildObservation {
    Absent,
    ExitedZombie(ObservedProcess),
    PidReused(ObservedProcess),
    LiveSameChild(ObservedProcess),
}

#[cfg(unix)]
#[derive(Clone, Debug, Eq, PartialEq)]
struct ProcessObservationError {
    message: String,
}

#[cfg(unix)]
impl ProcessObservationError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

#[cfg(unix)]
fn query_process(pid: u32) -> Result<Option<ObservedProcess>, ProcessObservationError> {
    query_process_with("/bin/ps", pid)
}

#[cfg(unix)]
fn query_process_with(
    ps_binary: &str,
    pid: u32,
) -> Result<Option<ObservedProcess>, ProcessObservationError> {
    let output = std::process::Command::new(ps_binary)
        .env("LC_ALL", "C")
        .args([
            "-p",
            &pid.to_string(),
            "-o",
            "pid=,ppid=,pgid=,stat=,lstart=,comm=",
        ])
        .output()
        .map_err(|error| {
            ProcessObservationError::new(format!(
                "failed to invoke {ps_binary} for pid {pid}: {error}"
            ))
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        return parse_ps_row(&stdout).map(Some);
    }
    if output.status.code() == Some(1) && stdout.trim().is_empty() && stderr.trim().is_empty() {
        return Ok(None);
    }
    Err(ProcessObservationError::new(format!(
        "{ps_binary} -p {pid} failed with status {:?} (stdout={:?}, stderr={:?})",
        output.status.code(),
        stdout.trim(),
        stderr.trim()
    )))
}

#[cfg(unix)]
fn parse_ps_row(stdout: &str) -> Result<ObservedProcess, ProcessObservationError> {
    let mut lines = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let Some(line) = lines.next() else {
        return Err(ProcessObservationError::new(
            "ps succeeded without emitting a process row",
        ));
    };
    if lines.next().is_some() {
        return Err(ProcessObservationError::new(format!(
            "ps emitted multiple rows for a single pid: {stdout:?}"
        )));
    }
    let mut rest = line;
    let mut fields = Vec::with_capacity(9);
    for _ in 0..9 {
        rest = rest.trim_start();
        let Some(end) = rest.find(char::is_whitespace) else {
            return Err(ProcessObservationError::new(format!(
                "ps row missing expected columns: {line:?}"
            )));
        };
        fields.push(&rest[..end]);
        rest = &rest[end..];
    }
    let command = rest.trim();
    if command.is_empty() {
        return Err(ProcessObservationError::new(format!(
            "ps row missing command column: {line:?}"
        )));
    }
    let pid = fields[0].parse::<u32>().map_err(|error| {
        ProcessObservationError::new(format!("invalid ps pid {:?}: {error}", fields[0]))
    })?;
    let ppid = fields[1].parse::<u32>().map_err(|error| {
        ProcessObservationError::new(format!("invalid ps ppid {:?}: {error}", fields[1]))
    })?;
    let pgid = fields[2].parse::<u32>().map_err(|error| {
        ProcessObservationError::new(format!("invalid ps pgid {:?}: {error}", fields[2]))
    })?;
    Ok(ObservedProcess {
        pid,
        ppid,
        pgid,
        stat: fields[3].to_owned(),
        lstart: fields[4..9].join(" "),
        command: command.to_owned(),
    })
}

#[cfg(unix)]
fn observe_cooperative_child(
    expected: &ObservedProcess,
) -> Result<ChildObservation, ProcessObservationError> {
    match query_process(expected.pid)? {
        None => Ok(ChildObservation::Absent),
        Some(record) if record.is_zombie() => Ok(ChildObservation::ExitedZombie(record)),
        Some(record) if !record.matches_identity(expected) => {
            Ok(ChildObservation::PidReused(record))
        }
        Some(record) => Ok(ChildObservation::LiveSameChild(record)),
    }
}

#[cfg(unix)]
fn await_cooperative_child_stopped(
    expected: &ObservedProcess,
    bound: Duration,
) -> Result<ChildObservation, ProcessObservationError> {
    let started = std::time::Instant::now();
    let deadline = started + bound;
    let mut polls = 0_u32;
    loop {
        polls = polls.saturating_add(1);
        match observe_cooperative_child(expected)? {
            ChildObservation::LiveSameChild(record) => {
                if std::time::Instant::now() >= deadline {
                    return Err(ProcessObservationError::new(format!(
                        "cooperative child {} remained live after {:?} ({polls} polls); expected={expected:?}, observed={record:?}",
                        expected.pid,
                        started.elapsed()
                    )));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            stopped => return Ok(stopped),
        }
    }
}
