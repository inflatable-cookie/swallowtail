//! Descendant-tree close for one Claude Agent SDK sidecar session.
//!
//! Close owns nothing itself and starts nothing fallible. The enclosing
//! guardian task was started before this session took any effect, so closing is
//! two infallible steps: resolve any live turn, then hand the guardian the
//! connection, the sidecar process, the pump, any remaining turn-deadline task,
//! and both leases at once.
//!
//! That handover happens **before** the public cleanup future exists. The
//! runtime may refuse an already-elapsed deadline, a missing time service, or
//! the wrong host without ever polling that future, and a caller may drop it
//! after one pending poll; in both cases the guardian already owns the whole
//! continuation and is transferred to its owning host by its own drop rather
//! than joined on the dropping thread.
//!
//! The guardian then runs the single ordered continuation: interrupt a live
//! turn, end sidecar input through the explicit close command, await the
//! sidecar's own bounded join of its retained native handle, make the declared
//! descendant termination attempt through host authority, observe the root,
//! join the pump, release the resource, then release the credential.
//!
//! The sidecar's join covers its direct native child only; owned-tree
//! completion is the host's evidence, and only `OwnedTreeEmpty` may support
//! `Clean`. On a root-only platform a confirmed root exit after the declared
//! termination attempt is the accepted route-qualified degraded outcome, and
//! an observed survivor or unconfirmed root exit is failure.

use crate::sdk::close::ClaudeAgentSdkCloseState;
use crate::sdk::driver::registered_resume::{
    HostIssuerIdentity, RegisteredAttachmentIdentity, RetiredRegisteredSession, RootIdentity,
    retire_verified,
};
use crate::sdk::guardian::{CleanupReport, Cooperative, Owned, SessionGuardian};
use swallowtail_core::SafeDiagnostic;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_runtime::DeadlineBound;
use swallowtail_runtime::{
    CleanupOutcome, Deadline, HostServices, ProcessTreeCompletion, RegisteredToolLeaseGeneration,
    SessionResumeBinding,
};

pub(super) struct PendingRetirement {
    issuer: HostIssuerIdentity,
    binding: SessionResumeBinding,
    attachment: RegisteredAttachmentIdentity,
    root: RootIdentity,
    generation: RegisteredToolLeaseGeneration,
}

/// Takes everything the session still owns and hands it to the guardian.
///
/// Synchronous and infallible: the guardian task already exists, so this cannot
/// fail after the session holds live state. Returns the guardian so the caller
/// can wait for its ordered continuation; dropping the returned guardian is a
/// host handoff, not a join.
pub(super) fn activate(
    session: &mut super::ClaudeAgentSdkSessionHandle,
    deadline: Deadline,
    cooperative_close: bool,
) -> (Option<SessionGuardian>, Option<PendingRetirement>) {
    let Some(guardian) = session.close_guardian.take() else {
        return (None, None);
    };
    let active = session.active.lock_unpoisoned().take();
    // Closing the session ends any live turn first. The turn must
    // reach its terminal outcome before its host-deadline task can be
    // joined: that task waits on completion or expiry, so joining it
    // while the turn is still open would wait for an event that close
    // itself just prevented.
    if session.cancellation.was_requested()
        && let Some(active) = &active
    {
        // The consumer already asked the session to cancel; close
        // is where that request actually reaches the tree.
        active.turn.mark_cancelled();
    }
    let turn_to_interrupt = active
        .as_ref()
        .filter(|active| !active.turn.is_reusable())
        .map(|active| active.turn.clone());
    if let Some(active) = &active
        && !active.turn.is_finished()
    {
        active.turn.mark_cancelled();
        active.turn.fail_connection(SafeDiagnostic::new(
            "swallowtail.claude-agent.sdk.session_closing",
            "Claude Agent SDK sidecar session closed while a turn was active",
        ));
    }
    let mut registered_resume = session.registered_resume.take();
    let active_guard = registered_resume
        .as_mut()
        .and_then(|state| state.active_guard.take());
    let pending_retirement = if cooperative_close
        && session.readiness.readiness_state() == "confirmed"
        && session.first_turn_rejection.is_none()
        && let Some(binding) = session.resume_binding.clone()
        && let Some(state) = registered_resume
    {
        Some(PendingRetirement {
            issuer: state.issuer,
            binding,
            attachment: state.attachment,
            root: state.root,
            generation: state.generation,
        })
    } else {
        None
    };
    let mut owned = Owned {
        connection: Some(session.connection.clone()),
        process: Some(session.connection.process()),
        pump: session.pump_task.take(),
        scoped: Vec::new(),
        resource: session.resource.take(),
        credential: session.credential.take(),
        registered: session
            .registered
            .as_mut()
            .and_then(super::super::registered::ClaudeAgentSdkRegisteredToolSession::take_lease),
        registered_cause: Some(if cooperative_close {
            swallowtail_runtime::RegisteredToolCleanupCause::ExplicitClose
        } else {
            swallowtail_runtime::RegisteredToolCleanupCause::ProviderFailure
        }),
        active_guard,
    };
    drop(session.registered.take());
    if let Some(mut active) = active
        && let Some(task) = active.deadline_task.take()
    {
        owned.scoped.push(task);
    }
    let cooperative = if cooperative_close {
        Cooperative::Session { turn_to_interrupt }
    } else {
        // A session dropped without close carries no caller deadline, so there
        // is no bound to spend on cooperative stages. The guardian goes
        // straight to the host termination request and the ordered release.
        Cooperative::None
    };
    guardian.activate(owned, cooperative, deadline);
    (Some(guardian), pending_retirement)
}

