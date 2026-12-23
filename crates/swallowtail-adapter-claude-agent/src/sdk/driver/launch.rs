//! Sidecar launch: leases, host-owned process tree, and protocol pump.
//!
//! Every acquisition is recorded in the open guard the instant it succeeds, so
//! a caller deadline that drops this future mid-flight still leaves the guard
//! holding what was acquired. Failure paths return the error and let the guard
//! release; they never release behind its back, because a partially acquired
//! open and a fully acquired one must clean up the same way.

use super::registered_resume::RootIdentity;
use super::{ClaudeAgentSdkDriver, PendingSession, Reservations, SessionLaunch};
use crate::sdk::connection::SdkConnection;
use crate::sdk::failure::failure;
use crate::sdk::guardian::OpenGuard;
use std::path::Path;
use std::sync::Arc;
use swallowtail_core::PreflightPlan;
use swallowtail_runtime::{
    ExecutableRef, HostServices, ProcessHandle, ProcessRequest, ResourceRepresentation,
    RuntimeFailure,
};

impl ClaudeAgentSdkDriver {
    /// Acquires the credential and resource leases, starts the sidecar inside
    /// the host's descendant-tree authority, and starts the protocol pump.
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(super) async fn spawn_session(
        &self,
        plan: &PreflightPlan,
        launch: SessionLaunch<'_>,
        services: HostServices,
        guard: &OpenGuard,
        expected_root: Option<&RootIdentity>,
    ) -> Result<PendingSession, RuntimeFailure> {
        let SessionLaunch {
            request_id,
            working_resource,
            access_policy,
            reservations,
        } = launch;
        let Reservations {
            pump: pump_reservation,
            pump_scope: scope,
            close_guardian,
        } = reservations;
        let credential_service = services
            .credential()
            .cloned()
            .expect("validated sidecar credential service");
        let credential = credential_service
            .acquire(
                scope.clone(),
                self.credential.clone(),
                plan.endpoint_audience().clone(),
            )
            .await?;
        guard.ledger().record_credential(credential);

        // Only a delegated lease is admissible: this route never receives,
        // stores, or forwards a subscription credential value.
        if !guard
            .ledger()
            .credential_matches(&scope, &self.credential, plan.endpoint_audience())
        {
            return Err(failure(
                "swallowtail.claude-agent.sdk.credential_lease_rejected",
                "Claude Agent SDK sidecar requires a matching delegated credential lease",
            ));
        }

        let resource_service = services
            .working_resource()
            .cloned()
            .expect("validated sidecar working-resource service");
        // The admitted tool set, or the registered-only explicit lease,
        // decides the access this session asks for. A host that grants less
        // fails the lease agreement below, so no write can reach a read-only
        // working resource.
        let resource = resource_service
            .resolve(
                scope.clone(),
                working_resource.clone(),
                self.profile.resource_access(),
                ResourceRepresentation::Filesystem,
            )
            .await?;
        let (leased_cwd, host_cwd) = guard.ledger().record_session_resource(
            &scope,
            resource,
            access_policy,
            &working_resource,
        )?;
        let observed_root =
            if self.registered.is_some() && self.profile.same_host_registered_tool_resume() {
                let root = RootIdentity::observe(Path::new(&host_cwd))?;
                if let Some(expected_root) = expected_root
                    && !expected_root.matches(&root)?
                {
                    return Err(failure(
                        "swallowtail.claude-agent.sdk.registered_resume_root_mismatch",
                        "Claude Agent SDK registered-tool resume root directory identity changed",
                    ));
                }
                Some(root)
            } else {
                None
            };

        let process_request = ProcessRequest::new(ExecutableRef::from_instance_target(
            plan.instance_target_ref(),
        ))
        .with_environment([self.environment.clone()])
        .with_working_resource(working_resource.clone());
        let process: Arc<dyn ProcessHandle> = Arc::from(
            services
                .process()
                .expect("validated sidecar process service")
                .start(scope.clone(), process_request)
                .await?,
        );
        guard.ledger().record_process(Arc::clone(&process));

        let connection = SdkConnection::new(Arc::clone(&process), services.clone());
        // The guard owns the transport as well: its ordered cleanup terminates
        // through the same connection the open path would have used.
        guard.ledger().record_connection(Arc::clone(&connection));
        let pump = Arc::clone(&connection);
        // Reservation-backed as well, so a session dropped without close hands
        // its pump to the owning host rather than joining it on the dropping
        // thread.
        let pump_task = crate::sdk::guardian::spawn_reserved(
            &services,
            pump_reservation,
            Box::pin(async move { pump.pump().await }),
        )?;
        guard.ledger().record_pump(pump_task);

        Ok(PendingSession {
            request_id,
            connection,
            services,
            leased_cwd,
            working_resource,
            access_policy: access_policy.clone(),
            close_guardian: Some(close_guardian),
            registered: None,
            observed_root,
            registered_resume: None,
        })
    }
}
