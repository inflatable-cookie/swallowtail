use crate::{CodecLimits, ProtocolError, ProtocolErrorKind};
use swallowtail_protocol_sse::{FramingError, RecordLimit, SseFramer};

/// One decoded server-sent event from a compatible chat stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SseRecord {
    /// Bounded bytes from one or more `data` lines.
    Data(Vec<u8>),
    /// The exact `[DONE]` stream sentinel.
    Done,
}

/// Incremental, bounded decoder for compatible chat SSE records.
pub struct SseDecoder {
    framer: SseFramer,
}

impl SseDecoder {
    /// Creates an empty decoder with explicit limits.
    #[must_use]
    pub fn new(limits: CodecLimits) -> Self {
        Self {
            framer: SseFramer::new(RecordLimit::Body(limits.maximum_wire_bytes())),
        }
    }

    /// Adds bytes and returns every complete record now available.
    pub fn push(&mut self, input: &[u8]) -> Result<Vec<SseRecord>, ProtocolError> {
        let mut records = Vec::new();
        let mut remaining = input;
        while let Some(frame) = self
            .framer
            .next_record(&mut remaining)
            .map_err(framing_error)?
        {
            if let Some(record) = decode_frame(&frame)? {
                records.push(record);
            }
        }
        Ok(records)
    }

    /// Verifies that the input ended outside a partial SSE record.
    pub fn finish(self) -> Result<(), ProtocolError> {
        self.framer.finish().map_err(framing_error)
    }
}

impl Default for SseDecoder {
    fn default() -> Self {
        Self::new(CodecLimits::default())
    }
}

fn framing_error(error: FramingError) -> ProtocolError {
    ProtocolError::new(match error {
        FramingError::RecordLimitExceeded => ProtocolErrorKind::WireLimitExceeded,
        FramingError::BufferLimitExceeded => ProtocolErrorKind::BufferLimitExceeded,
        FramingError::IncompleteRecord => ProtocolErrorKind::IncompleteRecord,
    })
}

fn decode_frame(frame: &[u8]) -> Result<Option<SseRecord>, ProtocolError> {
    let text = std::str::from_utf8(frame)
        .map_err(|_| ProtocolError::new(ProtocolErrorKind::InvalidUtf8))?;
    let mut data = Vec::new();
    let mut observed_data = false;
    for line in text.split_terminator('\n') {
        if line.starts_with(':') {
            continue;
        }
        let Some(value) = line.strip_prefix("data:") else {
            return Err(ProtocolError::new(ProtocolErrorKind::UnsupportedSseField));
        };
        if observed_data {
            data.push(b'\n');
        }
        observed_data = true;
        let value = value.strip_prefix(' ').unwrap_or(value);
        data.extend_from_slice(value.as_bytes());
    }
    if !observed_data {
        return Ok(None);
    }
    if data.is_empty() {
        return Err(ProtocolError::new(ProtocolErrorKind::InvalidStructure));
    }
    if data == b"[DONE]" {
        Ok(Some(SseRecord::Done))
    } else {
        Ok(Some(SseRecord::Data(data)))
    }
}