/// Waits for the activated guardian inside the caller's one cleanup deadline.
#[expect(
    clippy::expect_used,
    reason = "invariant established by validation earlier on this path"
)]
pub(super) async fn settle(
    guardian: Option<SessionGuardian>,
    pending_retirement: Option<PendingRetirement>,
    services: &HostServices,
    deadline: Deadline,
) -> CleanupOutcome {
    let Some(guardian) = guardian else {
        // Unreachable after open: the session cannot exist without its
        // pre-started guardian, and close consumes it exactly once.
        return guardian_unavailable();
    };
    let bounded = DeadlineBound::new(
        services
            .time()
            .cloned()
            .expect("validated sidecar time service"),
        deadline,
    );
    match guardian.settle(&bounded).await {
        Some(mut report) => {
            let outcome = decide(&report);
            let active_guard = report.active_guard.take();
            if is_verified_clean_retirement(&report, &outcome)
                && let (Some(guard), Some(pending)) = (active_guard, pending_retirement)
            {
                retire_verified(
                    guard,
                    RetiredRegisteredSession {
                        issuer: pending.issuer,
                        binding: pending.binding,
                        attachment: pending.attachment,
                        root: pending.root,
                        predecessor_generation: pending.generation,
                    },
                );
            }
            outcome
        }
        // The guardian was accepted for reaping and still owns the process,
        // the pump, and both leases. Ownership transfer is not cleanup.
        None => CleanupOutcome::Failed(SafeDiagnostic::new(
            "swallowtail.claude-agent.sdk.close_cleanup_unconfirmed",
            "Claude Agent SDK sidecar cleanup did not complete inside the caller cleanup deadline",
        )),
    }
}

fn is_verified_clean_retirement(report: &CleanupReport, outcome: &CleanupOutcome) -> bool {
    *outcome == CleanupOutcome::Clean
        && report.pump_joined
        && report.root_exit == Some(ProcessTreeCompletion::OwnedTreeEmpty)
        && report.cooperative_failure.is_none()
        && report.registered == Some(CleanupOutcome::Clean)
        && matches!(
            report.resource,
            CleanupOutcome::Clean | CleanupOutcome::NotApplicable
        )
        && matches!(
            report.credential,
            CleanupOutcome::Clean | CleanupOutcome::NotApplicable
        )
}

/// Projects one finished ordered continuation onto the contract outcome.
///
/// Only an actual pump join makes the recorded root exit readable, so a
/// continuation that could not join its own scoped work still reports an
/// unconfirmed root.
fn decide(report: &CleanupReport) -> CleanupOutcome {
    let root_exit = if report.pump_joined {
        report.root_exit
    } else {
        None
    };
    let state = ClaudeAgentSdkCloseState::decide(report.native_join, root_exit);
    let cooperative = report
        .cooperative_failure
        .clone()
        .map_or(CleanupOutcome::NotApplicable, CleanupOutcome::Failed);
    let registered = report
        .registered
        .clone()
        .unwrap_or(CleanupOutcome::NotApplicable);
    let outcome = CleanupOutcome::merge(
        CleanupOutcome::merge(
            CleanupOutcome::merge(
                CleanupOutcome::merge(state.cleanup_outcome(), cooperative),
                registered,
            ),
            report.resource.clone(),
        ),
        report.credential.clone(),
    );
    append_close_evidence(outcome, report.close_evidence.as_ref())
}

fn append_close_evidence(
    outcome: CleanupOutcome,
    evidence: Option<&crate::sdk::close::SidecarCloseEvidence>,
) -> CleanupOutcome {
    let Some(evidence) = evidence else {
        return outcome;
    };
    match outcome {
        CleanupOutcome::Degraded(diagnostic) => {
            CleanupOutcome::Degraded(with_close_evidence(diagnostic, evidence))
        }
        CleanupOutcome::Failed(diagnostic) => {
            CleanupOutcome::Failed(with_close_evidence(diagnostic, evidence))
        }
        other => other,
    }
}

fn with_close_evidence(
    diagnostic: SafeDiagnostic,
    evidence: &crate::sdk::close::SidecarCloseEvidence,
) -> SafeDiagnostic {
    SafeDiagnostic::new(
        diagnostic.code(),
        format!(
            "{}; {}",
            diagnostic.message(),
            evidence.diagnostic_fragment()
        ),
    )
    .with_failure_classification(diagnostic.failure_classification())
}

fn guardian_unavailable() -> CleanupOutcome {
    CleanupOutcome::Failed(SafeDiagnostic::new(
        "swallowtail.claude-agent.sdk.close_guardian_unavailable",
        "Claude Agent SDK sidecar could not start its enclosing cleanup guardian",
    ))
}
