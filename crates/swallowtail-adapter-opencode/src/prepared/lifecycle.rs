use super::OpenCodePreparationProbe;
use crate::driver::{Interrupt, OnInterrupt, race_with_wait};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use swallowtail_runtime::{HostServices, RuntimeFailure};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ProbeInterrupt {
    /// Return immediately on deadline or cancellation, dropping the stalled future.
    Abandon,
    /// Set the cancellation flag and keep polling the work to completion.
    Drain,
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(super) async fn complete_probe_work<T, F>(
    work: F,
    probe: &OpenCodePreparationProbe,
    services: &HostServices,
    cancelled: Arc<AtomicBool>,
    on_interrupt: ProbeInterrupt,
) -> Result<T, RuntimeFailure>
where
    F: Future<Output = Result<T, RuntimeFailure>>,
{
    let (result, terminal) =
        complete_probe_work_outcome(work, probe, services, cancelled, on_interrupt).await;
    match terminal {
        Some(terminal) => Err(terminal_failure(terminal)),
        None => result.expect("uninterrupted probe work yields a result"),
    }
}

#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(super) async fn complete_probe_work_outcome<T, F>(
    work: F,
    probe: &OpenCodePreparationProbe,
    services: &HostServices,
    cancelled: Arc<AtomicBool>,
    on_interrupt: ProbeInterrupt,
) -> (Option<Result<T, RuntimeFailure>>, Option<ProbeTerminal>)
where
    F: Future<Output = Result<T, RuntimeFailure>>,
{
    let deadline = services
        .time()
        .expect("validated time service")
        .wait_until(probe.deadline);
    let mode = match on_interrupt {
        ProbeInterrupt::Abandon => OnInterrupt::Abandon,
        ProbeInterrupt::Drain => OnInterrupt::Drain,
    };
    let race = race_with_wait(
        work,
        Some(probe.cancellation.wait_requested()),
        Some(deadline),
        &cancelled,
        mode,
    )
    .await;
    let terminal = race.interrupt.map(|interrupt| match interrupt {
        Interrupt::Cancelled => ProbeTerminal::Cancelled,
        Interrupt::Deadline => ProbeTerminal::TimedOut,
    });
    (race.value, terminal)
}

pub(super) fn terminal_failure(terminal: ProbeTerminal) -> RuntimeFailure {
    match terminal {
        ProbeTerminal::Cancelled => crate::failure::failure(
            "swallowtail.opencode.preparation.cancelled",
            "OpenCode preparation was cancelled",
        ),
        ProbeTerminal::TimedOut => crate::failure::failure(
            "swallowtail.opencode.preparation.timed_out",
            "OpenCode preparation timed out",
        ),
    }
}

#[derive(Clone, Copy)]
pub(super) enum ProbeTerminal {
    Cancelled,
    TimedOut,
}
