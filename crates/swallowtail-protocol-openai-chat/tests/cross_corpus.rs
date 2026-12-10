use swallowtail_protocol_openai_chat::{
    CodecLimits, Payload, ProtocolErrorKind, SseDecoder, SseRecord, decode_payload,
};
use swallowtail_testkit::assert_sse_prefix_across_chunks;

const LLAMA_SUCCESS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/llama-cpp-b9910-openai-chat/success.sse"
));
const KIMI_SUCCESS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/kimi-platform-k3-2026-07-21/success.sse"
));

#[test]
fn independent_llama_cpp_and_kimi_corpora_pass_the_same_structural_decoder() {
    let llama = decode_fragmented(LLAMA_SUCCESS);
    let kimi = decode_fragmented(KIMI_SUCCESS);
    assert!(
        llama
            .iter()
            .any(|payload| matches!(payload, Payload::Chunk(_)))
    );
    assert!(
        kimi.iter()
            .any(|payload| matches!(payload, Payload::Chunk(_)))
    );
}

#[test]
fn valid_sse_prefix_and_terminal_error_are_invariant_at_every_chunk_boundary() {
    for (malformed, kind) in [
        (b"data: \xff\n\n".as_slice(), ProtocolErrorKind::InvalidUtf8),
        (b"event: delta\n\n", ProtocolErrorKind::UnsupportedSseField),
        (
            b"01234567890123456\n\n",
            ProtocolErrorKind::WireLimitExceeded,
        ),
    ] {
        let wire = [
            b": keepalive\r\n\r\ndata: first\r\n\ndata: second\n\r\n",
            malformed,
            b"data: ignored\n\n",
        ]
        .concat();
        assert_sse_prefix_across_chunks(
            &wire,
            1..wire.len(),
            &[
                Ok(SseRecord::Data(b"first".to_vec())),
                Ok(SseRecord::Data(b"second".to_vec())),
                Err(kind),
            ],
            |chunks| {
                let mut decoder = SseDecoder::new(CodecLimits::new(16, 4, 1, 1, 8));
                let mut items = Vec::new();
                for chunk in chunks {
                    items.extend(
                        decoder
                            .decode_chunk(chunk)
                            .map(|result| result.map_err(|error| error.kind())),
                    );
                    if matches!(items.last(), Some(Err(_))) {
                        break;
                    }
                }
                items
            },
        );
    }
}

fn decode_fragmented(bytes: &[u8]) -> Vec<Payload> {
    let mut decoder = SseDecoder::default();
    let mut records = Vec::new();
    for fragment in bytes.chunks(7) {
        records.extend(decoder.push(fragment).expect("SSE fragment decodes"));
    }
    decoder.finish().expect("SSE stream completes");
    assert!(matches!(records.last(), Some(SseRecord::Done)));
    records
        .into_iter()
        .filter_map(|record| match record {
            SseRecord::Data(data) => {
                Some(decode_payload(&data, CodecLimits::default()).expect("payload decodes"))
            }
            SseRecord::Done => None,
        })
        .collect()
}
