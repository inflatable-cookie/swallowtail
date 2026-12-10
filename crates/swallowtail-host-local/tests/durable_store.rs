use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use swallowtail_core::{ConfiguredInstanceId, ExecutionHostId};
use swallowtail_host_local::{LocalHostServices, LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    DurableStoreDeletionService as _, DurableStoreError, DurableStoreIdentity, ExecutableRef,
    ProcessRequest, ScopeId,
};
use swallowtail_testkit::{ScratchDir, assert_durable_store_lifecycle, block_on_fixture as run};

fn instance() -> ConfiguredInstanceId {
    ConfiguredInstanceId::new("fixture.durable-store").expect("instance")
}

fn executable() -> ExecutableRef {
    ExecutableRef::new("fixture.shell").expect("executable")
}

fn request(script: &str) -> ProcessRequest {
    ProcessRequest::new(executable()).with_arguments(["-c".to_owned(), script.to_owned()])
}

fn scope() -> ScopeId {
    ScopeId::new("fixture.durable-store").expect("scope")
}

fn fixture_root() -> ScratchDir {
    let root = ScratchDir::new("durable-store");
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).expect("private root");
    root
}

fn compose(root: &Path) -> LocalHostServices {
    LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(executable(), "/bin/sh")
        .approve_durable_store(instance(), root, executable())
        .expect("approve durable store")
        .build_services(ExecutionHostId::new("fixture.host").expect("host identity"))
}

fn home(root: &Path, store: &DurableStoreIdentity) -> PathBuf {
    let slot = fs::read_dir(root)
        .expect("store root")
        .next()
        .expect("slot")
        .expect("slot entry");
    slot.path().join(store.generation().as_host_value())
}

#[test]
fn local_host_obeys_durable_store_contract() {
    let root = fixture_root();
    assert_durable_store_lifecycle(
        instance(),
        || {
            let host = compose(root.path());
            (
                host.services().clone(),
                Box::new(host.process_host().durable_store_deletion()),
            )
        },
        request("printf saved > \"$HOME/value\"; read -r line || true"),
        |process| run(process.close_stdin()).expect("stdin closure lets the process exit"),
    );
}

#[test]
fn release_preserves_the_home_and_deletion_refuses_a_replaced_directory() {
    let root = fixture_root();
    let host = compose(root.path());
    let service = host.services().durable_store().expect("durable stores");
    let store = run(service.open(instance())).expect("open store");
    let process = run(service.launch(
        scope(),
        store.clone(),
        request("printf saved > \"$HOME/value\""),
    ))
    .expect("process starts");
    assert!(run(process.wait()).expect("process exits").success());
    let home = home(root.path(), &store);
    assert_eq!(
        fs::read(home.join("value")).expect("preserved bytes"),
        b"saved"
    );
    let moved = root.path().join("moved");
    fs::rename(&home, &moved).expect("simulate directory replacement");
    std::os::unix::fs::symlink(&moved, &home).expect("substitute an alias");
    let deletion = host.process_host().durable_store_deletion();
    assert_eq!(
        run(deletion.delete(store.clone())),
        Err(DurableStoreError::StorageUnavailable)
    );
    fs::remove_file(&home).expect("remove substituted alias");
    fs::rename(&moved, &home).expect("restore the exact generation");
    run(deletion.delete(store)).expect("delete the original");
    assert!(!home.exists());
}

const LAUNCHER_ROOT: &str = "SWALLOWTAIL_DURABLE_STORE_CRASH_FIXTURE";

#[test]
fn crashed_host_fixture() {
    let Some(root) = std::env::var_os(LAUNCHER_ROOT) else {
        return;
    };
    let host = compose(Path::new(&root));
    let service = host.services().durable_store().expect("durable stores");
    let store = run(service.open(instance())).expect("open store");
    let process = run(service.launch(
        scope(),
        store.clone(),
        request("printf '%s' \"$$\" > \"$HOME/pid\"; exec /bin/sleep 60"),
    ))
    .expect("start root");
    fs::write(home(Path::new(&root), &store).join("ready"), []).expect("publish launch readiness");
    // On fixture failure, normal stdin closure lets this launcher join the root.
    std::io::stdin()
        .read_line(&mut String::new())
        .expect("await fixture shutdown");
    run(process.force_stop()).expect("stop fixture root");
    run(process.wait()).expect("join fixture root");
}

