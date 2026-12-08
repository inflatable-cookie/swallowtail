use super::PromptBudget;
use crate::failure::failure;
use serde::Deserialize;
use serde_json::Value;
use swallowtail_runtime::{ProviderManagedRecoveryObservation, RuntimeFailure};

#[derive(Default)]
pub(crate) struct RetryEvidence {
    delivered: bool,
    step: Option<String>,
    sequence: u64,
    native_attempt: u32,
    next_at: u64,
}

#[derive(Deserialize)]
struct Record<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    created: Option<u64>,
    data: Value,
    durable: Option<Sequence<'a>>,
}

#[derive(Deserialize)]
struct Sequence<'a> {
    #[serde(rename = "aggregateID")]
    aggregate: &'a str,
    seq: u64,
    version: u64,
}

impl RetryEvidence {
    pub(crate) fn observe(
        &mut self,
        bytes: &[u8],
        session: &str,
        inbox: &str,
        budget: &PromptBudget,
    ) -> Result<Option<ProviderManagedRecoveryObservation>, RuntimeFailure> {
        let event: Record<'_> = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if !matches!(
            event.kind,
            "session.inbox.delivered" | "session.step.started" | "session.retry.scheduled"
        ) {
            return Ok(None);
        }
        let data = event.data;
        if data.get("sessionID").and_then(Value::as_str) != Some(session) {
            return Err(invalid());
        }
        let durable = event.durable.ok_or_else(invalid)?;
        if durable.aggregate != session || durable.version != 1 || durable.seq <= self.sequence {
            return Err(invalid());
        }
        self.sequence = durable.seq;
        if event.kind == "session.inbox.delivered" {
            if self.delivered || data.get("inboxID").and_then(Value::as_str) != Some(inbox) {
                return Err(invalid());
            }
            self.delivered = true;
            return Ok(None);
        }
        if !self.delivered {
            return Err(invalid());
        }
        let step = data
            .get("assistantMessageID")
            .and_then(Value::as_str)
            .filter(|id| id.starts_with("msg") && id.len() <= 256)
            .ok_or_else(invalid)?;
        if event.kind == "session.step.started" {
            if self.step.as_deref() != Some(step) {
                self.native_attempt = 1;
                self.step = Some(step.to_owned());
            }
            return Ok(None);
        }
        let native_attempt = data
            .get("attempt")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(invalid)?;
        let next_at = data.get("at").and_then(Value::as_u64).ok_or_else(invalid)?;
        let status = data
            .pointer("/error/status")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(invalid)?;
        if self.step.as_deref() != Some(step)
            || self.native_attempt.checked_add(1) != Some(native_attempt)
            || event.created.is_none_or(|created| next_at < created)
            || next_at <= self.next_at
            || next_at > (1_u64 << 53) - 1
            || !matches!(
                data.pointer("/error/type").and_then(Value::as_str),
                Some("provider.internal" | "provider.rate-limit" | "provider.request")
            )
            || data
                .pointer("/error/message")
                .and_then(Value::as_str)
                .is_none()
        {
            return Err(invalid());
        }
        let after_request = budget.confirm_retry(status).ok_or_else(invalid)?;
        if native_attempt > after_request.saturating_add(1) || after_request > budget.maximum() {
            return Err(invalid());
        }
        self.native_attempt = native_attempt;
        self.next_at = next_at;
        Ok(Some(ProviderManagedRecoveryObservation::RetryScheduled {
            after_request,
            maximum_requests: budget.maximum(),
            next_retry_at_unix_ms: next_at,
            provider_sequence: durable.seq,
        }))
    }
}

fn invalid() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.managed.retry_evidence_invalid",
        "OpenCode retry evidence did not match the active prompt and gateway",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managed::budget::tests::Clock;
    use serde_json::json;
    use std::num::NonZeroU32;
    use std::sync::Arc;

    const SESSION: &str = "ses_fixture";
    const INBOX: &str = "msg_prompt";
    const STEP: &str = "msg_assistant";

    fn wire(kind: &str, sequence: u64, mut data: Value) -> Vec<u8> {
        data["sessionID"] = json!(SESSION);
        serde_json::to_vec(&json!({
            "type": kind,
            "created": 1234,
            "data": data,
            "durable": {"aggregateID": SESSION, "version": 1, "seq": sequence},
        }))
        .unwrap()
    }

    fn retry() -> Value {
        json!({
            "assistantMessageID": STEP,
            "attempt": 2,
            "at": 2000,
            "error": {
                "type": "provider.internal",
                "status": 500,
                "message": "untrusted private failure",
                "response": {"body": "untrusted private body"},
            },
        })
    }

    fn start() -> (RetryEvidence, PromptBudget) {
        let mut evidence = RetryEvidence::default();
        let budget = PromptBudget::new(
            NonZeroU32::new(3).unwrap(),
            None,
            Arc::new(Clock::default()),
        );
        let response = budget.admit().unwrap();
        response.failed(500);
        drop(response);
        evidence
            .observe(
                &wire("session.inbox.delivered", 4, json!({"inboxID": INBOX})),
                SESSION,
                INBOX,
                &budget,
            )
            .unwrap();
        evidence
            .observe(
                &wire(
                    "session.step.started",
                    5,
                    json!({"assistantMessageID": STEP}),
                ),
                SESSION,
                INBOX,
                &budget,
            )
            .unwrap();
        (evidence, budget)
    }

    #[test]
    fn observe_proves_gateway_ordinal_and_projects_only_safe_times_and_counts() {
        let (mut evidence, budget) = start();
        let frame = wire("session.retry.scheduled", 6, retry());
        assert_eq!(
            evidence.observe(&frame, SESSION, INBOX, &budget).unwrap(),
            Some(ProviderManagedRecoveryObservation::RetryScheduled {
                after_request: 1,
                maximum_requests: 3,
                next_retry_at_unix_ms: 2000,
                provider_sequence: 6,
            })
        );
        assert!(evidence.observe(&frame, SESSION, INBOX, &budget).is_err());
    }

    #[test]
    fn malformed_foreign_decreasing_and_contradictory_records_fail_closed() {
        for (key, value) in [
            ("assistantMessageID", json!("msg_foreign")),
            ("attempt", json!(0)),
            ("attempt", json!(100)),
            ("at", json!(1233)),
            ("at", Value::Null),
            (
                "error",
                json!({"type":"provider.internal","status":429,"message":"wrong status"}),
            ),
        ] {
            let (mut evidence, budget) = start();
            let mut data = retry();
            data[key] = value;
            let rejected = evidence
                .observe(
                    &wire("session.retry.scheduled", 6, data),
                    SESSION,
                    INBOX,
                    &budget,
                )
                .unwrap_err();
            assert_eq!(
                rejected.diagnostic().code(),
                "swallowtail.opencode.managed.retry_evidence_invalid"
            );
            assert!(budget.admit().is_err());
        }
        let (mut evidence, budget) = start();
        assert!(
            evidence
                .observe(
                    &wire("session.retry.scheduled", 4, retry()),
                    SESSION,
                    INBOX,
                    &budget
                )
                .is_err()
        );
        assert!(
            evidence
                .observe(
                    &wire("session.retry.scheduled", 6, retry()),
                    "ses_foreign",
                    INBOX,
                    &budget
                )
                .is_err()
        );
        assert!(
            RetryEvidence::default()
                .observe(
                    &wire(
                        "session.inbox.delivered",
                        6,
                        json!({"inboxID":"msg_foreign"})
                    ),
                    SESSION,
                    INBOX,
                    &budget
                )
                .is_err()
        );
    }
}
