use super::*;
use sha2::{Digest, Sha256};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use swallowtail_host_local::LocalTrustedRuntime;

fn binary() -> PathBuf {
    std::env::var_os("NEXTEST_BIN_EXE_swallowtail_macos_process_owner")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_swallowtail-macos-process-owner")))
}

pub(super) fn bundle(path: &Path, helper: &Path) -> PathBuf {
    let destination = path.join("fixture-process-owner");
    fs::copy(helper, &destination).expect("bundle the compiled helper in a new fixture");
    destination.canonicalize().expect("canonical bundled owner")
}

fn digest(path: &Path) -> [u8; 32] {
    Sha256::digest(fs::read(path).expect("read the synthetic executable")).into()
}

pub(super) fn approve(path: &Path) -> LocalTrustedRuntime {
    LocalTrustedRuntime::capture(path, digest(path)).expect("approve the exact fixture bytes")
}

#[test]
fn parent_aware_owner_stops_its_groups_on_immediate_host_exit() {
    observe_parent_loss(false, false);
}

#[test]
fn parent_aware_owner_stops_its_groups_on_host_sigkill() {
    observe_parent_loss(true, false);
}

#[test]
fn parent_aware_owner_cleans_up_when_host_dies_at_startup() {
    use nix::sys::event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue};

    let scratch = temporary_resource();
    let path = new_controller(scratch.path(), "startup");
    let mut fixture = Fixture::spawn(&path, "startup", Some(&binary()));
    let events = Kqueue::new().expect("observe the synthetic host's first spawn");
    let spawned = KEvent::new(
        usize::try_from(fixture.child.id()).expect("controller PID fits"),
        EventFilter::EVFILT_PROC,
        EvFlags::EV_ADD | EvFlags::EV_ONESHOT,
        FilterFlag::NOTE_FORK,
        0,
        0,
    );
    events
        .kevent(&[spawned], &mut [], None)
        .expect("watch startup");
    fs::write(path.join("begin-launch"), "").expect("start public host launch");
    let mut received = [spawned];
    assert_eq!(
        events
            .kevent(
                &[],
                &mut received,
                Some(nix::libc::timespec {
                    tv_sec: 5,
                    tv_nsec: 0,
                })
            )
            .expect("observe the first spawn"),
        1
    );
    assert!(received[0].fflags().contains(FilterFlag::NOTE_FORK));
    fixture
        .child
        .kill()
        .expect("SIGKILL host at its first spawn");
    let _ = fixture.wait().expect("startup host exits");

    let mut remaining = Vec::new();
    let cleaned = await_condition(|| {
        remaining = fixture_payloads_and_bundle_owner(&path);
        remaining.is_empty()
    });
    for pid in remaining {
        signal_process(pid);
    }
    assert!(cleaned, "startup loss leaves a live owner or payload");
}

pub(super) fn fixture_payloads_and_bundle_owner(path: &Path) -> Vec<u32> {
    let path = path.canonicalize().expect("canonical controller directory");
    let helper = path.join("fixture-process-owner");
    let payload = path.join("payload-identity");
    let output = Command::new("/bin/ps")
        .args(["-axww", "-o", "pid=,stat=,command="])
        .output()
        .expect("observe the exact isolated startup fixture");
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, tail) = line.trim_start().split_once(char::is_whitespace)?;
            let (state, command) = tail.trim_start().split_once(char::is_whitespace)?;
            (!state.starts_with('Z')
                && (command.starts_with(helper.to_str()?)
                    || (command.starts_with("/usr/bin/perl ")
                        && command.ends_with(payload.to_str()?))))
            .then(|| pid.parse().ok())
            .flatten()
        })
        .collect()
}

#[test]
fn parent_aware_owner_survives_orphan_group_hangup_until_cleanup() {
    observe_parent_loss(false, true);
}

fn observe_parent_loss(sigkill: bool, stop_descendant: bool) {
    let scratch = temporary_resource();
    let casualty_path = new_controller(scratch.path(), "casualty");
    let survivor_path = new_controller(scratch.path(), "survivor");
    let helper = binary();
    let mut casualty = Fixture::spawn(&casualty_path, "exit", Some(&helper));
    let survivor = Fixture::spawn(&survivor_path, "wait", Some(&helper));
    let mut sentinel = Sentinel(
        Command::new("/bin/sleep")
            .arg("20")
            .process_group(0)
            .spawn()
            .expect("start unrelated sentinel"),
    );

    let lost_members = [
        read_pids(&casualty_path),
        read_pids(&casualty_path.join("sibling")),
    ];
    let live_members = [
        read_pids(&survivor_path),
        read_pids(&survivor_path.join("sibling")),
    ];
    for pid in lost_members.into_iter().chain(live_members).flatten() {
        assert!(is_live(pid), "fixture member {pid} starts");
    }
    if stop_descendant {
        use nix::sys::signal::{Signal, kill};
        use nix::unistd::Pid;

        let descendant = lost_members[0][2];
        let pid = Pid::from_raw(i32::try_from(descendant).expect("synthetic descendant PID"));
        kill(pid, Signal::SIGSTOP).expect("stop a synthetic group member");
        assert!(await_condition(
            || process_state(descendant).is_some_and(|state| state.starts_with('T'))
        ));
    }

    if sigkill {
        casualty.child.kill().expect("SIGKILL the synthetic host");
    } else {
        fs::write(casualty_path.join("stop"), "").expect("exit without dropping process handles");
    }
    let exit = casualty.wait().expect("observe immediate host exit");
    if sigkill {
        use std::os::unix::process::ExitStatusExt as _;
        assert_eq!(exit.signal(), Some(nix::libc::SIGKILL));
    } else {
        assert!(exit.success(), "synthetic host exited normally");
    }
    for [owner, root, descendant] in lost_members {
        for (pid, label) in [(owner, "owner"), (root, "root"), (descendant, "descendant")] {
            assert!(
                await_condition(|| !is_live(pid)),
                "{label} {pid} survives host exit"
            );
        }
    }
    for pid in live_members.into_iter().flatten() {
        assert!(is_live(pid), "sibling host member {pid} remains live");
    }
    assert!(
        sentinel
            .0
            .try_wait()
            .expect("observe unrelated sentinel")
            .is_none()
    );
    drop(survivor);
}

