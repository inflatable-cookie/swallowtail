use super::{
    CODEX_INSTALL_GUIDANCE, attach_install_guidance, parse_version, probe_process,
    stop_and_classify,
};
use crate::selection::CODEX_CLI_AXIS;
use crate::{CodexAppServerDriver, CodexExecDriver};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use swallowtail_core::{
    DiscoveryOutcome, DiscoveryStatus, ExecutionHostId, InterfaceVersionAxis, SafeDiagnostic,
};
use swallowtail_runtime::{
    BoxFuture, ControlPriority, Controlled, Deadline, DeadlineObservation, DiscoveryCancellation,
    ExecutableRef, HostServices, InstalledExecutableDiscoveryRequest, InstalledExecutableTarget,
    MonotonicInstant, ProcessExit, ProcessHandle, RequestId, RuntimeFailure, ScopeId, TimeService,
    race_with_controls,
};

#[test]
fn absent_guidance_is_frozen_and_present_outcomes_have_none() {
    let absent = attach_install_guidance(DiscoveryOutcome::new(DiscoveryStatus::Absent, None));
    let guidance = absent.install_guidance().expect("absent guidance");
    assert_eq!(guidance, &CODEX_INSTALL_GUIDANCE);
    assert_eq!(CodexExecDriver::install_guidance(), CODEX_INSTALL_GUIDANCE);
    assert_eq!(
        CodexAppServerDriver::install_guidance(),
        CODEX_INSTALL_GUIDANCE
    );
    assert_eq!(guidance.display_name(), "Codex CLI");
    assert_eq!(
        guidance.command(),
        "curl -fsSL https://chatgpt.com/codex/install.sh | sh"
    );
    assert_eq!(
        guidance.documentation_url(),
        "https://github.com/openai/codex/blob/main/README.md#installing-and-running-codex-cli"
    );
    assert_eq!(guidance.frozen_on(), "2026-09-06");

    let present = attach_install_guidance(DiscoveryOutcome::new(DiscoveryStatus::Discovered, None));
    assert!(present.install_guidance().is_none());
}

#[test]
fn parser_accepts_one_exact_codex_cli_semver() {
    let binding = parse_version(
        b"codex-cli 0.145.0\n",
        InterfaceVersionAxis::new(CODEX_CLI_AXIS).unwrap(),
    )
    .expect("version parses");
    assert_eq!(binding.version().as_str(), "0.145.0");
}

#[test]
fn parser_rejects_raw_payload_variants() {
    for output in [
        b"0.145.0".as_slice(),
        b"codex-cli latest".as_slice(),
        b"codex-cli 0.145.0 extra".as_slice(),
        b"private payload".as_slice(),
    ] {
        assert!(
            parse_version(output, InterfaceVersionAxis::new(CODEX_CLI_AXIS).unwrap()).is_none()
        );
    }
}

use swallowtail_testkit::{FakeClock, ScriptedProcess, ScriptedProcessService};

#[test]
fn stop_and_classify_preserves_desired_outcome_when_force_stop_errors_after_clean_graceful_stop() {
    let process =
        ScriptedProcess::new().with_force_stop_error(RuntimeFailure::new(SafeDiagnostic::new(
            "test.already_exited",
            "process already exited after graceful stop",
        )));
    let result = futures_executor::block_on(stop_and_classify(
        &process,
        &(Arc::new(FakeClock::immediate_at(10)) as Arc<dyn TimeService>),
        DiscoveryOutcome::new(DiscoveryStatus::TimedOut, None),
    ));
    assert_eq!(result.status(), DiscoveryStatus::TimedOut);
}

#[test]
fn wait_for_exit_bounds_hanging_wait_by_deadline() {
    let process = ScriptedProcess::new().with_wait_pending();
    let deadline_instant = MonotonicInstant::from_ticks(1);
    let mut deadline: BoxFuture<'static, DeadlineObservation> = Box::pin(async move {
        DeadlineObservation::new(Deadline::at(deadline_instant), deadline_instant)
    });
    let mut cancelled: BoxFuture<'static, ()> = Box::pin(std::future::pending());
    let signal = futures_executor::block_on(race_with_controls(
        process.wait(),
        Some(&mut cancelled),
        Some(&mut deadline),
        ControlPriority::ControlsFirst,
    ));
    assert!(matches!(signal, Controlled::Deadline));
}

#[test]
fn probe_process_bounds_hanging_wait_through_teardown_and_reports_cleanup_failed() {
    let host_id = ExecutionHostId::new("codex.discovery.teardown-test").expect("host id is valid");
    let services = HostServices::new(host_id.clone())
        .with_time(Arc::new(FakeClock::immediate_at(10)))
        .with_process(Arc::new(ScriptedProcessService::with_process(
            ScriptedProcess::new().with_wait_pending(),
        )));
    let axis = InterfaceVersionAxis::new(CODEX_CLI_AXIS).expect("axis is valid");
    let request = InstalledExecutableDiscoveryRequest::new(
        RequestId::new("codex.discovery.teardown-req").expect("request id is valid"),
        ScopeId::new("codex.discovery.teardown-scope").expect("scope is valid"),
        host_id,
        InstalledExecutableTarget::new(
            ExecutableRef::new("codex.fixture").expect("executable ref is valid"),
            axis,
        ),
        Deadline::at(MonotonicInstant::from_ticks(20)),
        DiscoveryCancellation::new(),
    );
    let claim = crate::selection::codex_exec_claim();
    let result = futures_executor::block_on(probe_process(request, services, claim))
        .expect("probe returns bounded outcome instead of hanging");
    assert_eq!(result.status(), DiscoveryStatus::CleanupFailed);
}

