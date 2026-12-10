use super::{deadline, driver, make_host_id, persistent::preparation, scheduled};
use crate::support::{
    CleanupEvent, SidecarFixtureHost, SidecarScenario, close_session, sidecar_open_request,
    sidecar_selection_for_wire,
};
use futures_executor::block_on;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use swallowtail_adapter_pi::prepare_pi_sdk_sidecar_session;
use swallowtail_adapter_pi::sidecar::{
    PI_SDK_SIDECAR_ENTRY_FILE, PI_SDK_SIDECAR_V2_ENTRY_FILE, PiSdkSidecarWire,
};
use swallowtail_core::{
    DriverRole, ExecutionHostId, HarnessMessageClass, ResourceAccess, SessionAccessPolicy,
};
use swallowtail_host_local::{LocalExecutableLaunch, LocalProcessHost};
use swallowtail_runtime::{
    AttachmentDescriptor, AttachmentRef, AttachmentRole, BoxFuture, CleanupOutcome, EnvironmentRef,
    ExecutableRef, HarnessCommandAcknowledgement, HostServices, InteractiveSessionDriver,
    InteractiveSessionHandle, ModelCatalogDriver, ModelCatalogRequest, OperationContent,
    ProcessExit, ProcessHandle, ProcessInputChunk, ProcessOutputChunk, ProcessRequest,
    ProcessService, RequestId, RuntimeFailure, RuntimeTurnId, ScopeId, SessionOptions,
    SessionResumeBinding, TerminalStatus, TurnRequest, WorkingResourceRef,
};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/sidecar");
const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/pi-sdk-sidecar-v2"
);

#[test]
fn real_node_enforces_wire_limits_and_sdk_dependency_identity() {
    let fixture = NodeFixture::new();
    let proof = Command::new(&fixture.node)
        .args([
            Path::new(CORPUS).join("wire-proof.mjs"),
            Path::new(ASSETS).join(PI_SDK_SIDECAR_V2_ENTRY_FILE),
            fixture.root.clone(),
            Path::new(ASSETS).join(PI_SDK_SIDECAR_ENTRY_FILE),
        ])
        .env_clear()
        .output()
        .expect("owned wire proof runs");
    assert!(
        proof.status.success(),
        "{}",
        String::from_utf8_lossy(&proof.stderr)
    );
}

