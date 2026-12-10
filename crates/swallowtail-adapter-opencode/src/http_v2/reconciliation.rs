use super::sessions::{SessionOutcome, session_path};
use super::{Attachment, Data, Read, ReadControl, binding_mismatch, get};
use crate::failure::failure;
use serde::Deserialize;
use swallowtail_core::SessionRef;
use swallowtail_runtime::{
    HostServices, InterruptedTurnState, ProviderSessionReconciliationObservation,
    ProviderSessionReconciliationOutcome, ProviderSessionReconciliationPlan,
    ProviderSessionReconciliationRequest, RuntimeFailure, ScopeId,
    bound_provider_session_replay_tail, validate_provider_session_reconciliation_execution,
};

impl Attachment {
    pub(crate) async fn reconcile_session(
        &self,
        plan: &ProviderSessionReconciliationPlan,
        request: &ProviderSessionReconciliationRequest,
        services: &HostServices,
    ) -> Result<ProviderSessionReconciliationOutcome, RuntimeFailure> {
        validate_provider_session_reconciliation_execution(plan, request, services)?;
        let agreement = plan.agreement();
        let resource = agreement
            .binding()
            .working_resource()
            .ok_or_else(binding_mismatch)?;
        let scope = ScopeId::new(format!(
            "opencode-v2.reconciliation.{}",
            request.request_id().as_str()
        ))
        .map_err(|_| binding_mismatch())?;
        let (observation, cleanup) = self
            .read(
                plan.preflight(),
                resource,
                scope,
                services,
                ReadControl {
                    cancellation: Some(request.cancellation()),
                    deadline: agreement.deadline(),
                },
                async |read| read.observe_reconciliation(agreement).await,
            )
            .await?;
        ProviderSessionReconciliationOutcome::new(plan, request, observation, cleanup)
    }
}

pub(crate) async fn observe_owned_reconciliation(
    plan: &ProviderSessionReconciliationPlan,
    endpoint: &crate::managed::ControlEndpoint,
    directory: &str,
    scope: ScopeId,
    services: &HostServices,
    control: ReadControl<'_>,
) -> Result<ProviderSessionReconciliationObservation, RuntimeFailure> {
    let (version, _) = crate::selection::qualified_plan_binding(plan.preflight())?;
    let read = Read {
        endpoint: &endpoint.url,
        auth: endpoint.auth.as_ref(),
        directory: Some(directory),
        scope,
        services,
        control,
    };
    read.verify_version(version).await?;
    read.observe_reconciliation(plan.agreement()).await
}

impl Read<'_> {
    async fn observe_reconciliation(
        &self,
        agreement: &swallowtail_runtime::ProviderSessionReconciliationAgreement,
    ) -> Result<ProviderSessionReconciliationObservation, RuntimeFailure> {
        let session_ref = agreement.binding().provider_session_ref();
        let expected_turn = agreement.provider_turn_ref();
        let before = self.session(session_ref).await?;
        let active = self.active().await?;
        let inbox = self.inbox(session_ref).await?;
        let is_active = active.contains_key(session_ref.as_provider_value());
        let waiting_for_input = if is_active {
            !self.pending_permissions(session_ref).await?.is_empty()
                || !self.pending_forms(session_ref).await?.is_empty()
        } else {
            false
        };
        let (replay, summary) = self.replay_with_summary(session_ref).await?;
        let after = self.session(session_ref).await?;
        if after.id != before.id
            || after.location != before.location
            || after.time != before.time
            || after.outcome != before.outcome
        {
            return Err(failure(
                "swallowtail.opencode.v2.reconciliation_snapshot_changed",
                "OpenCode v2 session state changed during read-only reconciliation",
            ));
        }

        let state = if is_active {
            if expected_turn.is_some_and(|turn| {
                summary.latest_user_message_id.as_deref() != Some(turn.as_provider_value())
                    || summary.ends_with_idle
            }) {
                // Session activity alone does not identify the turn in flight.
                InterruptedTurnState::Unknown
            } else if waiting_for_input {
                InterruptedTurnState::WaitingForProviderInput
            } else {
                InterruptedTurnState::Active
            }
        } else if before
            .time
            .busy
            .is_some_and(|busy| before.time.idle.is_none_or(|idle| busy > idle))
        {
            // Session was marked busy without a subsequent idle timestamp, yet is
            // absent from the serving process's active map (restart ambiguity).
            InterruptedTurnState::Unknown
        } else if !inbox.is_empty() {
            if expected_turn
                .is_some_and(|turn| inbox.iter().any(|item| item.id == turn.as_provider_value()))
            {
                InterruptedTurnState::InactiveUnresolved
            } else {
                InterruptedTurnState::Unknown
            }
        } else {
            match expected_turn {
                None => {
                    if before.time.idle.is_some() || before.time.busy.is_none() {
                        InterruptedTurnState::InactiveUnresolved
                    } else {
                        InterruptedTurnState::Unknown
                    }
                }
                Some(turn) => {
                    if summary.latest_user_message_id.as_deref() == Some(turn.as_provider_value())
                        && summary.trailing_idle_outcome.is_some()
                        && summary.trailing_idle_outcome == before.outcome
                    {
                        match before.outcome {
                            Some(SessionOutcome::Succeeded) => InterruptedTurnState::Completed,
                            Some(SessionOutcome::Failed) => InterruptedTurnState::Failed,
                            Some(SessionOutcome::Interrupted) => InterruptedTurnState::Cancelled,
                            None => InterruptedTurnState::Unknown,
                        }
                    } else {
                        InterruptedTurnState::Unknown
                    }
                }
            }
        };
        let (bounded_replay, replay_complete) =
            bound_provider_session_replay_tail(replay, agreement.bounds());
        Ok(match expected_turn {
            Some(turn_ref) => ProviderSessionReconciliationObservation::exact_turn(
                state,
                turn_ref.clone(),
                bounded_replay,
                replay_complete,
            ),
            None => ProviderSessionReconciliationObservation::session_scoped(
                state,
                bounded_replay,
                replay_complete,
            ),
        })
    }
}

#[derive(Deserialize)]
struct InboxEntry {
    id: String,
}

#[derive(Deserialize)]
struct PendingId {
    #[serde(rename = "id")]
    _id: String,
}

impl Read<'_> {
    async fn inbox(&self, session: &SessionRef) -> Result<Vec<InboxEntry>, RuntimeFailure> {
        let path = format!("{}/inbox", session_path(session)?);
        let (Data { data }, _) = self.get::<Data<Vec<InboxEntry>>>(get(path)).await?;
        Ok(data)
    }

    async fn pending_permissions(
        &self,
        session: &SessionRef,
    ) -> Result<Vec<PendingId>, RuntimeFailure> {
        let path = format!("{}/permission", session_path(session)?);
        let (Data { data }, _) = self.get::<Data<Vec<PendingId>>>(get(path)).await?;
        Ok(data)
    }

    async fn pending_forms(&self, session: &SessionRef) -> Result<Vec<PendingId>, RuntimeFailure> {
        let path = format!("{}/form", session_path(session)?);
        let (Data { data }, _) = self.get::<Data<Vec<PendingId>>>(get(path)).await?;
        Ok(data)
    }
}
