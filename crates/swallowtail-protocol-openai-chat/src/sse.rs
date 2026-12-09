use crate::{CodecLimits, ProtocolError, ProtocolErrorKind};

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
    limits: CodecLimits,
    pending: Vec<u8>,
}

impl SseDecoder {
    /// Creates an empty decoder with explicit limits.
    #[must_use]
    pub fn new(limits: CodecLimits) -> Self {
        Self {
            limits,
            pending: Vec::new(),
        }
    }

    /// Adds bytes and returns every complete record now available.
    pub fn push(&mut self, input: &[u8]) -> Result<Vec<SseRecord>, ProtocolError> {
        let mut records = Vec::new();
        let mut remaining = input;
        while !remaining.is_empty() {
            // Leave room for a delimiter split across transport chunks.
            let take = self
                .limits
                .maximum_wire_bytes()
                .saturating_add(4)
                .saturating_sub(self.pending.len())
                .max(1)
                .min(remaining.len());
            let (piece, rest) = remaining.split_at(take);
            remaining = rest;
            self.pending.extend_from_slice(piece);
            while let Some((end, separator_length)) = boundary(&self.pending) {
                if end > self.limits.maximum_wire_bytes() {
                    return Err(ProtocolError::new(ProtocolErrorKind::WireLimitExceeded));
                }
                let frame: Vec<_> = self.pending.drain(..end).collect();
                self.pending.drain(..separator_length);
                if let Some(record) = decode_frame(&frame)? {
                    records.push(record);
                }
            }
            let delimiter_prefix = [b"\r\n\r".as_slice(), b"\n\r", b"\r\n", b"\n", b"\r"]
                .into_iter()
                .find(|prefix| self.pending.ends_with(prefix))
                .map_or(0, <[u8]>::len);
            if self.pending.len().saturating_sub(delimiter_prefix)
                > self.limits.maximum_wire_bytes()
            {
                return Err(ProtocolError::new(ProtocolErrorKind::BufferLimitExceeded));
            }
        }
        Ok(records)
    }

    /// Verifies that the input ended outside a partial SSE record.
    pub fn finish(self) -> Result<(), ProtocolError> {
        if self.pending.iter().all(u8::is_ascii_whitespace) {
            Ok(())
        } else {
            Err(ProtocolError::new(ProtocolErrorKind::IncompleteRecord))
        }
    }
}

impl Default for SseDecoder {
    fn default() -> Self {
        Self::new(CodecLimits::default())
    }
}

fn boundary(buffer: &[u8]) -> Option<(usize, usize)> {
    buffer.windows(2).enumerate().find_map(|(index, pair)| {
        if pair == b"\n\n" {
            let start = if index > 0 && buffer[index - 1] == b'\r' {
                index - 1
            } else {
                index
            };
            Some((start, index + 2 - start))
        } else if pair == b"\n\r" && buffer.get(index + 2) == Some(&b'\n') {
            let start = if index > 0 && buffer[index - 1] == b'\r' {
                index - 1
            } else {
                index
            };
            Some((start, index + 3 - start))
        } else {
            None
        }
    })
}

fn decode_frame(frame: &[u8]) -> Result<Option<SseRecord>, ProtocolError> {
    let text = std::str::from_utf8(frame)
        .map_err(|_| ProtocolError::new(ProtocolErrorKind::InvalidUtf8))?;
    let mut data = Vec::new();
    let mut observed_data = false;
    for line in text.lines() {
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
        data.extend_from_slice(value.trim_start().as_bytes());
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