struct CrashFixture {
    launcher: Child,
    group: Option<nix::unistd::Pid>,
}

impl Drop for CrashFixture {
    fn drop(&mut self) {
        if let Some(group) = self.group {
            let _ = nix::sys::signal::killpg(group, nix::sys::signal::Signal::SIGKILL);
        }
        drop(self.launcher.stdin.take());
        let _ = self.launcher.wait();
    }
}

#[test]
fn restarted_host_refuses_the_live_root_of_a_crashed_host() {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::{Pid, getpgid};

    #[cfg(target_os = "linux")]
    {
        // A container's PID 1 may leave orphans as zombies. Only the dedicated
        // test subprocess adopts its orphan, so other tests keep normal reaping.
        const REAPER: &str = "SWALLOWTAIL_DURABLE_STORE_TEST_REAPER";
        if std::env::var_os(REAPER).is_none() {
            let status = Command::new(std::env::current_exe().expect("test binary"))
                .args([
                    "--exact",
                    "durable_store::restarted_host_refuses_the_live_root_of_a_crashed_host",
                ])
                .env(REAPER, "1")
                .status()
                .expect("run isolated fixture reaper");
            assert!(status.success());
            return;
        }
        rustix::process::set_child_subreaper(Some(rustix::process::getpid()))
            .expect("adopt the fixture root");
    }

    let root = fixture_root();
    let host = compose(root.path());
    let store = run(host
        .services()
        .durable_store()
        .expect("durable stores")
        .open(instance()))
    .expect("open store");
    drop(host);
    let mut fixture = CrashFixture {
        launcher: Command::new(std::env::current_exe().expect("test binary"))
            .args(["--exact", "durable_store::crashed_host_fixture"])
            .env(LAUNCHER_ROOT, root.path())
            .stdin(Stdio::piped())
            .spawn()
            .expect("start separate host process"),
        group: None,
    };
    let pid_path = home(root.path(), &store).join("pid");
    let deadline = Instant::now() + Duration::from_secs(10);
    let pid = loop {
        if let Ok(text) = fs::read_to_string(&pid_path)
            && let Ok(pid) = text.parse::<i32>()
            && pid > 0
        {
            break Pid::from_raw(pid);
        }
        assert!(Instant::now() < deadline, "fixture root never became ready");
        thread::sleep(Duration::from_millis(10));
    };
    // Wait for start to return so the PID has been committed to disk.
    let ready_path = pid_path.with_file_name("ready");
    while !ready_path.exists() {
        assert!(
            Instant::now() < deadline,
            "fixture host never committed root custody"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let group = getpgid(Some(pid)).expect("root group");
    fixture.group = Some(group);
    fixture.launcher.kill().expect("kill host without cleanup");
    fixture.launcher.wait().expect("join crashed host");

    let restarted = compose(root.path());
    let service = restarted
        .services()
        .durable_store()
        .expect("durable stores");
    let deletion = restarted.process_host().durable_store_deletion();
    assert_eq!(run(service.open(instance())), Err(DurableStoreError::InUse));
    assert_eq!(
        run(deletion.delete(store.clone())),
        Err(DurableStoreError::InUse)
    );
    assert!(matches!(
        run(service.launch(scope(), store.clone(), request("exit 0"))),
        Err(DurableStoreError::InUse)
    ));

    killpg(group, Signal::SIGKILL).expect("terminate the orphaned fixture group");
    fixture.group = None;
    #[cfg(target_os = "linux")]
    nix::sys::wait::waitpid(pid, None).expect("reap the adopted root");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match run(service.open(instance())) {
            Err(DurableStoreError::InUse) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            result => {
                assert_eq!(result, Ok(store.clone()), "store recovers after root exit");
                break;
            }
        }
    }
    run(deletion.delete(store)).expect("delete the recovered generation");
}