#[test]
fn real_sidecar_delivers_one_mib_png_and_rejects_prompt_before_deadline() {
    let fixture = NodeFixture::new();
    let services = fixture.services(PI_SDK_SIDECAR_V2_ENTRY_FILE, false);
    let wire = PiSdkSidecarWire::V2;
    let mut session = fixture.open(wire, services.clone()).expect("v2 opens");

    let descriptor = AttachmentDescriptor::new(
        AttachmentRef::new("pi.fixture.png").unwrap(),
        "image/png",
        AttachmentRole::Input,
    )
    .unwrap()
    .with_known_length(1024 * 1024);
    let mut turn = block_on(session.start_turn(
        prompt("png", "png").with_attachments([descriptor]),
        services.clone(),
    ))
    .expect("valid PNG reaches SDK and is accepted");
    let terminal = block_on(turn.take_terminal_outcome().expect("settled turn"));
    assert_eq!(terminal.status(), &TerminalStatus::Completed);
    assert_eq!(block_on(turn.close()), CleanupOutcome::Clean);

    let rejected = block_on(session.start_turn(
        prompt("reject", "reject before preflight"),
        services.clone(),
    ))
    .err()
    .expect("SDK rejects before preflight");
    assert_eq!(
        rejected.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.prompt_rejected"
    );
    let clock = services.time().unwrap();
    assert!(
        clock.now() < deadline().instant(),
        "caller deadline stays parked"
    );
    assert!(fixture.leases.observed_process_exit().is_none());
    assert_eq!(
        block_on(close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert_eq!(
        fixture.effects(),
        "import\nmodel-runtime\nprompt\nprompt\ndispose\n"
    );
    fixture.assert_joined(true);
}

#[test]
fn real_sidecars_refuse_controls_from_a_completed_handle_after_successor_start() {
    for (wire, asset) in wires() {
        let fixture = NodeFixture::new();
        let services = fixture.services(asset, false);
        let mut session = fixture.open(wire, services.clone()).expect("session opens");
        let mut first = block_on(session.start_turn(prompt("first", "complete"), services.clone()))
            .expect("first turn starts");
        let outcome = block_on(first.take_terminal_outcome().unwrap());
        assert_eq!(outcome.status(), &TerminalStatus::Completed);

        let mut successor =
            block_on(session.start_turn(prompt("second", "hold-successor"), services.clone()))
                .expect("successor starts");
        for _ in 0..2 {
            let error =
                block_on(first.cancellation().request()).expect_err("stale abort is refused");
            assert_eq!(
                error.diagnostic().code(),
                "swallowtail.pi.sdk-sidecar.turn_released"
            );
        }
        for (class, id) in [
            (HarnessMessageClass::Steering, "steer"),
            (HarnessMessageClass::FollowUp, "follow-up"),
        ] {
            let response = block_on(first.schedule_harness_message(scheduled(id, class)))
                .expect("stale message is classified");
            assert_eq!(
                response.acknowledgement(),
                HarnessCommandAcknowledgement::Rejected
            );
            let response = block_on(successor.schedule_harness_message(scheduled(id, class)))
                .expect("successor message reaches the real sidecar");
            assert_eq!(
                response.acknowledgement(),
                HarnessCommandAcknowledgement::Accepted
            );
        }
        assert!(!fixture.effects().contains("abort"));
        std::fs::write(fixture.root.join("finish-successor"), "").unwrap();
        assert_eq!(
            block_on(successor.take_terminal_outcome().unwrap()).status(),
            &TerminalStatus::Completed
        );
        assert_eq!(
            block_on(close_session(session, services)),
            CleanupOutcome::Clean
        );
    }
}

#[test]
fn real_sidecars_admit_a_successor_after_an_in_flight_abort_resolves() {
    for (wire, asset) in wires() {
        let fixture = NodeFixture::new();
        let services = fixture.services(asset, false);
        let mut session = fixture.open(wire, services.clone()).expect("session opens");
        let mut first =
            block_on(session.start_turn(prompt("first", "hold-abort"), services.clone()))
                .expect("first turn starts");
        let terminal = first.take_terminal_outcome().unwrap();
        std::thread::scope(|scope| {
            let cancellation = first.cancellation();
            let abort = scope.spawn(|| block_on(cancellation.request()));
            fixture.wait_for_effect("abort");
            let attempt =
                block_on(session.start_turn(prompt("second", "complete"), services.clone()));
            std::fs::write(fixture.root.join("release-abort"), "").unwrap();
            assert_eq!(
                attempt
                    .err()
                    .expect("abort still holds the turn slot")
                    .diagnostic()
                    .code(),
                "swallowtail.pi.sdk-sidecar.turn_active"
            );
            abort.join().unwrap().expect("abort receipt arrives");
        });
        assert_eq!(block_on(terminal).status(), &TerminalStatus::Cancelled);

        let mut successor =
            block_on(session.start_turn(prompt("second", "complete"), services.clone()))
                .expect("successor starts after abort resolves");
        assert_eq!(
            block_on(successor.take_terminal_outcome().unwrap()).status(),
            &TerminalStatus::Completed
        );
        assert_eq!(
            fixture
                .effects()
                .lines()
                .filter(|line| *line == "abort")
                .count(),
            1
        );
        assert_eq!(
            block_on(close_session(session, services)),
            CleanupOutcome::Clean
        );
    }
}

#[test]
fn real_sidecars_hold_successor_admission_while_scheduling_is_in_flight() {
    for (wire, asset) in wires() {
        for class in [HarnessMessageClass::Steering, HarnessMessageClass::FollowUp] {
            let fixture = NodeFixture::new();
            let services = fixture.services(asset, false);
            let mut session = fixture.open(wire, services.clone()).expect("session opens");
            let mut first =
                block_on(session.start_turn(prompt("first", "hold-schedule"), services.clone()))
                    .expect("first turn starts");
            let terminal = first.take_terminal_outcome().unwrap();
            std::thread::scope(|scope| {
                let schedule = scope.spawn(|| {
                    block_on(first.schedule_harness_message(scheduled("schedule", class)))
                });
                // The SDK settles its prompt before acknowledging the scheduling request.
                assert_eq!(block_on(terminal).status(), &TerminalStatus::Completed);
                let attempt =
                    block_on(session.start_turn(prompt("second", "complete"), services.clone()));
                std::fs::write(fixture.root.join("release-schedule"), "").unwrap();
                assert_eq!(
                    attempt
                        .err()
                        .expect("scheduling still holds the turn slot")
                        .diagnostic()
                        .code(),
                    "swallowtail.pi.sdk-sidecar.turn_active"
                );
                assert_eq!(
                    schedule.join().unwrap().unwrap().acknowledgement(),
                    HarnessCommandAcknowledgement::Accepted
                );
            });
            let mut successor =
                block_on(session.start_turn(prompt("second", "complete"), services.clone()))
                    .expect("successor starts after scheduling resolves");
            assert_eq!(
                block_on(successor.take_terminal_outcome().unwrap()).status(),
                &TerminalStatus::Completed
            );
            assert_eq!(
                block_on(close_session(session, services)),
                CleanupOutcome::Clean
            );
        }
    }
}

fn wires() -> [(PiSdkSidecarWire, &'static str); 2] {
    [
        (PiSdkSidecarWire::V1, PI_SDK_SIDECAR_ENTRY_FILE),
        (PiSdkSidecarWire::V2, PI_SDK_SIDECAR_V2_ENTRY_FILE),
    ]
}

#[test]
fn real_sidecar_keeps_v1_and_v2_launches_and_catalogues_distinct() {
    for (wire, asset) in wires() {
        let fixture = NodeFixture::new();
        let services = fixture.services(asset, false);
        let models = fixture
            .catalogue(wire, services.clone())
            .expect("catalogue loads");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id().as_str(), "fixture-model");
        assert_eq!(fixture.effects(), "import\nmodel-runtime\n");
        fixture.assert_joined(false);

        let fixture = NodeFixture::new();
        let services = fixture.services(asset, false);
        let session = fixture.open(wire, services.clone()).expect("session opens");
        assert_eq!(
            session.provider_session_ref().unwrap().as_provider_value(),
            "fixture-session"
        );
        assert_eq!(
            block_on(close_session(session, services)),
            CleanupOutcome::Clean
        );
        fixture.assert_joined(true);
    }

    for (wire, asset) in [
        (PiSdkSidecarWire::V1, PI_SDK_SIDECAR_V2_ENTRY_FILE),
        (PiSdkSidecarWire::V2, PI_SDK_SIDECAR_ENTRY_FILE),
        (PiSdkSidecarWire::V2, "changed-pi-sdk-sidecar-v2.mjs"),
    ] {
        let fixture = NodeFixture::new();
        let services = fixture.services(asset, false);
        let error = fixture
            .open(wire, services)
            .err()
            .expect("wrong asset fails open");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.pi.sdk-sidecar.startup_rejected"
        );
        assert_eq!(fixture.effects(), "", "mismatch fails before SDK import");
        fixture.assert_joined(true);

        let fixture = NodeFixture::new();
        let services = fixture.services(asset, false);
        let error = fixture
            .catalogue(wire, services)
            .expect_err("wrong asset fails catalogue");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.pi.sdk-sidecar.catalogue_rejected"
        );
        assert_eq!(fixture.effects(), "", "mismatch fails before SDK import");
        fixture.assert_joined(false);
    }
}

