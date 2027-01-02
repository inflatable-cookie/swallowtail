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
#[cfg(feature = "macos-parent-aware-owner")]
const APPROVED_OWNER: &str = "SWALLOWTAIL_TEST_APPROVED_OWNER";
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
    let builder = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable.clone(), "/usr/bin/perl")
        .approve_executable(
            missing.clone(),
            std::env::current_dir()
                .expect("fixture directory")
                .join("missing-fixture"),
        )
        .approve_working_resource(sibling.clone(), "sibling");
    #[cfg(feature = "macos-parent-aware-owner")]
    let builder = match std::env::var_os(APPROVED_OWNER) {
        Some(path) => {
            builder.with_macos_parent_aware_owner(parent_aware::approve(Path::new(&path)))
        }
        None => builder,
    };
    let host = builder.build();
    let request = |fd: i32, mode: &str| {
        ProcessRequest::new(executable.clone()).with_arguments([
            "-e".to_owned(),
            PAYLOAD.to_owned(),
            "--".to_owned(),
            fd.to_string(),
            mode.to_owned(),
            std::env::current_dir()
                .expect("fixture directory")
                .join("payload-identity")
                .display()
                .to_string(),
        ])
    };
    if mode == "startup" {
        assert!(await_condition(|| Path::new("begin-launch").exists()));
        let _process = start(&host, request(lock.as_raw_fd(), "hold")).expect("launch starts");
        let _ = poll_until(FIXTURE_BOUND, || Path::new("finish").exists());
        return;
    }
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

    let rendezvous = std::sync::Barrier::new(2);
    let (process, sibling) = thread::scope(|threads| {
        let fd = lock.as_raw_fd();
        let (host, request) = (&host, &request);
        let rendezvous = &rendezvous;
        let start_sibling = threads.spawn(move || {
            rendezvous.wait();
            start(host, request(fd, "wait").with_working_resource(sibling))
                .expect("start concurrent sibling group")
        });
        rendezvous.wait();
        let process = start(host, request(fd, &mode)).expect("start primary group");
        (process, start_sibling.join().expect("join sibling launch"))
    });
    drop(lock);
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
            "graceful" => {
                block_on(process.request_stop()).expect("request graceful stop");
                let exit = block_on(process.wait()).expect("join graceful cleanup");
                assert!(!exit.success());
                assert_eq!(exit.tree_completion(), ProcessTreeCompletion::RootOnly);
            }
            "exit" => std::process::exit(0),
            "lost" => {
                let error = block_on(process.wait()).expect_err("lost owner reports a failure");
                assert_eq!(
                    error.diagnostic().code(),
                    "swallowtail.local_process.tree_owner_lost"
                );
            }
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
    observe_cleanup(mode, None);
}

fn observe_cleanup(mode: &str, helper: Option<&Path>) {
    let directory = temporary_resource();
    let path = directory.path();
    fs::create_dir(path.join("sibling")).expect("make private sibling fixture directory");
    let mut fixture = Fixture::spawn(path, mode, helper);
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
    if mode == "lost" {
        signal_process(main[0]);
    }
    assert!(
        await_condition(|| path.join("cleanup-returned").exists()),
        "{mode} returns"
    );
    if matches!(mode, "wait" | "graceful") {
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
    observed_pids(path).expect("owner, root and descendant PIDs")
}

fn observed_pids(path: &Path) -> Option<[u32; 3]> {
    fs::read_to_string(path.join("pids"))
        .ok()?
        .split_whitespace()
        .map(|field| field.parse().ok())
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()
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
    fn spawn(path: &Path, mode: &str, helper: Option<&Path>) -> Self {
        let mut command = Command::new(std::env::current_exe().expect("test executable"));
        command
            .args([
                "--exact",
                "group_owner::group_owner_parent_fixture",
                "--nocapture",
            ])
            .env(FIXTURE_MODE, mode)
            .current_dir(path)
            .stdin(Stdio::null());
        #[cfg(feature = "macos-parent-aware-owner")]
        if let Some(helper) = helper {
            command.env(APPROVED_OWNER, parent_aware::bundle(path, helper));
        }
        #[cfg(not(feature = "macos-parent-aware-owner"))]
        assert!(helper.is_none());
        let child = command.spawn().expect("start isolated supervising fixture");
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
        // The payloads have independent alarms. Recover their group anchor
        // as well if the controller was killed or an assertion unwound.
        for directory in [self.directory.clone(), self.directory.join("sibling")] {
            if let Some([owner, ..]) = observed_pids(&directory)
                && fixture_owner_is_live(owner, &directory)
            {
                signal_process(owner);
            }
        }
        #[cfg(feature = "macos-parent-aware-owner")]
        for pid in parent_aware::fixture_payloads_and_bundle_owner(&self.directory) {
            signal_process(pid);
        }
    }
}

fn signal_process(pid: u32) {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;

    let pid = i32::try_from(pid).expect("positive fixture PID");
    assert!(pid > 1);
    let _ = kill(Pid::from_raw(pid), Signal::SIGKILL);
}

fn fixture_owner_is_live(owner: u32, directory: &Path) -> bool {
    let output = Command::new("/bin/ps")
        .args(["-p", &owner.to_string(), "-o", "pgid=,stat=,command="])
        .output()
        .expect("observe the candidate fixture owner");
    let output = String::from_utf8_lossy(&output.stdout);
    let mut fields = output.split_whitespace();
    let bundled = directory
        .parent()
        .filter(|_| directory.file_name().is_some_and(|name| name == "sibling"))
        .unwrap_or(directory)
        .join("fixture-process-owner");
    fields.next().and_then(|pgid| pgid.parse().ok()) == Some(owner)
        && fields.next().is_some_and(|state| !state.starts_with('Z'))
        && (output.contains(bundled.to_string_lossy().as_ref())
            || output.contains("/bin/sleep 86400"))
}

#[cfg(feature = "macos-parent-aware-owner")]
#[path = "parent_aware.rs"]
mod parent_aware;
