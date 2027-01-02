//! Provider-free fake Claude Agent SDK sidecar host.
//!
//! No Node runtime, SDK package, native binary, provider session, or login is
//! involved: the fixture answers the private wire directly, so every case is
//! a wire-and-lifecycle proof rather than a provider observation.

use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::task::Waker;
use swallowtail_runtime::{ProcessHandle, ProcessOutputChunk, ProcessRequest};
pub(super) use task_service::FixtureReaper;

mod authority;
mod scenario;

pub(crate) use scenario::{SdkScenario, Stall};
mod mcp_child;
mod process;
mod script;
mod services;
mod task_service;
mod task_time;

/// Ordered host-visible cleanup effects, so close ordering is testable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CleanupEvent {
    ProcessRequestStop,
    ProcessForceStop,
    ProcessWait,
    ResourceRelease,
    CredentialRelease,
}

#[derive(Clone)]
pub(crate) struct SdkFixtureHost {
    shared: Arc<Shared>,
    scenario: SdkScenario,
    exit_observable: bool,
    attests_empty_owned_tree: bool,
    /// Models a host that will only ever grant read access to the working
    /// resource, whatever the session asked for.
    pub(super) read_only_resource: bool,
    pub(super) missing_resource_root: bool,
    pub(super) stall: Option<Stall>,
}

pub(super) struct Shared {
    pub(super) process_request: Mutex<Option<ProcessRequest>>,
    pub(super) process: Mutex<ProcessState>,
    pub(super) changed: Condvar,
    pub(super) credential_acquisitions: AtomicUsize,
    pub(super) resource_resolutions: AtomicUsize,
    pub(super) cleanup: Mutex<Vec<CleanupEvent>>,
    pub(super) cleanup_changed: Condvar,
    pub(super) time: Mutex<TimeState>,
    /// Scopes the fixture host accepted for its own reaping, recorded so tests
    /// can tell ownership transfer from a join.
    pub(super) relinquished: Mutex<Option<Arc<Mutex<Vec<String>>>>>,
    /// The fixture's outer reaper owner, so a test can act as the host
    /// lifecycle that joins transferred work.
    pub(super) reaper: Mutex<Option<Arc<FixtureReaper>>>,
    /// Provider-spawned stdio MCP children the fake SDK started from the
    /// declared `command`/`args`/`env`. Swallowtail does not hold these.
    pub(super) spawned_mcp: Mutex<Vec<Arc<mcp_child::SpawnedMcpChild>>>,
    /// Bounded startup, output, and exit evidence for those children, retained
    /// so a setup failure names its own cause instead of a bare code.
    pub(super) courier_notes: Mutex<Vec<String>>,
}

#[derive(Default)]
pub(super) struct TimeState {
    pub(super) now: u64,
    pub(super) fire_through: Option<u64>,
    pub(super) waiters: Vec<Waker>,
}

#[derive(Default)]
pub(super) struct ProcessState {
    pub(super) input: Vec<Value>,
    pub(super) output_taken: u64,
    pub(super) output_processed: u64,
    pub(super) output: VecDeque<ProcessOutputChunk>,
    pub(super) stopped: bool,
    pub(super) opened: bool,
    pub(super) holding: bool,
    pub(super) hold_open_rejection: bool,
    pub(super) held_open_rejection: Option<Value>,
    pub(super) stalling_writes: bool,
    pub(super) pump_released: bool,
    pub(super) holding_pump: bool,
    pub(super) process_hold_released: bool,
    pub(super) open_effort: Option<String>,
    pub(super) open_cwd: Option<String>,
    pub(super) open_resuming: bool,
    pub(super) open_resume_id: Option<String>,
    pub(super) custom_session_id: Option<String>,
    pub(super) missing_resume_state: bool,
    /// Courier responses the fake SDK received for each allowed canUseTool.
    pub(super) registered_results: Vec<String>,
}

