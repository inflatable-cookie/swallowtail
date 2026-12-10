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

    /// Adds a chunk and returns its complete records as a batch on success.
    ///
    /// Use [`Self::decode_chunk`] to retain records decoded before a failure.
    ///
    /// # Errors
    ///
    /// Returns the first framing or chat SSE decoding error in the chunk.
    /// The batch API distinguishes overflow while buffering an incomplete
    /// record from overflow on a complete record.
    pub fn push(&mut self, input: &[u8]) -> Result<Vec<SseRecord>, ProtocolError> {
        let mut records = Vec::new();
        let mut remaining = input;
        while let Some(record) = self.next_record(&mut remaining)? {
            records.push(record);
        }
        Ok(records)
    }

    /// Decodes a chunk in wire order, yielding any valid prefix before a terminal error.
    ///
    /// Drain the iterator before passing another chunk, and discard the decoder
    /// after an error. An oversized record yields
    /// [`ProtocolErrorKind::WireLimitExceeded`] regardless of chunking.
    pub fn decode_chunk<'a>(
        &'a mut self,
        mut input: &'a [u8],
    ) -> impl Iterator<Item = Result<SseRecord, ProtocolError>> + 'a {
        std::iter::from_fn(move || match self.next_record(&mut input) {
            Ok(record) => record.map(Ok),
            Err(error) => {
                input = &[];
                let error = if error.kind() == ProtocolErrorKind::BufferLimitExceeded {
                    ProtocolError::new(ProtocolErrorKind::WireLimitExceeded)
                } else {
                    error
                };
                Some(Err(error))
            }
        })
    }

    fn next_record(&mut self, input: &mut &[u8]) -> Result<Option<SseRecord>, ProtocolError> {
        while let Some(frame) = self.framer.next_record(input).map_err(framing_error)? {
            if let Some(record) = decode_frame(&frame)? {
                return Ok(Some(record));
            }
        }
        Ok(None)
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
