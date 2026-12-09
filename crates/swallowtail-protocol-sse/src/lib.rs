//! Bounded byte framing for server-sent event streams.

use std::fmt;
use zeroize::{Zeroize, Zeroizing};

/// The raw byte limit applied to each SSE record before line ending normalization.
#[derive(Clone, Copy, Debug)]
pub enum RecordLimit {
    /// Count the record body only.
    Body(usize),
    /// Count the body and its terminating blank-line delimiter.
    Wire(usize),
}

/// The stage at which server-sent event framing failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FramingError {
    /// A complete record exceeded the byte limit.
    RecordLimitExceeded,
    /// Buffered bytes exceeded the limit before a complete delimiter arrived.
    BufferLimitExceeded,
    /// Non-whitespace bytes remained at the end of the stream.
    IncompleteRecord,
}

impl fmt::Display for FramingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::RecordLimitExceeded => "SSE record exceeded the byte limit",
            Self::BufferLimitExceeded => "SSE input buffer exceeded the byte limit",
            Self::IncompleteRecord => "SSE input ended inside a record",
        })
    }
}

impl std::error::Error for FramingError {}

/// An incremental framer that accepts LF, CRLF, and mixed blank-line delimiters.
pub struct SseFramer {
    limit: RecordLimit,
    pending: Zeroizing<Vec<u8>>,
}

impl fmt::Debug for SseFramer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SseFramer")
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl Zeroize for SseFramer {
    fn zeroize(&mut self) {
        self.pending = Zeroizing::new(Vec::new());
    }
}

impl SseFramer {
    /// Starts a stream with the given per-record raw byte limit.
    #[must_use]
    pub fn new(limit: RecordLimit) -> Self {
        Self {
            limit,
            pending: Zeroizing::new(Vec::new()),
        }
    }

    /// Takes one record from the chunk, advancing it past the delimiter.
    ///
    /// The returned body excludes the delimiter and normalizes CRLF to LF.
    /// Call until this returns `None`, which consumes and buffers any trailing
    /// partial record. Empty records are returned so callers can apply their
    /// own field rules.
    ///
    /// # Errors
    ///
    /// Returns a limit error for an oversized record or incomplete prefix.
    pub fn next_record(&mut self, input: &mut &[u8]) -> Result<Option<Vec<u8>>, FramingError> {
        if input.is_empty() {
            return Ok(None);
        }
        let maximum = match self.limit {
            RecordLimit::Body(maximum) | RecordLimit::Wire(maximum) => maximum,
        };
        // Look past the body bound far enough to recognize a split delimiter.
        let pending_len = self.pending.len();
        let lookahead = maximum.saturating_add(4).saturating_sub(pending_len);
        let (piece, rest) = input.split_at(lookahead.min(input.len()));
        let Some((body_len, delimiter_len)) = boundary_across(&self.pending, piece) else {
            let buffered_len = pending_len + piece.len();
            let measured_len = match self.limit {
                RecordLimit::Body(_) => buffered_len - delimiter_prefix_len(&self.pending, piece),
                RecordLimit::Wire(_) => buffered_len,
            };
            if measured_len > maximum {
                return Err(FramingError::BufferLimitExceeded);
            }
            self.pending.extend_from_slice(piece);
            *input = rest;
            return Ok(None);
        };
        let wire_len = body_len + delimiter_len;
        let measured_len = match self.limit {
            RecordLimit::Body(_) => body_len,
            RecordLimit::Wire(_) => wire_len,
        };
        if measured_len > maximum {
            return Err(FramingError::RecordLimitExceeded);
        }
        let mut record = std::mem::take(&mut *self.pending);
        record.truncate(body_len);
        record.extend_from_slice(&piece[..body_len.saturating_sub(pending_len)]);
        *input = &input[wire_len - pending_len..];
        normalize_line_endings(&mut record);
        Ok(Some(record))
    }

    /// Accepts an empty or whitespace-only tail at end of stream.
    ///
    /// # Errors
    ///
    /// Returns [`FramingError::IncompleteRecord`] for any other trailing bytes.
    pub fn finish(&self) -> Result<(), FramingError> {
        if self.pending.iter().all(u8::is_ascii_whitespace) {
            Ok(())
        } else {
            Err(FramingError::IncompleteRecord)
        }
    }
}

fn boundary_across(pending: &[u8], piece: &[u8]) -> Option<(usize, usize)> {
    // Pending has already been searched. Only its final three bytes can take
    // part in a delimiter that starts in pending and ends in this piece.
    let tail = &pending[pending.len().saturating_sub(3)..];
    let head = &piece[..piece.len().min(3)];
    let mut seam = [0; 6];
    seam[..tail.len()].copy_from_slice(tail);
    seam[tail.len()..tail.len() + head.len()].copy_from_slice(head);
    if let Some((start, len)) = boundary(&seam[..tail.len() + head.len()]) {
        return Some((pending.len() - tail.len() + start, len));
    }
    boundary(piece).map(|(start, len)| (pending.len() + start, len))
}

fn boundary(buffer: &[u8]) -> Option<(usize, usize)> {
    buffer.windows(2).enumerate().find_map(|(index, pair)| {
        let end = match pair {
            b"\n\n" => index + 2,
            b"\n\r" if buffer.get(index + 2) == Some(&b'\n') => index + 3,
            _ => return None,
        };
        let start = if index > 0 && buffer[index - 1] == b'\r' {
            index - 1
        } else {
            index
        };
        Some((start, end - start))
    })
}

fn delimiter_prefix_len(pending: &[u8], piece: &[u8]) -> usize {
    let mut tail = piece.iter().rev().chain(pending.iter().rev());
    match (tail.next(), tail.next(), tail.next()) {
        (Some(b'\r'), Some(b'\n'), Some(b'\r')) => 3,
        (Some(b'\r'), Some(b'\n'), _) | (Some(b'\n'), Some(b'\r'), _) => 2,
        (Some(b'\r' | b'\n'), _, _) => 1,
        _ => 0,
    }
}

fn normalize_line_endings(record: &mut Vec<u8>) {
    if !record.contains(&b'\r') {
        return;
    }
    let mut write = 0;
    for read in 0..record.len() {
        let byte = record[read];
        if byte == b'\r' && record.get(read + 1) == Some(&b'\n') {
            continue;
        }
        record[write] = byte;
        write += 1;
    }
    record.truncate(write);
}

#[cfg(test)]
mod tests;
