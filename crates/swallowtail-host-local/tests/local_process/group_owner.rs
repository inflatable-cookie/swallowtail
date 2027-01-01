use super::{LocalProcessHost, LocalProcessLimits, block_on, start, temporary_resource};
use nix::fcntl::{FcntlArg, FdFlag, fcntl};
use std::fs::{self, File, TryLockError};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use swallowtail_runtime::{
    ExecutableRef, ProcessRequest, ProcessTreeCompletion, WorkingResourceRef,
};

const FIXTURE_MODE: &str = "SWALLOWTAIL_TEST_GROUP_OWNER";
const OBSERVATION_BOUND: Duration = Duration::from_secs(5);
const FIXTURE_BOUND: Duration = Duration::from_secs(12);

// Close the synthetic FD in the approved payload so the test isolates the
// private group owner. The root and grandchild have independent time limits
// even if the supervising fixture is killed.
const PAYLOAD: &str = r#"
use POSIX ();
my $lock_fd = shift;
POSIX::close($lock_fd) if $lock_fd >= 0;
alarm 20;
my $descendant = fork;
defined $descendant or die "fork: $!";
if ($descendant == 0) {
    alarm 20;
    sleep 20;
    exit 0;
}
open my $pids, '>', 'pids.tmp' or die "pids: $!";
print {$pids} getpgrp(), " ", $$, " ", $descendant;
close $pids or die "pids: $!";
rename 'pids.tmp', 'pids' or die "rename: $!";
if (shift eq "wait") {
    1 while <STDIN>;
} else {
    sleep 20;
}
"#;

#[test]
fn group_owner_parent_fixture() {
    let Ok(mode) = std::env::var(FIXTURE_MODE) else {
        return;
    };
    use std::os::fd::AsRawFd as _;

    let lock = File::create("lock").expect("create synthetic lock");
    lock.try_lock().expect("take synthetic lock");
    fcntl(&lock, FcntlArg::F_SETFD(FdFlag::empty()))
        .expect("make only the fixture lock inheritable");

    let executable = ExecutableRef::new("group-owner-fixture").expect("valid executable");
    let missing = ExecutableRef::new("missing-fixture").expect("valid executable");
    let sibling = WorkingResourceRef::new("group-owner-sibling").expect("valid resource");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable.clone(), "/usr/bin/perl")
        .approve_executable(missing.clone(), "./missing-fixture")
        .approve_working_resource(sibling.clone(), "sibling")
        .build();
    // Failed payload spawn must discard its already-started owner.
    let error = start(&host, ProcessRequest::new(missing))
        .err()
        .expect("missing payload fails to spawn");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.local_process.executable_not_found"
    );
    let children = Command::new("/bin/ps")
        .args(["-ax", "-o", "ppid=,pid=,pgid="])
        .output()
        .expect("observe startup rollback");
    assert!(children.status.success());
    let parent = std::process::id().to_string();
    let children = String::from_utf8(children.stdout).expect("numeric process metadata");
    assert!(
        !children.lines().any(|row| {
            let mut fields = row.split_whitespace();
            matches!(
                (fields.next(), fields.next(), fields.next()),
                (Some(ppid), Some(pid), Some(pgid)) if ppid == parent && pid == pgid
            )
        }),
        "failed payload launch reaps its group owner"
    );

    let request = |fd: i32, mode: &str| {
        ProcessRequest::new(executable.clone()).with_arguments([
            "-e".to_owned(),
            PAYLOAD.to_owned(),
            "--".to_owned(),
            fd.to_string(),
            mode.to_owned(),
        ])
    };
    let process = start(&host, request(lock.as_raw_fd(), &mode)).expect("start primary group");
    drop(lock);

    let sibling = start(&host, request(-1, "wait").with_working_resource(sibling))
        .expect("start sibling group");
    if poll_until(FIXTURE_BOUND, || Path::new("stop").exists()) {
        match mode.as_str() {
            "drop" => drop(process),
            "unwind" => assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _owned = process;
                    panic!("fixture unwinds through the process handle");
                }))
                .is_err()
            ),
            "wait" => {
                block_on(process.close_stdin()).expect("close stdin");
                let exit = block_on(process.wait()).expect("wait for successful cleanup");
                assert!(exit.success());
                assert_eq!(exit.tree_completion(), ProcessTreeCompletion::RootOnly);
            }
            "exit" => std::process::exit(0),
            _ => panic!("unknown fixture mode"),
        }
        fs::write("cleanup-returned", "").expect("publish cleanup return");
        let _ = poll_until(FIXTURE_BOUND, || Path::new("finish").exists());
    } else {
        drop(process);
    }
    block_on(sibling.close_stdin()).expect("close sibling stdin");
    assert!(
        block_on(sibling.wait())
            .expect("join sibling cleanup")
            .success()
    );
}

