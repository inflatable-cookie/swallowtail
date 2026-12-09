use super::{FramingError, RecordLimit, SseFramer};

fn push(framer: &mut SseFramer, mut input: &[u8]) -> Result<Vec<Vec<u8>>, FramingError> {
    let mut records = Vec::new();
    while let Some(record) = framer.next_record(&mut input)? {
        records.push(record);
    }
    assert!(input.is_empty());
    Ok(records)
}

#[test]
fn normalizes_lf_and_crlf_at_every_chunk_split() {
    for delimiter in [b"\n\n".as_slice(), b"\r\n\n", b"\n\r\n", b"\r\n\r\n"] {
        let body = b": comment\r\ndata: first\r\r\ndata: second";
        let normalized = b": comment\ndata: first\r\ndata: second";
        let input = [body.as_slice(), delimiter, b"data: third", delimiter].concat();
        for split in 0..=input.len() {
            let mut framer = SseFramer::new(RecordLimit::Body(body.len()));
            let mut records = push(&mut framer, &input[..split]).unwrap();
            records.extend(push(&mut framer, &input[split..]).unwrap());
            assert_eq!(
                records,
                [normalized.as_slice(), b"data: third"],
                "split at {split}"
            );
            framer.finish().unwrap();
        }
    }
}

#[test]
fn bounds_each_record_in_a_large_chunk() {
    let mut framer = SseFramer::new(RecordLimit::Body(10));
    let batch = b"data: one\n\r\ndata: two\r\n\ndata: thre\r\n\r\n".repeat(20);
    let records = push(&mut framer, &batch).unwrap();
    assert_eq!(records.len(), 60);
    for group in records.as_chunks::<3>().0 {
        assert_eq!(
            group.as_slice(),
            [b"data: one".as_slice(), b"data: two", b"data: thre"]
        );
    }
    framer.finish().unwrap();
}

#[test]
fn distinguishes_oversized_records_from_oversized_partial_input() {
    let mut framer = SseFramer::new(RecordLimit::Body(8));
    assert_eq!(
        push(&mut framer, b"123456789\n\n"),
        Err(FramingError::RecordLimitExceeded)
    );
    assert_eq!(
        push(&mut framer, b"123456789"),
        Err(FramingError::BufferLimitExceeded)
    );
    framer
        .finish()
        .expect("rejects excess input without retaining it");

    let mut framer = SseFramer::new(RecordLimit::Body(8));
    assert!(push(&mut framer, b"12345678\r\n\r").unwrap().is_empty());
    assert_eq!(push(&mut framer, b"\n").unwrap(), [b"12345678".as_slice()]);
    framer.finish().unwrap();
}

#[test]
fn wire_limit_counts_raw_delimiters_and_line_endings() {
    let mut framer = SseFramer::new(RecordLimit::Wire(8));
    let records = push(&mut framer, &b"a\r\nb\r\n\r\n".repeat(2)).unwrap();
    assert_eq!(records, [b"a\nb".as_slice(), b"a\nb"]);
    assert!(push(&mut framer, b"aa\r\nb\r\n").unwrap().is_empty());
    assert_eq!(
        push(&mut framer, b"\r\n"),
        Err(FramingError::RecordLimitExceeded)
    );
}

#[test]
fn finish_accepts_whitespace_and_reports_a_partial_record() {
    let mut framer = SseFramer::new(RecordLimit::Body(16));
    assert!(push(&mut framer, b"\t \r\n").unwrap().is_empty());
    framer.finish().unwrap();

    let mut framer = SseFramer::new(RecordLimit::Body(16));
    assert!(push(&mut framer, b"data: partial\n").unwrap().is_empty());
    assert_eq!(framer.finish(), Err(FramingError::IncompleteRecord));
}
