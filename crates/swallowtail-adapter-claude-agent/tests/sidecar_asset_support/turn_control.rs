use crate::sdk_support::{SdkFixtureHost, SdkScenario, preparation_with_deadline, turn_request};
use crate::sidecar_asset_support::{resolved_node_executable, write_sdk_fixture};
use futures_executor::block_on;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_SIDECAR_SOURCE, ClaudeAgentSdkPackageNativePair,
    prepare_claude_agent_sdk_session,
};
use swallowtail_core::ExecutionHostId;
use swallowtail_host_local::{LocalExecutableLaunch, LocalHostServices, LocalProcessHost};
use swallowtail_runtime::{
    Deadline, EnvironmentRef, ExecutableRef, HostServices, InteractiveSessionHandle,
    SessionCleanupRequest, SessionOptions, TerminalStatus, TurnHandle, WorkingResourceRef,
};
use swallowtail_testkit::ScratchDir;

#[test]
fn a_completed_handle_cannot_interrupt_its_successor() {
    let fixture = Fixture::new();
    let mut session = fixture.open();
    let mut first = fixture.start(&mut *session, "first", "complete");
    assert_eq!(status(&mut *first), TerminalStatus::Completed);

    let mut successor = fixture.start(&mut *session, "second", "hold-successor");
    for _ in 0..2 {
        let error =
            block_on(first.cancellation().request()).expect_err("stale interrupt is refused");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.turn_released"
        );
    }
    assert!(!fixture.root().join("interrupts").exists());
    fixture.release("finish-successor");
    assert_eq!(status(&mut *successor), TerminalStatus::Completed);
    fixture.close(session);
}

#[test]
fn successor_waits_for_the_in_flight_interrupt_receipt() {
    let fixture = Fixture::new();
    let mut session = fixture.open();
    let mut first = fixture.start(&mut *session, "first", "hold-interrupt");

    let terminal = first
        .take_terminal_outcome()
        .expect("first turn has a terminal");
    std::thread::scope(|scope| {
        let cancellation = first.cancellation();
        let interrupt = scope.spawn(|| block_on(cancellation.request()));
        // The SDK emits its terminal after interrupt enters, before returning its receipt.
        let outcome = block_on(terminal);
        assert_eq!(outcome.status(), &TerminalStatus::Cancelled);
        assert_eq!(
            fs::read_to_string(fixture.root().join("interrupts")).unwrap(),
            "interrupt\n"
        );
        let attempt = block_on(session.start_turn(
            fixture.request("second", "complete"),
            fixture.services.clone(),
        ));
        fixture.release("release-interrupt");
        assert_eq!(
            attempt
                .err()
                .expect("the interrupt still holds the slot")
                .diagnostic()
                .code(),
            "swallowtail.claude-agent.sdk.turn_active"
        );
        interrupt
            .join()
            .unwrap()
            .expect("interrupt receipt arrives");
    });

    let mut successor = fixture.start(&mut *session, "second", "complete");
    assert_eq!(status(&mut *successor), TerminalStatus::Completed);
    fixture.close(session);
}

#[test]
fn long_and_control_char_turn_ids_complete_against_the_real_sidecar() {
    let fixture = Fixture::new();
    let mut session = fixture.open();

    // 1. A 200-byte turn ID completes normally through the real sidecar.
    let long_turn_id = "t".repeat(200);
    let mut long_turn = fixture.start(&mut *session, &long_turn_id, "complete");
    assert_eq!(status(&mut *long_turn), TerminalStatus::Completed);
    let _ = block_on(long_turn.close());

    // 2. A turn ID containing control characters completes normally too.
    let control_turn_id = "turn-\n-\r-\t-\u{0007}-\u{007f}-control";
    let mut control_turn = fixture.start(&mut *session, control_turn_id, "complete");
    assert_eq!(status(&mut *control_turn), TerminalStatus::Completed);
    let _ = block_on(control_turn.close());

    // 3. Interrupting a 200-byte turn ID correlates on turnId without hitting
    // validCommandId on the wire.
    let interrupted_turn_id = "i".repeat(200);
    let mut interrupted_turn = fixture.start(&mut *session, &interrupted_turn_id, "hold-interrupt");
    let cancel_result = std::thread::scope(|scope| {
        let cancellation = interrupted_turn.cancellation();
        let handle = scope.spawn(|| block_on(cancellation.request()));
        while !fixture.root().join("interrupts").exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        fixture.release("release-interrupt");
        handle.join().unwrap()
    });
    cancel_result.expect("interrupt succeeds for 200-byte turn ID");
    assert_eq!(status(&mut *interrupted_turn), TerminalStatus::Cancelled);
    let _ = block_on(interrupted_turn.close());

    // 4. The real sidecar stays alive and serves the next turn normally.
    let mut next_turn = fixture.start(&mut *session, "next-turn", "complete");
    assert_eq!(status(&mut *next_turn), TerminalStatus::Completed);
    let _ = block_on(next_turn.close());

    fixture.close(session);
}

