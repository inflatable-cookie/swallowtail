use super::*;
use serde_json::{Value, json};

#[test]
fn decoder_handles_fragmentation_comments_multiline_data_and_done() {
    let mut decoder = SseDecoder::default();
    assert!(
        decoder
            .push(b": keepalive\n\nda")
            .expect("prefix decodes")
            .is_empty()
    );
    let records = decoder
        .push(b"ta: {\"choices\":\ndata: []}\r\n\r\ndata: [DONE]\n\n")
        .expect("records decode");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0], SseRecord::Data(b"{\"choices\":\n[]}".to_vec()));
    assert_eq!(records[1], SseRecord::Done);
    decoder.finish().expect("stream finishes");
}

#[test]
fn decoder_rejects_unsupported_fields_disconnect_and_limits() {
    let mut decoder = SseDecoder::default();
    assert_eq!(
        decoder
            .push(b"event: message\n\n")
            .expect_err("field fails")
            .kind(),
        ProtocolErrorKind::UnsupportedSseField
    );

    let mut decoder = SseDecoder::default();
    decoder
        .push(b"data: {\"choices\":")
        .expect("partial accepted");
    assert_eq!(
        decoder.finish().expect_err("disconnect fails").kind(),
        ProtocolErrorKind::IncompleteRecord
    );

    let limits = CodecLimits::new(8, 4, 1, 1, 8);
    assert_eq!(
        SseDecoder::new(limits)
            .push(b"123456789")
            .expect_err("bound fails")
            .kind(),
        ProtocolErrorKind::BufferLimitExceeded
    );
    assert_eq!(
        SseDecoder::new(limits)
            .push(b"123456789\n\n")
            .expect_err("complete oversized record fails")
            .kind(),
        ProtocolErrorKind::WireLimitExceeded
    );
}

#[test]
fn request_encoding_is_explicit_and_extension_names_do_not_collide() {
    let mut request = ChatRequest::new(
        "fixture-model",
        vec![ChatMessage::new("user", "hello")],
        true,
        true,
    );
    request
        .insert_extension("max_completion_tokens", json!(32))
        .expect("extension accepted");
    assert_eq!(
        request
            .insert_extension("model", json!("fallback"))
            .expect_err("known field rejected")
            .kind(),
        ProtocolErrorKind::InvalidStructure
    );
    let value: Value = serde_json::from_slice(
        &encode_request(&request, CodecLimits::default()).expect("request encodes"),
    )
    .expect("encoded request parses");
    assert_eq!(value["model"], "fixture-model");
    assert_eq!(value["stream"], true);
    assert_eq!(value["stream_options"]["include_usage"], true);
    assert_eq!(value["max_completion_tokens"], 32);
}

#[test]
fn structural_messages_preserve_null_content_and_bounded_extensions() {
    let mut assistant = ChatMessage::without_content("assistant");
    assistant
        .insert_extension("tool_calls", json!([{"id":"call-1"}]))
        .unwrap();
    let request = ChatRequest::new("fixture", vec![assistant], false, false);
    let encoded = encode_request(&request, CodecLimits::default()).unwrap();
    let value: Value = serde_json::from_slice(&encoded).unwrap();

    assert!(value["messages"][0]["content"].is_null());
    assert_eq!(value["messages"][0]["tool_calls"][0]["id"], "call-1");
}

#[test]
fn structural_unknowns_are_returned_and_error_messages_are_redacted_in_debug() {
    let payload = decode_payload(
        br#"{"id":"one","model":"fixture","choices":[{"index":0,"delta":{"reasoning_content":"private"},"finish_reason":null}],"future":"bounded"}"#,
        CodecLimits::default(),
    )
    .expect("chunk decodes");
    let Payload::Chunk(chunk) = payload else {
        panic!("expected chunk")
    };
    assert_eq!(chunk.unknown_fields[0].name(), "future");
    assert_eq!(
        chunk.choices[0].delta.unknown_fields[0].name(),
        "reasoning_content"
    );

    let Payload::Error(error) = decode_payload(
        br#"{"error":{"type":"server_error","message":"private payload","code":500}}"#,
        CodecLimits::default(),
    )
    .expect("error decodes") else {
        panic!("expected error")
    };
    assert!(!format!("{:?}", error.error).contains("private payload"));
}

#[test]
fn request_encoding_counts_only_emitted_fields_against_maximum() {
    let message = ChatMessage::new("user", "hello");
    let without_usage = ChatRequest::new("fixture-model", vec![message.clone()], false, false);
    let exact_three = CodecLimits::new(4096, 3, 1, 1, 64);
    let encoded = encode_request(&without_usage, exact_three)
        .expect("three emitted fields fit within maximum_fields=3");
    let value: Value = serde_json::from_slice(&encoded).expect("encoded request parses");
    assert_eq!(value.as_object().map(serde_json::Map::len), Some(3));

    let mut with_extension = ChatRequest::new("fixture-model", vec![message.clone()], false, false);
    with_extension
        .insert_extension("max_completion_tokens", json!(32))
        .expect("extension accepted");
    let exact_four = CodecLimits::new(4096, 4, 1, 1, 64);
    let encoded = encode_request(&with_extension, exact_four)
        .expect("three base fields plus one extension fit within maximum_fields=4");
    let value: Value = serde_json::from_slice(&encoded).expect("encoded request parses");
    assert_eq!(value.as_object().map(serde_json::Map::len), Some(4));

    let with_usage = ChatRequest::new("fixture-model", vec![message], true, true);
    assert_eq!(
        encode_request(&with_usage, exact_three)
            .expect_err("four emitted fields exceed maximum_fields=3")
            .kind(),
        ProtocolErrorKind::FieldLimitExceeded
    );
}

#[test]
fn sse_decoder_strips_at_most_one_leading_space_before_done_check() {
    let mut decoder = SseDecoder::default();
    let records = decoder
        .push(b"data:  [DONE]\n\ndata:\t[DONE]\n\ndata:  {\"choices\":[]}\n\ndata:[DONE]\n\n")
        .expect("frames decode");
    assert_eq!(
        records,
        vec![
            SseRecord::Data(b" [DONE]".to_vec()),
            SseRecord::Data(b"\t[DONE]".to_vec()),
            SseRecord::Data(b" {\"choices\":[]}".to_vec()),
            SseRecord::Done,
        ]
    );
    decoder.finish().expect("stream finishes");

    let mut space_only = SseDecoder::default();
    assert_eq!(
        space_only
            .push(b"data: \n\n")
            .expect_err("single space normalizes to empty data")
            .kind(),
        ProtocolErrorKind::InvalidStructure
    );
}
