use std::ffi::OsString;
use std::future::Future;
use std::io::{Read, Write};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
use swallowtail_runtime::{
    EnvironmentRef, ExecutableRef, ProcessHandle, ProcessOutputStream, ProcessRequest,
    ProcessService, RuntimeFailure, ScopeId, WorkingResourceRef,
};

const CHILD_MODE: &str = "SWALLOWTAIL_PROCESS_FIXTURE_MODE";
const CHILD_SECRET: &str = "SWALLOWTAIL_PROCESS_FIXTURE_SECRET";
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[test]
fn process_fixture() {
    let Ok(mode) = std::env::var(CHILD_MODE) else {
        return;
    };
    match mode.as_str() {
        "echo" => {
            let mut input = Vec::new();
            std::io::stdin()
                .read_to_end(&mut input)
                .expect("fixture reads stdin");
            std::io::stdout()
                .write_all(b"fixture-stdout:")
                .expect("fixture writes stdout");
            std::io::stdout()
                .write_all(&input)
                .expect("fixture echoes stdin");
            let secret = std::env::var(CHILD_SECRET).expect("fixture secret is present");
            std::io::stderr()
                .write_all(secret.as_bytes())
                .expect("fixture writes stderr");
            assert!(
                std::path::Path::new("fixture-marker").exists(),
                "fixture working resource is active"
            );
        }
        "overflow" => {
            std::io::stdout()
                .write_all(&[b'x'; 256])
                .expect("fixture writes bounded overflow");
        }
        "wait-for-eof" => {
            let mut input = Vec::new();
            std::io::stdin()
                .read_to_end(&mut input)
                .expect("fixture waits for eof");
        }
        "wait-marker-then-drain-eof" => {
            std::fs::write("child-ready", b"ready").expect("fixture records ready");
            await_fixture_file("start-drain");
            let mut input = Vec::new();
            std::io::stdin()
                .read_to_end(&mut input)
                .expect("fixture drains stdin to eof");
        }
        "read-prefix-then-hold" => {
            let mut prefix = [0u8; 16];
            std::io::stdin()
                .read_exact(&mut prefix)
                .expect("fixture reads prefix");
            std::fs::write("prefix-received", b"ok").expect("fixture acknowledges prefix");
            hold_forever();
        }
        "slow-read-to-eof" => {
            let mut received = Vec::new();
            let mut chunk = [0u8; 16];
            let count = std::io::stdin()
                .read(&mut chunk)
                .expect("fixture reads initial chunk");
            received.extend_from_slice(&chunk[..count]);
            std::fs::write("first-chunk-read", b"ok").expect("fixture acknowledges first chunk");
            loop {
                thread::sleep(Duration::from_millis(5));
                let mut buf = [0u8; 4096];
                let read = std::io::stdin()
                    .read(&mut buf)
                    .expect("fixture drains stdin");
                if read == 0 {
                    break;
                }
                received.extend_from_slice(&buf[..read]);
            }
            std::fs::write("received-stdin", &received).expect("fixture records received stdin");
        }
        "read-prefix-then-exit" => {
            let mut prefix = [0u8; 4];
            std::io::stdin()
                .read_exact(&mut prefix)
                .expect("fixture reads prefix");
        }
        "working-resource" => {
            std::fs::write("host-owned-marker", b"created")
                .expect("fixture writes inside the host-owned resource");
        }
        "hold" => hold_forever(),
        "sleep" => hold_forever(),
        // A foreign-language sidecar whose SDK launches a further
        // provider-owned process: the parent stays alive while the native
        // grandchild runs.
        "sidecar-with-native-descendant" => {
            spawn_native_descendant();
            hold_forever();
        }
        // The same topology, except the nearest child exits immediately. A
        // join of that child alone reports success while the descendant lives.
        "sidecar-exits-with-native-descendant" => spawn_native_descendant(),
        "native-descendant" => {
            std::fs::write("descendant.pid", std::process::id().to_string())
                .expect("fixture records descendant pid");
            std::fs::write("descendant-started", b"started")
                .expect("fixture records descendant start");
            while !std::path::Path::new("descendant-release").exists() {
                thread::park_timeout(Duration::from_millis(10));
            }
            std::fs::write("descendant-survived", b"survived")
                .expect("fixture records descendant survival");
        }
        "sleep-with-cooperative-child" => spawn_cooperative_child_and_hold(),
        "exit-zero" => {}
        "exit-one" => std::process::exit(1),
        "spawn-descendant" => {
            spawn_descendant("1");
            std::io::stdout()
                .write_all(b"descendant-spawned\n")
                .expect("fixture writes marker");
        }
        "spawn-long-descendant" => {
            spawn_descendant("5");
            std::io::stdout()
                .write_all(b"long-descendant-spawned\n")
                .expect("fixture writes marker");
        }
        "spawn-escaped-descendant" => {
            spawn_escaped_descendant();
            thread::sleep(Duration::from_millis(200));
            std::io::stdout()
                .write_all(b"escaped-descendant-spawned\n")
                .expect("fixture writes marker");
        }
        "spawn-escaped-descendant-closed-pipes" => {
            spawn_escaped_descendant_closed_pipes();
            thread::sleep(Duration::from_millis(200));
            std::io::stdout()
                .write_all(b"escaped-descendant-closed-pipes-spawned\n")
                .expect("fixture writes marker");
        }
        "version" => {
            std::io::stdout()
                .write_all(b"fixture-harness 1.2.0\n")
                .expect("fixture writes version");
        }
        _ => panic!("unknown fixture mode"),
    }
}