fn status(turn: &mut dyn TurnHandle) -> TerminalStatus {
    block_on(turn.take_terminal_outcome().expect("turn has a terminal"))
        .status()
        .clone()
}

struct Fixture {
    _local: LocalHostServices,
    services: HostServices,
    scratch: ScratchDir,
}

impl Fixture {
    fn new() -> Self {
        let scratch = ScratchDir::new("swallowtail-claude-turn-control");
        let root = scratch.path().canonicalize().unwrap();
        let entry = root.join("claude-agent-sdk-sidecar.mjs");
        fs::write(&entry, CLAUDE_AGENT_SDK_SIDECAR_SOURCE).unwrap();
        let sdk = write_sdk_fixture(&root, "turn-control", None, None, "0.3.293");
        let manifest = root.join("manifest.json");
        fs::write(&manifest, json!({"version": "2.1.293"}).to_string()).unwrap();

        let (node, _) = resolved_node_executable();
        let node = if node == "node" {
            std::env::split_paths(&std::env::var_os("PATH").unwrap())
                .map(|dir| dir.join("node"))
                .find(|candidate| candidate.is_file())
                .expect("Node on PATH")
        } else {
            PathBuf::from(node)
        };
        let node = node.canonicalize().unwrap();
        let host = ExecutionHostId::new("claude-agent-sdk.fixture.real-turn-control").unwrap();
        let local = LocalProcessHost::builder(Default::default())
            .approve_executable_launch(
                ExecutableRef::new("claude-agent-sdk.fixture.launch-recipe").unwrap(),
                LocalExecutableLaunch::interpreted_script(&node, entry),
            )
            .approve_working_resource(
                WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
                &root,
            )
            .approve_environment(
                EnvironmentRef::new("claude-agent-sdk.fixture.environment").unwrap(),
                [
                    (
                        "CLAUDE_AGENT_SDK_SIDECAR_SDK_MODULE".into(),
                        sdk.into_os_string(),
                    ),
                    (
                        "CLAUDE_AGENT_SDK_SIDECAR_NATIVE_BINARY".into(),
                        node.into_os_string(),
                    ),
                    (
                        "CLAUDE_AGENT_SDK_SIDECAR_MANIFEST".into(),
                        manifest.into_os_string(),
                    ),
                    (
                        "FAKE_SDK_OBSERVATIONS".into(),
                        root.join("observations.json").into_os_string(),
                    ),
                    ("FAKE_SDK_SCENARIO".into(), "turn-control".into()),
                ],
            )
            .build_services(host);
        let services = local
            .services()
            .clone()
            .with_credential(Arc::new(SdkFixtureHost::new(SdkScenario::Complete)));
        Self {
            _local: local,
            services,
            scratch,
        }
    }

    fn root(&self) -> &Path {
        self.scratch.path()
    }

    fn release(&self, marker: &str) {
        fs::write(self.root().join(marker), "").unwrap();
    }

    fn deadline(&self) -> Deadline {
        let now = self.services.time().unwrap().now();
        Deadline::at(now.saturating_add_duration(Duration::from_secs(15)))
    }

    fn open(&self) -> Box<dyn InteractiveSessionHandle> {
        let pair = ClaudeAgentSdkPackageNativePair::from_package_version("0.3.293").unwrap();
        let prepared = prepare_claude_agent_sdk_session(
            preparation_with_deadline(self.services.execution_host_id().clone(), self.deadline())
                .with_package_native_pair(pair),
            SessionOptions::default(),
        )
        .unwrap();
        block_on(prepared.open_session(self.services.clone())).expect("real sidecar session opens")
    }

    fn request(&self, id: &str, text: &str) -> swallowtail_runtime::TurnRequest {
        turn_request(id, text).with_deadline(self.deadline())
    }

    fn start(
        &self,
        session: &mut dyn InteractiveSessionHandle,
        id: &str,
        text: &str,
    ) -> Box<dyn TurnHandle> {
        block_on(session.start_turn(self.request(id, text), self.services.clone()))
            .expect("turn starts")
    }

    fn close(&self, session: Box<dyn InteractiveSessionHandle>) {
        let outcome = block_on(session.close(
            SessionCleanupRequest::new(self.deadline()),
            self.services.clone(),
        ));
        assert!(matches!(
            outcome,
            swallowtail_runtime::CleanupOutcome::Clean
                | swallowtail_runtime::CleanupOutcome::Degraded(_)
        ));
    }
}