#[test]
fn real_v2_load_rejects_replay_over_four_mib_and_joins_cleanup() {
    let fixture = NodeFixture::new();
    let services = fixture.services(PI_SDK_SIDECAR_V2_ENTRY_FILE, true);
    let selected = fixture.selection(DriverRole::InteractiveSession, PiSdkSidecarWire::V2);
    let driver = driver(selected.credential);
    let session = block_on(driver.open_session(
        selected.plan.clone(),
        sidecar_open_request("before-replay", selected.resource.clone()),
        services.clone(),
    ))
    .expect("v2 opens");
    let binding = session.resume_binding().expect("v2 restart binding");
    let persisted = binding
        .export_persisted(&selected.plan)
        .expect("v2 binding exports");
    let binding = SessionResumeBinding::restore_persisted(
        &persisted,
        &selected.plan,
        &selected.resource,
        &SessionAccessPolicy::ambient_harness(ResourceAccess::Read),
    )
    .expect("exact v2 binding restores");
    assert_eq!(
        block_on(close_session(session, services.clone())),
        CleanupOutcome::Clean
    );
    fixture.assert_joined(true);

    let request = swallowtail_runtime::LoadSessionRequest::from_plan(
        &selected.plan,
        RequestId::new("replay").unwrap(),
        binding,
        selected.resource,
        None,
    )
    .expect("v2 load binds the restart");
    let failure = block_on(driver.load_session(selected.plan, request, services))
        .err()
        .expect("cumulative replay limit rejects load");
    assert_eq!(
        failure.diagnostic().code(),
        "swallowtail.pi.sdk-sidecar.replay_overflow"
    );
    assert_eq!(
        fixture.leases.cleanup_events(),
        [
            CleanupEvent::ProcessWait,
            CleanupEvent::ResourceRelease,
            CleanupEvent::CredentialRelease,
            CleanupEvent::ProcessWait,
            CleanupEvent::ResourceRelease,
            CleanupEvent::CredentialRelease,
        ],
    );
}

