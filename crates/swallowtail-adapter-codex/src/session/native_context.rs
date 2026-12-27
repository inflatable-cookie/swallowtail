use super::CodexSessionHandle;
use crate::chatgpt_preflight::{AccountGuardOutcome, check_account_guard};
use crate::native_sign_in::verify_ordinary_signed_in_account;
use crate::rpc::failure;
use crate::workspace_discovery::{
    AttachedCheckout, CodexNativeDiscoveryEvidence, CodexNativeDiscoveryRequest, deadline_refused,
    stale,
};
use std::path::Path;
use swallowtail_runtime::{Deadline, DeadlineBound, HostServices, RuntimeFailure};

impl CodexSessionHandle {
    pub(crate) async fn discover_native_context(
        &mut self,
        request: CodexNativeDiscoveryRequest,
        services: &HostServices,
    ) -> Result<CodexNativeDiscoveryEvidence, RuntimeFailure> {
        self.capture_native_context(&request, None, request.deadline(), services)
            .await
    }

    pub(crate) async fn revalidate_native_context(
        &mut self,
        evidence: &CodexNativeDiscoveryEvidence,
        deadline: Deadline,
        services: &HostServices,
    ) -> Result<(), RuntimeFailure> {
        if !evidence.is_current_on(&self.connection) {
            return Err(stale());
        }
        self.capture_native_context(evidence.request(), Some(evidence), deadline, services)
            .await
            .map(drop)
    }

    async fn capture_native_context(
        &mut self,
        request: &CodexNativeDiscoveryRequest,
        expected: Option<&CodexNativeDiscoveryEvidence>,
        deadline: Deadline,
        services: &HostServices,
    ) -> Result<CodexNativeDiscoveryEvidence, RuntimeFailure> {
        services.require_execution_host(self.resume_binding.execution_host_id())?;
        let time = services.time().cloned().ok_or_else(deadline_refused)?;
        let bound = DeadlineBound::new(time, deadline);
        if bound.expired() {
            return Err(deadline_refused());
        }
        if self.connection.has_active_turn() {
            return Err(failure(
                "swallowtail.codex.workspace_discovery.turn_active",
                "Codex native discovery requires a session without an active turn",
            ));
        }
        let evidence = bound
            .run(self.capture_verified_context(request, expected, services))
            .await
            .ok_or_else(deadline_refused)??;
        if bound.expired() {
            return Err(deadline_refused());
        }
        Ok(evidence)
    }

    async fn capture_verified_context(
        &mut self,
        request: &CodexNativeDiscoveryRequest,
        expected: Option<&CodexNativeDiscoveryEvidence>,
        services: &HostServices,
    ) -> Result<CodexNativeDiscoveryEvidence, RuntimeFailure> {
        let (Some(guard), Some(baseline)) = (self.signed_in_guard.clone(), self.account_guard)
        else {
            return Err(unattached());
        };
        // Match the pre-dispatch rule: a routing notice allows verification,
        // while an observed switch does not.
        if let AccountGuardOutcome::Invalidated(refusal) =
            check_account_guard(baseline, self.connection.account_update_snapshot())
        {
            return Err(failure(refusal.diagnostic_code(), refusal.summary()));
        }
        let (_observed, verified) = verify_ordinary_signed_in_account(
            &self.connection,
            &self.access,
            Some((&guard.fingerprint, Some(guard.plan))),
        )
        .await?;
        self.account_guard = Some(verified);

        let (lease, root) = self.access.trusted_checkout().ok_or_else(unattached)?;
        let evidence = AttachedCheckout {
            connection: &self.connection,
            services,
            lease,
            root: Path::new(root),
            instruction_sources: &self.instruction_sources,
        }
        .capture(request, expected)
        .await?;
        match check_account_guard(verified, self.connection.account_update_snapshot()) {
            AccountGuardOutcome::Clear => Ok(evidence),
            AccountGuardOutcome::ReverifyRequired => Err(failure(
                "swallowtail.codex.preflight.reverify_required",
                "Codex account changed during native discovery and requires re-verification",
            )),
            AccountGuardOutcome::Invalidated(refusal) => {
                Err(failure(refusal.diagnostic_code(), refusal.summary()))
            }
        }
    }
}

fn unattached() -> RuntimeFailure {
    failure(
        "swallowtail.codex.workspace_discovery.unattached",
        "Codex native discovery requires an attached signed-in trusted project",
    )
}
