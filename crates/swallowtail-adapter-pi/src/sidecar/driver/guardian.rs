use super::session::cleanup::{release_credential, release_resource};
use super::session::{ActiveSlot, cleanup_failure, settle_deadline_and_attachment};
use crate::driver::cleanup::{
    graceful_shutdown_deadline, join_session_pump, spawn_session_pump, stop_session_process,
};
use crate::driver::{deadline_elapsed, run_before_deadline, start_process_before_deadline};
use crate::failure::failure;
use crate::sidecar::{PiSdkSidecarWire, connection::SidecarConnection};
use serde_json::json;
use std::sync::Arc;
use swallowtail_core::sync::MutexExt as _;
use swallowtail_core::{CredentialRef, EndpointAudience};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, CredentialLease, Deadline, HostServices, JoinedTask, ProcessHandle,
    ProcessRequest, ReapGuardian, ResourceLease, RuntimeFailure, ScopeId,
};

/// One reservation-backed task owns the ordered continuation after an open or
/// close caller leaves. Before activation the caller records each acquisition
/// here, with no suspension between taking ownership and recording it.
pub(super) struct CleanupGuardian {
    scope: ScopeId,
    services: HostServices,
    pub(super) owned: CleanupWork,
    activated: bool,
    guardian: ReapGuardian<CleanupWork, CleanupOutcome>,
}

#[derive(Default)]
pub(super) struct CleanupWork {
    pub(super) credential: Option<CredentialLease>,
    pub(super) resource: Option<ResourceLease>,
    pub(super) active: Option<ActiveSlot>,
    pub(super) process: Option<OwnedProcess>,
    pub(super) native_close: bool,
    pub(super) hard_deadline: Option<Deadline>,
}

pub(super) enum OwnedProcess {
    Unpumped(Arc<dyn ProcessHandle>),
    Pumping(Arc<SidecarConnection>, Box<dyn JoinedTask>),
}

impl CleanupGuardian {
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(super) fn arm(services: &HostServices, scope: ScopeId) -> Result<Self, RuntimeFailure> {
        let tasks = services.task().expect("validated sidecar task service");
        let reservation = tasks.reserve_reap(scope.clone())?;
        let cleanup_services = services.clone();
        let guardian = ReapGuardian::arm(
            services,
            reservation,
            scope.clone(),
            move |work: CleanupWork| -> BoxFuture<'static, CleanupOutcome> {
                Box::pin(async move { work.run(&cleanup_services).await })
            },
        )?;
        Ok(Self {
            scope,
            services: services.clone(),
            owned: CleanupWork::default(),
            activated: false,
            guardian,
        })
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(super) async fn acquire_credential(
        &mut self,
        reference: &CredentialRef,
        audience: &EndpointAudience,
    ) -> Result<(), RuntimeFailure> {
        let credential = self
            .services
            .credential()
            .expect("validated sidecar credential service")
            .acquire(self.scope.clone(), reference.clone(), audience.clone())
            .await?;
        let matches = matches!(credential, CredentialLease::Delegated(_))
            && credential.scope() == &self.scope
            && credential.reference() == reference
            && credential.audience() == audience;
        self.owned.credential = Some(credential);
        if matches {
            Ok(())
        } else {
            Err(failure(
                "swallowtail.pi.sdk-sidecar.credential_lease_rejected",
                "Pi SDK sidecar requires a matching delegated credential lease",
            ))
        }
    }

    pub(super) async fn launch(
        &mut self,
        request: ProcessRequest,
        wire: PiSdkSidecarWire,
        deadline: Option<Deadline>,
        timeout_code: &'static str,
        timeout_message: &'static str,
    ) -> Result<Arc<SidecarConnection>, RuntimeFailure> {
        let process = start_process_before_deadline(
            self.scope.clone(),
            request,
            deadline,
            &self.services,
            timeout_code,
            timeout_message,
        )
        .await?;
        self.owned.process = Some(OwnedProcess::Unpumped(Arc::clone(&process)));
        if deadline_elapsed(deadline, &self.services) {
            return Err(failure(timeout_code, timeout_message));
        }

        let connection = SidecarConnection::for_wire(process, self.services.clone(), wire);
        let pump = spawn_session_pump(
            self.scope.clone(),
            &self.services,
            Arc::clone(&connection).pump(),
        )?;
        self.owned.process = Some(OwnedProcess::Pumping(Arc::clone(&connection), pump));
        Ok(connection)
    }

    fn activate(&mut self) {
        if !self.activated {
            self.activated = true;
            self.guardian.activate(std::mem::take(&mut self.owned));
        }
    }

    pub(super) async fn finish(mut self) -> CleanupOutcome {
        self.activate();
        self.guardian.finish().await.unwrap_or_else(|| {
            cleanup_failure(
                "swallowtail.pi.sdk-sidecar.guardian_join_failed",
                "Pi SDK sidecar cleanup guardian did not join cleanly",
            )
        })
    }
}

impl Drop for CleanupGuardian {
    fn drop(&mut self) {
        // Hand the owned set over so cleanup runs; the inner guardian then
        // transfers its unfinished task to the host.
        self.activate();
    }
}

impl CleanupWork {
    pub(super) async fn run(self, services: &HostServices) -> CleanupOutcome {
        let active = self.active.and_then(|slot| slot.lock_unpoisoned().take());
        let interrupt = active
            .as_ref()
            .map(|active| &active.turn)
            .filter(|turn| turn.cancel_for_close())
            .cloned();
        let process = match self.process {
            Some(OwnedProcess::Pumping(connection, pump)) => {
                let deadline = graceful_shutdown_deadline(services, self.hard_deadline);
                let graceful = async {
                    if let Some(turn) = interrupt {
                        // Leave part of the shutdown window for native close.
                        let _ = run_before_deadline(
                            connection.abort_command(
                                connection.next_command_id("abort"),
                                json!({}),
                                turn,
                            ),
                            graceful_shutdown_deadline(services, deadline),
                            services,
                            "swallowtail.pi.sdk-sidecar.close_abort_timed_out",
                            "Pi SDK sidecar close timed out awaiting abort acknowledgement",
                        )
                        .await;
                    }
                    if self.native_close {
                        connection
                            .close_session(connection.next_command_id("close"), deadline)
                            .await;
                    } else {
                        connection.begin_close().await;
                    }
                };
                stop_session_process(
                    graceful,
                    join_session_pump(pump, || connection.cleanup_outcome()),
                    connection.force_stop(),
                    deadline,
                    services,
                )
                .await
            }
            Some(OwnedProcess::Unpumped(process)) => {
                let stopped = process.force_stop().await;
                let waited = process.wait().await;
                match stopped.and(waited) {
                    Ok(_) => CleanupOutcome::Clean,
                    Err(error) => CleanupOutcome::Failed(error.diagnostic().clone()),
                }
            }
            None => CleanupOutcome::NotApplicable,
        };
        let active = match active {
            Some(active) => {
                settle_deadline_and_attachment(active.deadline_task, active.attachment).await
            }
            None => CleanupOutcome::NotApplicable,
        };
        let resource = release_resource(self.resource, services).await;
        let credential = release_credential(self.credential, services).await;
        CleanupOutcome::merge(
            CleanupOutcome::merge(CleanupOutcome::merge(active, process), resource),
            credential,
        )
    }
}