fn prompt(id: &str, text: &str) -> TurnRequest {
    TurnRequest::new(
        RuntimeTurnId::new(id).unwrap(),
        OperationContent::new(text).unwrap(),
    )
    .with_deadline(deadline())
}

struct NodeFixture {
    node: PathBuf,
    version: String,
    _scratch: swallowtail_testkit::ScratchDir,
    root: PathBuf,
    leases: SidecarFixtureHost,
}

impl NodeFixture {
    fn new() -> Self {
        let path = std::env::var_os("PATH").expect("Node fixture search path");
        let node = std::env::split_paths(&path)
            .map(|dir| dir.join("node"))
            .find(|candidate| candidate.is_file())
            .expect("a qualified Node binary must be on PATH");
        let node = node.canonicalize().expect("absolute Node path");
        let output = Command::new(&node)
            .arg("--version")
            .env_clear()
            .output()
            .unwrap();
        assert!(output.status.success());
        let version = String::from_utf8(output.stdout).unwrap();
        let version = version.trim().trim_start_matches('v').to_owned();
        assert!(
            matches!(version.as_str(), "22.23.2" | "22.23.3"),
            "real Node sidecar proof requires Node 22.23.2 or 22.23.3, found {version}",
        );
        let scratch = swallowtail_testkit::ScratchDir::new("swallowtail-pi-wire");
        let root = scratch.path().canonicalize().unwrap();
        std::fs::write(root.join("session"), "").unwrap();
        Self {
            node,
            version,
            _scratch: scratch,
            root,
            leases: SidecarFixtureHost::new(SidecarScenario::Complete),
        }
    }

    fn host_id() -> ExecutionHostId {
        make_host_id("pi.fixture.real-sidecar")
    }

    fn selection(
        &self,
        role: DriverRole,
        wire: PiSdkSidecarWire,
    ) -> crate::support::SidecarFixtureSelection {
        sidecar_selection_for_wire(Self::host_id(), role, wire, &self.version)
    }

    fn open(
        &self,
        wire: PiSdkSidecarWire,
        services: HostServices,
    ) -> Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure> {
        let prepared = prepare_pi_sdk_sidecar_session(
            preparation(Self::host_id(), "prepared-real-sidecar")
                .with_wire(wire)
                .with_image_attachments(),
            SessionOptions::default(),
        )
        .expect("selected wire prepares");
        if self.version == "22.23.3" {
            return block_on(prepared.open_session(services));
        }
        // The prepared facade chooses 22.23.3. Low-level preflight also
        // qualifies an explicit 22.23.2 binding on both wires.
        let selected = self.selection(DriverRole::InteractiveSession, wire);
        block_on(driver(selected.credential).open_session(
            selected.plan,
            sidecar_open_request("real-sidecar", selected.resource),
            services,
        ))
    }

    fn catalogue(
        &self,
        wire: PiSdkSidecarWire,
        services: HostServices,
    ) -> Result<Vec<swallowtail_core::ModelCatalogEntry>, RuntimeFailure> {
        let selected = self.selection(DriverRole::ModelCatalog, wire);
        block_on(driver(selected.credential).list_models(
            selected.plan,
            ModelCatalogRequest::new(RequestId::new("real-sidecar-catalogue").unwrap()),
            services,
        ))
    }