fn new_controller(scratch: &Path, name: &str) -> PathBuf {
    let path = scratch.join(name);
    fs::create_dir_all(path.join("sibling")).expect("fresh directories for two owned groups");
    path
}

struct Sentinel(Child);

impl Drop for Sentinel {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn parent_aware_owner_reaps_on_explicit_close() {
    observe_cleanup("wait", Some(&binary()));
}

#[test]
fn parent_aware_owner_keeps_its_anchor_through_graceful_stop() {
    observe_cleanup("graceful", Some(&binary()));
}

#[test]
fn parent_aware_owner_keeps_lock_isolation_and_cleans_up_on_drop() {
    observe_cleanup("drop", Some(&binary()));
}

#[test]
fn parent_aware_owner_cleans_up_on_unwind() {
    observe_cleanup("unwind", Some(&binary()));
}

#[test]
fn premature_owner_exit_fails_wait_and_keeps_sibling_alive() {
    observe_cleanup("lost", Some(&binary()));
}

#[test]
fn selected_owner_fails_closed_before_payload_admission() {
    let scratch = temporary_resource();
    let root = scratch.path().canonicalize().expect("fixture custody root");
    let helper = bundle(&root, &binary());
    let expected = digest(&helper);
    assert!(
        LocalTrustedRuntime::capture(&helper, [0; 32]).is_err(),
        "wrong digest"
    );
    assert!(LocalTrustedRuntime::capture(&root.join("missing"), expected).is_err());

    let executable = ExecutableRef::new("no-fallback").expect("valid executable");
    let resource = WorkingResourceRef::new("no-fallback-workdir").expect("valid resource");
    let request = ProcessRequest::new(executable.clone())
        .with_working_resource(resource.clone())
        .with_arguments(["never-started".to_owned()]);
    let reject = |approval, code| {
        let host = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_executable(executable.clone(), "/usr/bin/touch")
            .approve_working_resource(resource.clone(), &root)
            .with_macos_parent_aware_owner(approval)
            .build();
        super::super::assert_failure_code(start(&host, request.clone()), code);
        assert!(
            !root.join("never-started").exists(),
            "selected failure must not fall back"
        );
    };

    let removed = approve(&helper);
    fs::rename(&helper, root.join("old-owner")).expect("remove approved path");
    reject(removed, "swallowtail.local_process.tree_owner_not_approved");

    let wrong = bundle(&root, Path::new("/usr/bin/true"));
    reject(
        approve(&wrong),
        "swallowtail.local_process.tree_owner_not_ready",
    );

    fs::copy(binary(), &wrong).expect("put the right helper back");
    let replaced = approve(&wrong);
    fs::copy("/usr/bin/true", root.join("replacement")).expect("stage wrong image");
    fs::rename(root.join("replacement"), &wrong).expect("replace approved executable inode");
    reject(
        replaced,
        "swallowtail.local_process.tree_owner_not_approved",
    );

    let script = root.join("script-owner");
    fs::write(&script, "#!/bin/sh\nexit 0\n").expect("stage wrong interpreter image");
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700))
        .expect("fixture executable bit");
    reject(
        approve(&script),
        "swallowtail.local_process.tree_owner_not_approved",
    );

    let privileged_image = root.join("set-id-owner");
    fs::copy("/usr/bin/true", &privileged_image).expect("stage ordinary synthetic image");
    fs::set_permissions(&privileged_image, fs::Permissions::from_mode(0o4700))
        .expect("fixture set-ID bit");
    reject(
        approve(&privileged_image),
        "swallowtail.local_process.tree_owner_not_approved",
    );

    let revoked = approve(&wrong);
    revoked.revoke();
    reject(revoked, "swallowtail.local_process.tree_owner_not_approved");
}

#[test]
fn default_still_starts_the_sleep_owner() {
    let scratch = temporary_resource();
    let path = new_controller(scratch.path(), "default");
    let mut fixture = Fixture::spawn(&path, "wait", None);
    let [owner, ..] = read_pids(&path);
    let output = Command::new("/bin/ps")
        .args(["-p", &owner.to_string(), "-o", "command="])
        .output()
        .expect("inspect the default fixture owner");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "/bin/sleep 86400"
    );
    fs::write(path.join("stop"), "").expect("close primary stdin");
    fs::write(path.join("finish"), "").expect("close sibling stdin");
    assert!(fixture.wait().expect("fixture exits").success());
}
