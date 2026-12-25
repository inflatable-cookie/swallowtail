use super::{resolved_node_executable, write_sdk_fixture};
use crate::sdk_support::{SdkFixtureHost, SdkScenario, preparation_with_deadline, turn_request};
use futures_executor::block_on;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_SIDECAR_SOURCE, ClaudeAgentSdkPackageNativePair,
    ClaudeAgentSdkSessionPreparation, prepare_claude_agent_sdk_session,
};
use swallowtail_core::ExecutionHostId;
use swallowtail_host_local::{LocalExecutableLaunch, LocalHostServices, LocalProcessHost};
use swallowtail_runtime::{
    Deadline, EnvironmentRef, ExecutableRef, HostServices, InteractiveSessionHandle,
    SessionCleanupRequest, SessionOptions, TurnHandle, WorkingResourceRef,
};
use swallowtail_testkit::ScratchDir;

pub(crate) struct Fixture {
    _local: LocalHostServices,
    pub(crate) services: HostServices,
    scratch: ScratchDir,
}

impl Fixture {
    pub(crate) fn new(scenario: &'static str, sdk_version: &str) -> Self {
        Self::with_sidecar(scenario, sdk_version, CLAUDE_AGENT_SDK_SIDECAR_SOURCE)
    }

    pub(crate) fn with_sidecar(scenario: &'static str, sdk_version: &str, source: &str) -> Self {
        let scratch = ScratchDir::new("swallowtail-claude-turn-control");
        let root = scratch.path().canonicalize().unwrap();
        let entry = root.join("claude-agent-sdk-sidecar.mjs");
        fs::write(&entry, source).unwrap();
        let sdk = write_sdk_fixture(&root, scenario, None, None, sdk_version);
        let manifest = root.join("manifest.json");
        fs::write(
            &manifest,
            json!({"version": sdk_version.replacen("0.3.", "2.1.", 1)}).to_string(),
        )
        .unwrap();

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
                    ("FAKE_SDK_SCENARIO".into(), scenario.into()),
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

    pub(crate) fn root(&self) -> &Path {
        self.scratch.path()
    }

    pub(crate) fn release(&self, marker: &str) {
        fs::write(self.root().join(marker), "").unwrap();
    }

    pub(crate) fn deadline(&self) -> Deadline {
        let now = self.services.time().unwrap().now();
        Deadline::at(now.saturating_add_duration(Duration::from_secs(15)))
    }

    pub(crate) fn preparation(&self, sdk_version: &str) -> ClaudeAgentSdkSessionPreparation {
        let pair = ClaudeAgentSdkPackageNativePair::from_package_version(sdk_version).unwrap();
        preparation_with_deadline(self.services.execution_host_id().clone(), self.deadline())
            .with_package_native_pair(pair)
    }

    pub(crate) fn open(&self, sdk_version: &str) -> Box<dyn InteractiveSessionHandle> {
        let prepared = prepare_claude_agent_sdk_session(
            self.preparation(sdk_version),
            SessionOptions::default(),
        )
        .unwrap();
        block_on(prepared.open_session(self.services.clone())).expect("real sidecar session opens")
    }

    pub(crate) fn request(&self, id: &str, text: &str) -> swallowtail_runtime::TurnRequest {
        turn_request(id, text).with_deadline(self.deadline())
    }

    pub(crate) fn start(
        &self,
        session: &mut dyn InteractiveSessionHandle,
        id: &str,
        text: &str,
    ) -> Box<dyn TurnHandle> {
        block_on(session.start_turn(self.request(id, text), self.services.clone()))
            .expect("turn starts")
    }

    pub(crate) fn close(&self, session: Box<dyn InteractiveSessionHandle>) {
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