    fn services(&self, asset: &str, aggregate_replay: bool) -> HostServices {
        let provisioned = Command::new(&self.node)
            .arg(Path::new(CORPUS).join("provision-sdk.mjs"))
            .arg(&self.root)
            .env_clear()
            .output()
            .expect("owned SDK fixture provisions");
        assert!(
            provisioned.status.success(),
            "{}",
            String::from_utf8_lossy(&provisioned.stderr)
        );
        let sdk_entry = String::from_utf8(provisioned.stdout).unwrap();
        let entry = if asset == "changed-pi-sdk-sidecar-v2.mjs" {
            let changed = self.root.join(asset);
            let source = format!(
                "{}\n// fixture drift\n",
                swallowtail_adapter_pi::sidecar::PI_SDK_SIDECAR_V2_SOURCE
            );
            std::fs::write(&changed, source).unwrap();
            changed
        } else {
            Path::new(ASSETS).join(asset)
        };
        let png = self.root.join("exact-one-mib.png");
        write_png(&png);
        let local = Arc::new(
            LocalProcessHost::builder(Default::default())
                .approve_executable_launch(
                    ExecutableRef::new("pi.fixture.pinned-launch-recipe").unwrap(),
                    LocalExecutableLaunch::interpreted_script(&self.node, entry),
                )
                .approve_environment(
                    EnvironmentRef::new("pi.fixture.environment").unwrap(),
                    [
                        (
                            "PI_SDK_SIDECAR_SDK_MODULE".into(),
                            OsString::from(sdk_entry.trim_end()),
                        ),
                        (
                            "PI_SDK_SIDECAR_AGENT_DIR".into(),
                            self.root.clone().into_os_string(),
                        ),
                        (
                            "PI_SDK_SIDECAR_SESSION_DIR".into(),
                            self.root.clone().into_os_string(),
                        ),
                        (
                            "PI_FIXTURE_AGGREGATE_REPLAY".into(),
                            OsString::from(if aggregate_replay { "1" } else { "0" }),
                        ),
                    ],
                )
                .approve_working_resource(
                    WorkingResourceRef::new("pi.fixture.workspace").unwrap(),
                    &self.root,
                )
                .approve_attachment(AttachmentRef::new("pi.fixture.png").unwrap(), png)
                .build(),
        );
        self.leases
            .services(Self::host_id())
            .with_attachment(local.clone())
            .with_process(Arc::new(ObservedProcessHost {
                local,
                leases: self.leases.port(),
            }))
    }

    fn effects(&self) -> String {
        match std::fs::read_to_string(self.root.join("effects")) {
            Ok(effects) => effects,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => panic!("fixture effect log cannot be read: {error}"),
        }
    }

    fn wait_for_effect(&self, effect: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.effects().lines().any(|line| line == effect) {
            assert!(Instant::now() < deadline, "fixture never reached {effect}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn assert_joined(&self, session: bool) {
        let expected = if session {
            &[
                CleanupEvent::ProcessWait,
                CleanupEvent::ResourceRelease,
                CleanupEvent::CredentialRelease,
            ][..]
        } else {
            &[CleanupEvent::ProcessWait, CleanupEvent::CredentialRelease][..]
        };
        assert_eq!(self.leases.cleanup_events(), expected);
        assert!(self.leases.observed_process_exit().is_some());
    }
}

fn write_png(path: &Path) {
    // One grayscale pixel and a legal ancillary tEXt chunk padded to 1 MiB.
    let mut png = hex::decode(concat!(
        "89504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b55",
        "0000000a49444154789c63a8070000810080d394534a000fffb174455874",
    ))
    .unwrap();
    png.extend_from_slice(b"fixture\0");
    let tail = hex::decode("f1271e940000000049454e44ae426082").unwrap();
    png.resize(1024 * 1024 - tail.len(), b'x');
    png.extend_from_slice(&tail);
    std::fs::write(path, png).unwrap();
}

struct ObservedProcessHost {
    local: Arc<LocalProcessHost>,
    leases: SidecarFixtureHost,
}

impl ProcessService for ObservedProcessHost {
    fn start(
        &self,
        scope: ScopeId,
        request: ProcessRequest,
    ) -> BoxFuture<'static, Result<Box<dyn ProcessHandle>, RuntimeFailure>> {
        let started = self.local.start(scope, request);
        let leases = self.leases.clone();
        Box::pin(async move {
            Ok(Box::new(ObservedProcess {
                inner: started.await?,
                leases,
            }) as Box<dyn ProcessHandle>)
        })
    }
}

struct ObservedProcess {
    inner: Box<dyn ProcessHandle>,
    leases: SidecarFixtureHost,
}

impl ProcessHandle for ObservedProcess {
    fn write_stdin(&self, chunk: ProcessInputChunk) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.inner.write_stdin(chunk)
    }

    fn close_stdin(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.inner.close_stdin()
    }

    fn read_output(&self) -> BoxFuture<'_, Result<Option<ProcessOutputChunk>, RuntimeFailure>> {
        self.inner.read_output()
    }

    fn request_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.inner.request_stop()
    }

    fn force_stop(&self) -> BoxFuture<'_, Result<(), RuntimeFailure>> {
        self.inner.force_stop()
    }

    fn wait(&self) -> BoxFuture<'_, Result<ProcessExit, RuntimeFailure>> {
        Box::pin(async {
            let exit = self.inner.wait().await?;
            self.leases.record_real_process_wait(exit);
            Ok(exit)
        })
    }
}