impl SdkFixtureHost {
    pub(crate) fn new(scenario: SdkScenario) -> Self {
        Self {
            shared: Arc::new(Shared {
                process_request: Mutex::new(None),
                process: Mutex::new(ProcessState::default()),
                changed: Condvar::new(),
                credential_acquisitions: AtomicUsize::new(0),
                resource_resolutions: AtomicUsize::new(0),
                cleanup: Mutex::new(Vec::new()),
                cleanup_changed: Condvar::new(),
                time: Mutex::new(TimeState {
                    now: 1_000,
                    fire_through: None,
                    waiters: Vec::new(),
                }),
                relinquished: Mutex::new(None),
                reaper: Mutex::new(None),
                spawned_mcp: Mutex::new(Vec::new()),
                courier_notes: Mutex::new(Vec::new()),
            }),
            scenario,
            exit_observable: true,
            attests_empty_owned_tree: false,
            read_only_resource: false,
            missing_resource_root: false,
            stall: None,
        }
    }

    /// Makes one host service hang forever.
    pub(crate) fn stalling(mut self, stall: Stall) -> Self {
        self.stall = Some(stall);
        self
    }

    /// Models a host that grants read access only, so a session admitting a
    /// write tool cannot obtain the lease its plan requires.
    pub(crate) fn granting_read_only_resource(mut self) -> Self {
        self.read_only_resource = true;
        self
    }

    /// Returns a filesystem lease without a materialized root.
    pub(crate) fn without_resource_root(mut self) -> Self {
        self.missing_resource_root = true;
        self
    }

    /// Makes the sidecar process unjoinable, so no exit is ever observed.
    pub(crate) fn without_observable_exit(mut self) -> Self {
        self.exit_observable = false;
        self
    }

    /// Models a hypothetical execution host whose concrete mechanism attests
    /// that its owned tree is empty. No host in this repository can do this
    /// today; the fixture exists so the only path to `Clean` stays proved.
    pub(crate) fn attesting_empty_owned_tree(mut self) -> Self {
        self.attests_empty_owned_tree = true;
        self
    }

    /// Overrides the provider session ID reported in first-turn `system/init`.
    pub(crate) fn with_session_id(self, session_id: impl Into<String>) -> Self {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .custom_session_id = Some(session_id.into());
        self
    }

    /// Rejects the first turn of a resumed session with `resume_session_unknown`
    /// to model missing persisted provider session state.
    pub(crate) fn with_missing_resume_state(self) -> Self {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .missing_resume_state = true;
        self
    }

    /// Makes every later wire write hang, modelling a process whose stdin
    /// stops draining while the sidecar stays alive.
    pub(crate) fn stall_writes(&self) {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .stalling_writes = true;
    }

    /// Stops answering further commands, modelling a sidecar that goes quiet
    /// while staying alive.
    pub(crate) fn hold_responses(&self) {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .holding = true;
    }

    pub(crate) fn resume_responses(&self) {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .holding = false;
    }

    /// Holds the `OpenRejected` response until the test releases it.
    pub(crate) fn hold_open_rejection(&self) {
        assert_eq!(
            self.scenario,
            SdkScenario::OpenRejected,
            "only the OpenRejected scenario has this response"
        );
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .hold_open_rejection = true;
    }

    /// Waits until the `OpenRejected` response is held by the process fixture.
    pub(crate) fn wait_for_held_open_rejection(&self) {
        let state = self
            .shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned");
        let (state, wait) = self
            .shared
            .changed
            .wait_timeout_while(state, std::time::Duration::from_secs(10), |state| {
                state.held_open_rejection.is_none()
            })
            .expect("SDK fixture wait lock poisoned");
        assert!(
            !wait.timed_out(),
            "sidecar never held the open rejection response"
        );
        assert!(
            state.held_open_rejection.is_some(),
            "open rejection must be held before the deadline fires"
        );
    }

