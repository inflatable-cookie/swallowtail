use std::error::Error;
use std::fmt;

mod wire;

pub(crate) use wire::{
    PiAgentEvent, PiRpcDecoder, PiRpcRecord, PiSessionNotice, PiUiDialog, PiUiDialogMethod,
    PiUiDisplay, PiUiDisplayKind,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Qualified top-level record categories emitted by Pi RPC.
pub enum PiRpcRecordKind {
    /// Correlated RPC response.
    Response,
    /// Agent lifecycle, message, tool, usage, or error event.
    AgentEvent,
    /// Extension UI dialog request.
    ExtensionUiDialog,
    /// Extension UI display update.
    ExtensionUiDisplay,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Safe failure categories from bounded Pi record decoding.
pub enum PiRpcProtocolFailureKind {
    /// The final record was not LF-terminated.
    MissingLfDelimiter,
    /// An LF-delimited record was empty.
    EmptyRecord,
    /// A record was not valid JSON.
    MalformedJson,
    /// A record omitted its required type discriminator.
    MissingType,
    /// A top-level record type was outside the qualified protocol.
    UnknownRecord,
    /// An RPC response did not match the qualified shape.
    InvalidResponse,
    /// An extension UI request did not match the qualified shape.
    InvalidUiRequest,
    /// A single record exceeded the decoder bound.
    RecordTooLarge,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Redacted protocol failure returned by the public corpus decoder.
pub struct PiRpcProtocolFailure {
    kind: PiRpcProtocolFailureKind,
}

impl PiRpcProtocolFailure {
    const fn new(kind: PiRpcProtocolFailureKind) -> Self {
        Self { kind }
    }

    /// Returns the safe protocol failure category.
    #[must_use]
    pub const fn kind(&self) -> PiRpcProtocolFailureKind {
        self.kind
    }
}

impl fmt::Display for PiRpcProtocolFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Pi RPC record did not match the qualified protocol")
    }
}

impl Error for PiRpcProtocolFailure {}

/// Decodes complete LF-delimited stdout records. A partial final record fails.
pub fn decode_records(bytes: &[u8]) -> Result<Vec<PiRpcRecordKind>, PiRpcProtocolFailure> {
    if !bytes.ends_with(b"\n") {
        return Err(PiRpcProtocolFailure::new(
            PiRpcProtocolFailureKind::MissingLfDelimiter,
        ));
    }
    bytes[..bytes.len() - 1]
        .split(|byte| *byte == b'\n')
        .map(decode_record)
        .collect()
}

fn decode_record(bytes: &[u8]) -> Result<PiRpcRecordKind, PiRpcProtocolFailure> {
    wire::decode_record(bytes).map(|record| record.kind())
}

#[cfg(test)]
mod tests {
    use super::{PiRpcProtocolFailureKind, PiRpcRecordKind, decode_records};
    use crate::protocol::wire::{PiAgentEvent, PiRpcRecord, decode_record};

    const FIXTURES: &str = "../tests/fixtures/pi-rpc-0.80.10";

    #[test]
    fn qualified_response_event_and_ui_corpora_decode() {
        let responses = decode_records(include_bytes!(
            "../tests/fixtures/pi-rpc-0.80.10/responses.jsonl"
        ))
        .unwrap();
        let events = decode_records(include_bytes!(
            "../tests/fixtures/pi-rpc-0.80.10/events.jsonl"
        ))
        .unwrap();
        let ui =
            decode_records(include_bytes!("../tests/fixtures/pi-rpc-0.80.10/ui.jsonl")).unwrap();
        let provider_error = decode_records(include_bytes!(
            "../tests/fixtures/pi-rpc-0.80.10/provider-error.jsonl"
        ))
        .unwrap();
        let close = decode_records(include_bytes!(
            "../tests/fixtures/pi-rpc-0.80.10/close.jsonl"
        ))
        .unwrap();

        assert!(
            responses
                .iter()
                .all(|kind| *kind == PiRpcRecordKind::Response)
        );
        assert!(
            events
                .iter()
                .all(|kind| *kind == PiRpcRecordKind::AgentEvent)
        );
        assert!(ui.contains(&PiRpcRecordKind::ExtensionUiDialog));
        assert!(ui.contains(&PiRpcRecordKind::ExtensionUiDisplay));
        assert!(
            provider_error
                .iter()
                .all(|kind| *kind == PiRpcRecordKind::AgentEvent)
        );
        assert_eq!(close, vec![PiRpcRecordKind::AgentEvent]);
    }

    #[test]
    fn safe_unknown_is_preserved_while_malformed_partial_and_invalid_ui_fail_closed() {
        assert_eq!(
            decode_records(include_bytes!(
                "../tests/fixtures/pi-rpc-0.80.10/unknown.jsonl"
            ))
            .expect("bounded unknown event decodes"),
            [PiRpcRecordKind::AgentEvent]
        );
        for (bytes, expected) in [
            (
                include_bytes!("../tests/fixtures/pi-rpc-0.80.10/malformed.jsonl").as_slice(),
                PiRpcProtocolFailureKind::MalformedJson,
            ),
            (
                &include_bytes!("../tests/fixtures/pi-rpc-0.80.10/disconnect.jsonl")
                    [..include_bytes!("../tests/fixtures/pi-rpc-0.80.10/disconnect.jsonl").len()
                        - 1],
                PiRpcProtocolFailureKind::MissingLfDelimiter,
            ),
            (
                include_bytes!("../tests/fixtures/pi-rpc-0.80.10/invalid-ui.jsonl").as_slice(),
                PiRpcProtocolFailureKind::InvalidUiRequest,
            ),
        ] {
            assert_eq!(decode_records(bytes).unwrap_err().kind(), expected);
        }
    }

    #[test]
    fn malformed_usage_components_fail_closed() {
        for bytes in [
            br#"{"type":"message_end","message":{"role":"assistant","usage":{"input":-1,"output":1,"cacheRead":0,"cacheWrite":0},"stopReason":"stop"}}"#.as_slice(),
            br#"{"type":"message_end","message":{"role":"assistant","usage":{"input":1.5,"output":1,"cacheRead":0,"cacheWrite":0},"stopReason":"stop"}}"#.as_slice(),
            br#"{"type":"message_end","message":{"role":"assistant","usage":{"input":1,"output":1,"cacheRead":0},"stopReason":"stop"}}"#.as_slice(),
        ] {
            let mut record = bytes.to_vec();
            record.push(b'\n');
            assert_eq!(
                decode_records(&record).expect_err("usage rejects").kind(),
                PiRpcProtocolFailureKind::UnknownRecord
            );
        }
    }

    #[test]
    fn settled_event_preserves_optional_abort_state_and_rejects_malformed_values() {
        for (bytes, expected) in [
            (br#"{"type":"agent_settled"}"#.as_slice(), None),
            (
                br#"{"type":"agent_settled","aborted":false}"#.as_slice(),
                Some(false),
            ),
            (
                br#"{"type":"agent_settled","aborted":true}"#.as_slice(),
                Some(true),
            ),
        ] {
            let PiRpcRecord::AgentEvent(PiAgentEvent::Settled { aborted }) =
                decode_record(bytes).expect("settled event decodes")
            else {
                panic!("record is a settled event");
            };
            assert_eq!(aborted, expected);
        }
        let Err(error) = decode_record(br#"{"type":"agent_settled","aborted":"true"}"#) else {
            panic!("malformed aborted value fails closed");
        };
        assert_eq!(error.kind(), PiRpcProtocolFailureKind::UnknownRecord);
    }

    #[test]
    fn cache_warm_entry_appended_classifies_as_session_notice_and_malformed_fails_closed() {
        use crate::protocol::wire::PiSessionNotice;

        for bytes in [
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":10,"output":1,"cacheRead":500,"cacheWrite":0,"totalTokens":511,"cost":{"input":0.0001,"output":0.00002,"cacheRead":0.0005,"cacheWrite":0.0,"total":0.00062}}}}"#.as_slice(),
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u2","parentId":null,"timestamp":"2026-12-03T12:00:01.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":0,"output":1,"cacheRead":500,"cacheWrite":0,"totalTokens":501,"cost":{"input":0.0,"output":0.00002,"cacheRead":0.0005,"cacheWrite":0.0,"total":0.00052}},"note":"extension override"}}"#.as_slice(),
        ] {
            let record = decode_record(bytes).expect("valid cache_warm entry decodes");
            assert!(matches!(
                record,
                PiRpcRecord::SessionNotice(PiSessionNotice::CacheWarm)
            ));
            assert_eq!(record.kind(), PiRpcRecordKind::AgentEvent);
        }

        // Non-cache-warm entry_appended remains a turn-scoped bounded unknown.
        let other = decode_record(
            br#"{"type":"entry_appended","entry":{"type":"message","id":"m1","parentId":null,"timestamp":"2026-12-03T12:00:00.000Z"}}"#,
        )
        .expect("non-cache-warm entry stays bounded unknown");
        assert!(matches!(
            other,
            PiRpcRecord::AgentEvent(PiAgentEvent::Unknown(ref kind)) if kind == "entry_appended"
        ));

        // Malformed cache_warm or missing required SessionEntryBase/Usage fields fail closed.
        for bad in [
            br#"{"type":"entry_appended"}"#.as_slice(),
            br#"{"type":"entry_appended","entry":"not-an-object"}"#.as_slice(),
            // Missing required parentId key.
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,"cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}}}}"#.as_slice(),
            // Missing required totalTokens.
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}}}}"#.as_slice(),
            // Missing required cost object.
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2}}}"#.as_slice(),
            // Negative cost field.
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,"cost":{"input":-0.01,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}}}}"#.as_slice(),
            // Missing cost.total.
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,"cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0}}}}"#.as_slice(),
            // Non-numeric cost field.
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,"cost":{"input":"0","output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}}}}"#.as_slice(),
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":-1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":0,"cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}}}}"#.as_slice(),
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"","parentId":"p1","timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,"cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}}}}"#.as_slice(),
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":123,"timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,"cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}}}}"#.as_slice(),
            br#"{"type":"entry_appended","entry":{"type":"usage","id":"u1","parentId":null,"timestamp":"2026-12-03T12:00:00.000Z","kind":"cache_warm","provider":"fixture-provider","model":"fixture-model","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2,"cost":{"input":0.0,"output":0.0,"cacheRead":0.0,"cacheWrite":0.0,"total":0.0}},"note":42}}"#.as_slice(),
        ] {
            let Err(err) = decode_record(bad) else {
                panic!("malformed entry_appended fails closed");
            };
            assert_eq!(err.kind(), PiRpcProtocolFailureKind::UnknownRecord);
        }
    }

    #[test]
    fn metadata_and_outbound_commands_are_valid_json_without_private_values() {
        let protocol: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/pi-rpc-0.80.10/protocol.json"
        ))
        .unwrap();
        assert_eq!(protocol["package_version"], "0.80.10");
        assert_eq!(protocol["compatibility_claim"], "exact_qualification_point");
        assert!(
            protocol["argv"]
                .as_array()
                .unwrap()
                .contains(&"--offline".into())
        );

        for line in include_str!("../tests/fixtures/pi-rpc-0.80.10/commands.jsonl").lines() {
            serde_json::from_str::<serde_json::Value>(line).unwrap();
        }
        assert!(!include_str!("../tests/fixtures/pi-rpc-0.80.10/README.md").contains("private"));
        assert!(FIXTURES.ends_with("pi-rpc-0.80.10"));
    }
}