/// Spawns this test executable again as the fixture's "native" grandchild.
///
/// It is portable on purpose: every supported platform runs the same topology,
/// so descendant enrollment is proved rather than asserted. The descendant
/// closes the supervised pipes so liveness is observed through markers rather
/// than through pipe drain.
#[allow(clippy::zombie_processes)]
fn spawn_native_descendant() {
    std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(fixture_arguments())
        .env_clear()
        .envs(fixture_environment("native-descendant"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("fixture spawns a native descendant");
    await_fixture_file("descendant-started");
    std::fs::write("sidecar-started", b"started").expect("fixture records sidecar start");
}

fn await_fixture_file(file_name: &str) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !std::path::Path::new(file_name).exists() {
        assert!(
            Instant::now() < deadline,
            "fixture file {file_name} never appeared"
        );
        thread::park_timeout(Duration::from_millis(10));
    }
}

fn hold_forever() -> ! {
    loop {
        thread::park();
    }
}

/// Spawns a same-group child, records its pid, then keeps the parent alive so
/// watcher cleanup can prove cooperative process-group stop.
#[allow(clippy::zombie_processes)]
fn spawn_cooperative_child_and_hold() {
    let child = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .expect("fixture spawns a cooperative child");
    std::fs::write("cooperative-child.pid", child.id().to_string())
        .expect("fixture records cooperative child pid");
    hold_forever();
}

/// Spawns a grandchild that inherits this process's stdout and stderr pipes.
///
/// The grandchild is deliberately not waited on, so it keeps the pipe write
/// ends open after this fixture exits. This reproduces a real installed
/// harness spawning a background process that inherits the supervised pipes.
#[allow(clippy::zombie_processes)]
fn spawn_descendant(seconds: &str) {
    std::process::Command::new("/bin/sleep")
        .arg(seconds)
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .expect("fixture spawns a pipe-inheriting descendant");
}

/// Spawns a descendant that creates a new session before sleeping. It keeps
/// the supervised output pipes open but escapes the launcher's process group.
#[allow(clippy::zombie_processes)]
fn spawn_escaped_descendant() {
    std::process::Command::new("/usr/bin/perl")
        .args(["-e", "use POSIX qw(setsid); setsid() or die; sleep 5;"])
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .expect("fixture spawns an escaped descendant");
}

/// Spawns an escaped descendant that closes the supervised output pipes. The
/// PID file lets the parent test prove liveness independently of pipe drain;
/// the readiness marker ensures `setsid` completes before the fixture exits.
#[allow(clippy::zombie_processes)]
fn spawn_escaped_descendant_closed_pipes() {
    let child = std::process::Command::new("/usr/bin/perl")
        .args([
            "-e",
            concat!(
                "use POSIX qw(setsid); setsid() or die; ",
                "open my $ready, '>', 'escaped-descendant-ready' or die; ",
                "print {$ready} 'ready'; close $ready or die; sleep 5;",
            ),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("fixture spawns a pipe-closing escaped descendant");
    std::fs::write("escaped-descendant.pid", child.id().to_string())
        .expect("fixture records escaped descendant pid");
    await_fixture_file("escaped-descendant-ready");
}

pub(crate) fn fixture_host(
    mode: &str,
    limits: LocalProcessLimits,
    resource_directory: &std::path::Path,
) -> (
    LocalProcessHost,
    ExecutableRef,
    EnvironmentRef,
    WorkingResourceRef,
) {
    let executable = executable_ref();
    let environment = environment_ref();
    let resource = working_resource_ref();
    let host = LocalProcessHost::builder(limits)
        .approve_executable(
            executable.clone(),
            std::env::current_exe().expect("test executable"),
        )
        .approve_environment(environment.clone(), fixture_environment(mode))
        .approve_working_resource(resource.clone(), resource_directory)
        .build();
    (host, executable, environment, resource)
}

pub(crate) fn request(
    executable: &ExecutableRef,
    environment: &EnvironmentRef,
    resource: &WorkingResourceRef,
) -> ProcessRequest {
    ProcessRequest::new(executable.clone())
        .with_arguments(fixture_arguments())
        .with_environment([environment.clone()])
        .with_working_resource(resource.clone())
}

pub(crate) fn fixture_arguments() -> [String; 3] {
    [
        "--exact".to_owned(),
        "support::process_fixture".to_owned(),
        "--nocapture".to_owned(),
    ]
}

pub(crate) fn fixture_environment(mode: &str) -> [(OsString, OsString); 2] {
    [
        (OsString::from(CHILD_MODE), OsString::from(mode)),
        (
            OsString::from(CHILD_SECRET),
            OsString::from("stderr-secret"),
        ),
    ]
}

pub(crate) fn executable_ref() -> ExecutableRef {
    ExecutableRef::new("fixture-local-process").expect("executable reference is valid")
}

pub(crate) fn environment_ref() -> EnvironmentRef {
    EnvironmentRef::new("fixture-local-environment").expect("environment reference is valid")
}

pub(crate) fn working_resource_ref() -> WorkingResourceRef {
    WorkingResourceRef::new("fixture-working-resource").expect("resource reference is valid")
}

pub(crate) fn start(
    host: &LocalProcessHost,
    request: ProcessRequest,
) -> Result<Box<dyn ProcessHandle>, RuntimeFailure> {
    start_in_scope(host, process_scope(), request)
}

pub(crate) fn start_in_scope(
    host: &LocalProcessHost,
    scope: ScopeId,
    request: ProcessRequest,
) -> Result<Box<dyn ProcessHandle>, RuntimeFailure> {
    block_on(host.start(scope, request))
}

pub(crate) fn process_scope() -> ScopeId {
    ScopeId::new("fixture-process-scope").expect("scope is valid")
}

pub(crate) fn collect_output(
    process: &dyn ProcessHandle,
) -> Result<(Vec<u8>, Vec<u8>), RuntimeFailure> {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    while let Some(chunk) = block_on(process.read_output())? {
        match chunk.stream() {
            ProcessOutputStream::Stdout => stdout.extend_from_slice(chunk.bytes()),
            ProcessOutputStream::Stderr => stderr.extend_from_slice(chunk.bytes()),
        }
    }
    Ok((stdout, stderr))
}

pub(crate) fn assert_failure_code<T>(result: Result<T, RuntimeFailure>, expected: &'static str) {
    let failure = result.err().expect("operation must fail");
    assert_eq!(failure.diagnostic().code(), expected);
    assert!(!format!("{failure:?}").contains("stderr-secret"));
}

pub(crate) fn temporary_resource() -> std::path::PathBuf {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("system time follows epoch")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "swallowtail-process-{}-{nanos}-{sequence}",
        std::process::id()
    ));
    std::fs::create_dir_all(&path).expect("fixture resource is created");
    path
}

struct ThreadWake(thread::Thread);

impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        assert!(Instant::now() < deadline, "fixture future timed out");
        thread::park_timeout(Duration::from_millis(10));
    }
}