    /// Releases the held `OpenRejected` response after a deadline has fired.
    pub(crate) fn release_open_rejection_after_deadline(&self) {
        assert!(
            self.deadlines_fired(),
            "the open deadline must fire before releasing its rejection"
        );
        let mut state = self
            .shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned");
        let command = state
            .held_open_rejection
            .take()
            .expect("open rejection must be held before it can be released");
        script::respond(self.scenario, &command, &mut state)
            .expect("held open rejection must remain a valid fixture response");
        drop(state);
        self.shared.changed.notify_all();
    }

    /// Fires every host deadline as soon as it is awaited.
    pub(crate) fn with_immediate_time(self) -> Self {
        let mut time = self
            .shared
            .time
            .lock()
            .expect("SDK fixture time lock poisoned");
        time.fire_through = Some(u64::MAX);
        drop(time);
        self
    }

    pub(crate) fn process_environment(&self) -> Vec<String> {
        self.shared
            .process_request
            .lock()
            .expect("SDK fixture process lock poisoned")
            .as_ref()
            .expect("SDK fixture process started")
            .environment()
            .map(|value| value.as_host_value().to_owned())
            .collect()
    }

    /// Scopes this host accepted for reaping. Acceptance is ownership
    /// transfer, never join or cleanup evidence.
    pub(crate) fn relinquished_scopes(&self) -> Vec<String> {
        self.shared
            .relinquished
            .lock()
            .expect("SDK fixture relinquish lock poisoned")
            .as_ref()
            .map(|scopes| {
                scopes
                    .lock()
                    .expect("SDK fixture relinquish lock poisoned")
                    .clone()
            })
            .unwrap_or_default()
    }

    /// Holds the pump task open from this point on, so it outlives process
    /// exit until released.
    pub(crate) fn hold_pump(&self) {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .holding_pump = true;
        self.shared.changed.notify_all();
    }

    /// Lets a held pump task finish, so the guard's ordered
    /// cleanup can proceed without any further call from the route.
    pub(crate) fn release_pump(&self) {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .pump_released = true;
        self.shared.changed.notify_all();
    }

    /// Lets an open-hold process report exit after the test has observed the
    /// deadline-bound cleanup result.
    pub(crate) fn release_process_hold(&self) {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .process_hold_released = true;
        self.shared.changed.notify_all();
    }

    /// Returns the courier's response for every canUseTool the host allowed.
    /// A denied or still-pending admission contributes nothing.
    pub(crate) fn forwarded_registered_results(&self) -> Vec<String> {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .registered_results
            .clone()
    }

    /// Returns the courier the fake SDK spawned from the declared stdio config.
    pub(crate) fn spawned_registered_courier(&self) -> Option<Arc<dyn ProcessHandle>> {
        self.shared
            .spawned_mcp
            .lock()
            .expect("spawned mcp lock")
            .first()
            .map(|child| Arc::clone(child) as Arc<dyn ProcessHandle>)
    }

    /// Returns the bounded process output and exit evidence the fixture kept
    /// for every provider-spawned child, live or already reaped.
    ///
    /// A setup failure reported without this is the card 139 counterexample.
    pub(crate) fn courier_evidence(&self) -> String {
        let mut lines = self
            .shared
            .courier_notes
            .lock()
            .expect("courier notes lock")
            .clone();
        for child in self
            .shared
            .spawned_mcp
            .lock()
            .expect("spawned mcp lock")
            .iter()
        {
            // These children may still be running, so the snapshot must not
            // wait for an end of pipe that a live writer will not reach.
            lines.push(child.evidence_snapshot());
        }
        if lines.is_empty() {
            "no provider-spawned child was recorded".to_owned()
        } else {
            lines.join("\n")
        }
    }

    pub(crate) fn inputs(&self) -> Vec<Value> {
        self.shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned")
            .input
            .clone()
    }

    pub(crate) fn process_environment_refs(&self) -> Vec<swallowtail_runtime::EnvironmentRef> {
        self.shared
            .process_request
            .lock()
            .expect("SDK fixture process lock poisoned")
            .as_ref()
            .map(|request| request.environment().cloned().collect())
            .unwrap_or_default()
    }