#[test]
fn probe_process_bounds_hanging_stop_requests_through_teardown() {
    for hang_graceful in [true, false] {
        let host_id =
            ExecutionHostId::new("codex.discovery.stop-hang-test").expect("host id is valid");
        let process = if hang_graceful {
            ScriptedProcess::new()
                .with_wait_pending()
                .with_request_stop_pending()
        } else {
            ScriptedProcess::new()
                .with_wait_pending()
                .with_force_stop_pending()
        };
        let services = HostServices::new(host_id.clone())
            .with_time(Arc::new(FakeClock::immediate_at(10)))
            .with_process(Arc::new(ScriptedProcessService::with_process(process)));
        let axis = InterfaceVersionAxis::new(CODEX_CLI_AXIS).expect("axis is valid");
        let request = InstalledExecutableDiscoveryRequest::new(
            RequestId::new("codex.discovery.stop-hang-req").expect("request id is valid"),
            ScopeId::new("codex.discovery.stop-hang-scope").expect("scope is valid"),
            host_id,
            InstalledExecutableTarget::new(
                ExecutableRef::new("codex.fixture").expect("executable ref is valid"),
                axis,
            ),
            Deadline::at(MonotonicInstant::from_ticks(20)),
            DiscoveryCancellation::new(),
        );
        let claim = crate::selection::codex_exec_claim();
        let result = futures_executor::block_on(probe_process(request, services, claim))
            .expect("probe returns bounded outcome instead of hanging on pending stop");
        assert_eq!(result.status(), DiscoveryStatus::CleanupFailed);
    }
}

/// Resolves once the process is waiting, and only for the probe's own deadline.
struct GatedDeadline(ScriptedProcess, Deadline);

impl Future for GatedDeadline {
    type Output = DeadlineObservation;

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        if self.0.wait_calls() > 0 {
            Poll::Ready(DeadlineObservation::new(self.1, self.1.instant()))
        } else {
            Poll::Pending
        }
    }
}

struct LateExpiryTime {
    process: ScriptedProcess,
    /// Whether the teardown budget runs out before a stuck step finishes.
    teardown_expires: bool,
}

const PROBE_DEADLINE_TICKS: u64 = 20;

impl TimeService for LateExpiryTime {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant::from_ticks(10)
    }

    fn wait_until(&self, deadline: Deadline) -> BoxFuture<'static, DeadlineObservation> {
        if deadline.instant() == MonotonicInstant::from_ticks(PROBE_DEADLINE_TICKS) {
            Box::pin(GatedDeadline(self.process.clone(), deadline))
        } else if self.teardown_expires {
            Box::pin(async move { DeadlineObservation::new(deadline, deadline.instant()) })
        } else {
            Box::pin(std::future::pending())
        }
    }
}

fn probe_after_eof(exits_when_stopped: bool, teardown_expires: bool) -> (DiscoveryStatus, bool) {
    let process = if exits_when_stopped {
        ScriptedProcess::new()
            .with_stdout(b"codex-cli 0.145.0\n")
            .with_exit_on_request_stop(ProcessExit::new(true, Some(0)))
    } else {
        ScriptedProcess::new()
            .with_stdout(b"codex-cli 0.145.0\n")
            .with_wait_pending()
    };
    let host_id = ExecutionHostId::new("codex.discovery.late-expiry").expect("host id is valid");
    let services = HostServices::new(host_id.clone())
        .with_time(Arc::new(LateExpiryTime {
            process: process.clone(),
            teardown_expires,
        }))
        .with_process(Arc::new(ScriptedProcessService::with_process(
            process.clone(),
        )));
    let axis = InterfaceVersionAxis::new(CODEX_CLI_AXIS).expect("axis is valid");
    let request = InstalledExecutableDiscoveryRequest::new(
        RequestId::new("codex.discovery.late-expiry-req").expect("request id is valid"),
        ScopeId::new("codex.discovery.late-expiry-scope").expect("scope is valid"),
        host_id,
        InstalledExecutableTarget::new(
            ExecutableRef::new("codex.fixture").expect("executable ref is valid"),
            axis,
        ),
        Deadline::at(MonotonicInstant::from_ticks(PROBE_DEADLINE_TICKS)),
        DiscoveryCancellation::new(),
    );
    let claim = crate::selection::codex_exec_claim();
    let result = futures_executor::block_on(probe_process(request, services, claim))
        .expect("probe returns a bounded outcome");
    assert_eq!(
        process.read_output_calls(),
        2,
        "the probe read the version line and then EOF before the deadline fired"
    );
    (result.status(), process.request_stop_calls() > 0)
}

#[test]
fn a_deadline_that_fires_after_eof_while_wait_is_pending_stops_the_process_and_times_out() {
    let (status, stopped) = probe_after_eof(true, false);
    assert_eq!(status, DiscoveryStatus::TimedOut);
    assert!(stopped, "teardown asked the process to stop");
}

#[test]
fn a_process_that_ignores_stop_after_eof_is_bounded_and_reports_cleanup_failed() {
    let (status, stopped) = probe_after_eof(false, true);
    assert_eq!(status, DiscoveryStatus::CleanupFailed);
    assert!(stopped, "teardown asked the process to stop");
}
