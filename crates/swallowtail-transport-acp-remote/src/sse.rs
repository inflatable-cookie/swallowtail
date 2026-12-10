use crate::error::{RemoteAcpError, capacity_error, protocol_error};
use swallowtail_protocol_sse::{RecordLimit, SseFramer};

pub(crate) struct SseDecoder {
    maximum_event_bytes: usize,
    framer: SseFramer,
}

impl SseDecoder {
    pub(crate) fn new(maximum_event_bytes: usize) -> Self {
        Self {
            maximum_event_bytes,
            framer: SseFramer::new(RecordLimit::Wire(maximum_event_bytes.saturating_mul(2))),
        }
    }

    pub(crate) fn next_message(
        &mut self,
        bytes: &mut &[u8],
    ) -> Result<Option<String>, RemoteAcpError> {
        while let Some(record) = self
            .framer
            .next_record(bytes)
            .map_err(|_| capacity_error())?
        {
            if let Some(data) = decode_data(&record, self.maximum_event_bytes)? {
                return Ok(Some(data));
            }
        }
        Ok(None)
    }
}

fn decode_data(
    record: &[u8],
    maximum_event_bytes: usize,
) -> Result<Option<String>, RemoteAcpError> {
    let mut data = String::new();
    for line in record.split(|&byte| byte == b'\n') {
        let Some(value) = line.strip_prefix(b"data:") else {
            continue;
        };
        let value = value.strip_prefix(b" ").unwrap_or(value);
        let value = std::str::from_utf8(value).map_err(|_| protocol_error())?;
        // ACP counts one joining newline per data line, including the last.
        if data.len().saturating_add(value.len()).saturating_add(1) > maximum_event_bytes {
            return Err(capacity_error());
        }
        data.push_str(value);
        data.push('\n');
    }
    if data.pop().is_some() {
        Ok(Some(data))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::SseDecoder;
    use crate::RemoteAcpErrorKind;

    #[test]
    fn sse_keeps_the_decoded_data_limit_and_error_mapping() {
        let mut decoder = SseDecoder::new(12);
        let records = b"data: 12345678901\n\n".repeat(3);
        let mut bytes = records.as_slice();
        for _ in 0..3 {
            assert_eq!(
                decoder.next_message(&mut bytes).unwrap().as_deref(),
                Some("12345678901")
            );
        }
        assert_eq!(decoder.next_message(&mut bytes).unwrap(), None);
        for mut input in [
            b"data: 123456789012\n\n".as_slice(),
            b": 123456789012345678901234\n\n",
        ] {
            assert_eq!(
                SseDecoder::new(12)
                    .next_message(&mut input)
                    .unwrap_err()
                    .kind(),
                RemoteAcpErrorKind::CapacityExceeded
            );
        }
        assert_eq!(
            decoder
                .next_message(&mut b"data: \xff\n\n".as_slice())
                .unwrap_err()
                .kind(),
            RemoteAcpErrorKind::ProtocolRejected
        );
    }
}