    pub(crate) fn credential_acquisitions(&self) -> usize {
        self.shared.credential_acquisitions.load(Ordering::SeqCst)
    }

    pub(crate) fn resource_resolutions(&self) -> usize {
        self.shared.resource_resolutions.load(Ordering::SeqCst)
    }

    /// Waits until `event` has been recorded, bounded so a missing effect
    /// fails the test instead of hanging it.
    ///
    /// The guards do their work in host tasks, so an assertion made the instant
    /// the public future returns can race them.
    pub(crate) fn wait_for_cleanup(&self, event: CleanupEvent) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut events = self
            .shared
            .cleanup
            .lock()
            .expect("SDK fixture cleanup lock poisoned");
        while !events.contains(&event) {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "host cleanup never recorded {event:?}"
            );
            let (next, _) = self
                .shared
                .cleanup_changed
                .wait_timeout(events, remaining)
                .expect("SDK fixture cleanup lock poisoned");
            events = next;
        }
    }

    pub(crate) fn cleanup_events(&self) -> Vec<CleanupEvent> {
        self.shared
            .cleanup
            .lock()
            .expect("SDK fixture cleanup lock poisoned")
            .clone()
    }

    /// Emits one extra record outside any command response, used to prove
    /// unsolicited records fail closed.
    /// The pump's next read proves dispatch of the previous chunk completed.
    /// This is a transport checkpoint, not a sleep or a fabricated terminal.
    pub(crate) fn emit_and_wait_until_dispatched(&self, record: Value) {
        let mut state = self
            .shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned");
        script::push(&mut state, record);
        let target = state.output_taken + u64::try_from(state.output.len()).expect("bounded queue");
        self.shared.changed.notify_all();
        let (state, wait) = self
            .shared
            .changed
            .wait_timeout_while(state, std::time::Duration::from_secs(10), |state| {
                state.output_processed < target && !state.stopped
            })
            .expect("fixture checkpoint lock");
        assert!(
            !wait.timed_out(),
            "pump did not dispatch checkpoint: {} < {target}",
            state.output_processed
        );
    }

    pub(crate) fn emit(&self, record: Value) {
        let mut state = self
            .shared
            .process
            .lock()
            .expect("SDK fixture state lock poisoned");
        script::push(&mut state, record);
        self.shared.changed.notify_all();
    }

    pub(crate) fn finish_registered_turn(&self, query_number: u64, interrupted: bool) {
        let mut record = script::turn_ended_record(interrupted, query_number);
        if interrupted {
            record["terminalReason"] = serde_json::json!("aborted_streaming");
        }
        self.emit_and_wait_until_dispatched(record);
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        mcp_child::kill_spawned(self);
    }
}

/// Names a courier startup failure with the child's own cause.
///
/// The generic `fixture_failure` code stays for wire defects; setup failures
/// carry their evidence in the message so the next occurrence is readable
/// from the failing run alone.
pub(super) fn courier_startup_failure(detail: &str) -> swallowtail_runtime::RuntimeFailure {
    swallowtail_runtime::RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
        "fixture.claude_agent_sdk.registered_courier_startup_failed",
        format!(
            "Claude Agent SDK fixture could not start the declared registered-tool courier: {detail}"
        ),
    ))
}

pub(super) fn fixture_failure() -> swallowtail_runtime::RuntimeFailure {
    swallowtail_runtime::RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
        "fixture.claude_agent_sdk.failed",
        "Claude Agent SDK sidecar fixture failed",
    ))
}

/// Leased working-resource root the fixture reports back through the wire.
pub(super) const FIXTURE_CWD: &str = "/fixture/claude-agent-sdk-workspace";
/// Selected model the fixture confirms as effective.
pub(super) const FIXTURE_MODEL: &str = "claude-sonnet-5";