#[test]
fn group_owner_does_not_retain_inheritable_lock_and_handle_drop_cleans_up() {
    observe_handle_cleanup("drop");
}

#[test]
fn group_owner_is_cleaned_up_on_handle_unwind() {
    observe_handle_cleanup("unwind");
}

#[test]
fn awaited_close_reaps_group_owner_and_root_before_publishing_exit() {
    observe_handle_cleanup("wait");
}

fn observe_handle_cleanup(mode: &str) {
    let directory = temporary_resource();
    let path = directory.path();
    fs::create_dir(path.join("sibling")).expect("make private sibling fixture directory");
    let mut fixture = Fixture::spawn(path, mode);
    let main = read_pids(path);
    let sibling = read_pids(&path.join("sibling"));
    for (pids, label) in [(main, "primary"), (sibling, "sibling")] {
        assert!(pids.into_iter().all(is_live), "{label} group started");
    }

    // Delay the assertion until after cleanup so a regression also reaps the
    // old long-lived owner. The independently opened file must take the lock.
    let probe = File::options()
        .read(true)
        .write(true)
        .open(path.join("lock"))
        .expect("open fixture lock");
    let lock_released = poll_until(Duration::from_secs(1), || match probe.try_lock() {
        Ok(()) => true,
        Err(TryLockError::WouldBlock) => false,
        Err(error) => panic!("independent lock probe failed: {error}"),
    });
    let owner_was_alive = is_live(main[0]);

    fs::write(path.join("stop"), "").expect("trigger handle cleanup");
    assert!(
        await_condition(|| path.join("cleanup-returned").exists()),
        "{mode} returns"
    );
    if mode == "wait" {
        for pid in &main[..2] {
            assert!(
                process_state(*pid).is_none(),
                "awaited close reaps owned child {pid}"
            );
        }
    }
    for (pid, label) in main.into_iter().zip(["owner", "root", "descendant"]) {
        assert!(
            await_condition(|| !is_live(pid)),
            "{mode} stops {label} {pid}"
        );
    }
    for pid in sibling {
        assert!(is_live(pid), "cleanup leaves sibling member {pid} running");
    }

    fs::write(path.join("finish"), "").expect("release controller");
    assert!(fixture.wait().expect("fixture exits promptly").success());
    assert!(
        lock_released,
        "independent probe could not reacquire the synthetic lock while its owner was alive"
    );
    assert!(owner_was_alive, "lock was probed with the owner running");
}

fn read_pids(path: &Path) -> [u32; 3] {
    let manifest = path.join("pids");
    assert!(
        await_condition(|| manifest.exists()),
        "fixture PID marker appears"
    );
    fs::read_to_string(manifest)
        .expect("read complete PID marker")
        .split_whitespace()
        .map(|field| field.parse().expect("valid fixture PID"))
        .collect::<Vec<_>>()
        .try_into()
        .expect("owner, root and descendant PIDs")
}

fn process_state(pid: u32) -> Option<String> {
    let output = Command::new("/bin/ps")
        .args(["-p", &pid.to_string(), "-o", "stat="])
        .output()
        .expect("query the exact fixture PID");
    let state = String::from_utf8(output.stdout).expect("process state is UTF-8");
    if output.status.success() {
        Some(state.trim().to_owned())
    } else {
        assert_eq!(output.status.code(), Some(1));
        assert!(state.trim().is_empty());
        None
    }
}

fn is_live(pid: u32) -> bool {
    process_state(pid).is_some_and(|state| !state.starts_with('Z'))
}

fn await_condition(ready: impl FnMut() -> bool) -> bool {
    poll_until(OBSERVATION_BOUND, ready)
}

fn poll_until(bound: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + bound;
    while !ready() {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
    true
}

struct Fixture {
    child: Child,
    directory: std::path::PathBuf,
}

impl Fixture {
    fn spawn(path: &Path, mode: &str) -> Self {
        let child = Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "group_owner::group_owner_parent_fixture",
                "--nocapture",
            ])
            .env(FIXTURE_MODE, mode)
            .current_dir(path)
            .stdin(Stdio::null())
            .spawn()
            .expect("start isolated supervising fixture");
        Self {
            child,
            directory: path.to_owned(),
        }
    }

    fn wait(&mut self) -> Option<ExitStatus> {
        let mut status = None;
        let _ = await_condition(|| {
            status = self.child.try_wait().expect("observe fixture status");
            status.is_some()
        });
        status
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::write(self.directory.join("stop"), "");
        let _ = fs::write(self.directory.join("finish"), "");
        if self.wait().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
