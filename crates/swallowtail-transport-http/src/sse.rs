use crate::BodyDecoder;
use std::fmt;
use swallowtail_protocol_sse::{FramingError, RecordLimit, SseFramer};
use zeroize::Zeroize;

/// Default bound on one buffered, undecoded event.
pub const DEFAULT_EVENT_LIMIT: usize = 1_048_576;

/// Why an event stream could not be framed or decoded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SseDecodeErrorKind {
    /// One framed event was not valid UTF-8.
    InvalidUtf8,
    /// A configured byte bound was exceeded.
    LimitExceeded,
    /// The stream ended inside a partially received event.
    IncompleteFrame,
}

/// Failure from shared event-stream framing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SseDecodeError {
    kind: SseDecodeErrorKind,
}

impl SseDecodeError {
    /// Creates one classified framing failure.
    #[must_use]
    pub const fn new(kind: SseDecodeErrorKind) -> Self {
        Self { kind }
    }

    /// Returns the failure classification.
    #[must_use]
    pub const fn kind(self) -> SseDecodeErrorKind {
        self.kind
    }
}

impl fmt::Display for SseDecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.kind {
            SseDecodeErrorKind::InvalidUtf8 => "event stream was not valid UTF-8",
            SseDecodeErrorKind::LimitExceeded => "event stream exceeded its byte bound",
            SseDecodeErrorKind::IncompleteFrame => "event stream ended inside an event",
        })
    }
}

impl std::error::Error for SseDecodeError {}

fn framing_error(error: FramingError) -> SseDecodeError {
    SseDecodeError::new(match error {
        FramingError::RecordLimitExceeded | FramingError::BufferLimitExceeded => {
            SseDecodeErrorKind::LimitExceeded
        }
        FramingError::IncompleteRecord => SseDecodeErrorKind::IncompleteFrame,
    })
}

/// One decoded server-sent event with a redacted payload.
#[derive(Clone, Eq, PartialEq)]
pub struct SseFrame {
    name: Option<String>,
    data: Vec<u8>,
}

impl SseFrame {
    /// Returns the event name, when the frame declared one.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Returns the bounded payload bytes.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Splits the frame into its name and payload.
    #[must_use]
    pub fn into_parts(mut self) -> (Option<String>, Vec<u8>) {
        let data = std::mem::take(&mut self.data);
        (self.name.take(), data)
    }
}

impl Drop for SseFrame {
    fn drop(&mut self) {
        self.data.zeroize();
        if let Some(name) = self.name.as_mut() {
            name.zeroize();
        }
    }
}

impl fmt::Debug for SseFrame {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SseFrame")
            .field("name", &self.name)
            .field("data", &"<redacted>")
            .finish()
    }
}

/// Incremental, bounded server-sent event decoder.
///
/// This decoder exposes event names and data for HTTP callers.
#[derive(Debug)]
pub struct SseDecoder {
    framer: SseFramer,
}

impl Drop for SseDecoder {
    fn drop(&mut self) {
        self.framer.zeroize();
    }
}

impl Default for SseDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl SseDecoder {
    /// Creates a decoder bounded by [`DEFAULT_EVENT_LIMIT`] per event.
    #[must_use]
    pub fn new() -> Self {
        Self::with_event_limit(DEFAULT_EVENT_LIMIT)
    }

    /// Creates a decoder with a byte limit per event, including its delimiter.
    #[must_use]
    pub fn with_event_limit(limit: usize) -> Self {
        Self {
            framer: SseFramer::new(RecordLimit::Wire(limit)),
        }
    }

    /// Adds a chunk and returns its complete frames as a batch on success.
    ///
    /// Use [`Self::decode_chunk`] to retain frames decoded before a failure.
    ///
    /// # Errors
    ///
    /// Returns the first invalid UTF-8 or event limit error in the chunk.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<SseFrame>, SseDecodeError> {
        self.decode_chunk(chunk).collect()
    }

    /// Decodes a chunk in wire order, yielding any valid prefix before a terminal error.
    ///
    /// Drain the iterator before passing another chunk, and discard the decoder
    /// after an error. Frames without an event name or data are skipped.
    pub fn decode_chunk<'a>(
        &'a mut self,
        mut chunk: &'a [u8],
    ) -> impl Iterator<Item = Result<SseFrame, SseDecodeError>> + 'a {
        std::iter::from_fn(move || match self.next_frame(&mut chunk) {
            Ok(frame) => frame.map(Ok),
            Err(error) => {
                chunk = &[];
                Some(Err(error))
            }
        })
    }

    fn next_frame(&mut self, chunk: &mut &[u8]) -> Result<Option<SseFrame>, SseDecodeError> {
        while let Some(frame) = self.framer.next_record(chunk).map_err(framing_error)? {
            if let Some(frame) = decode_frame(&frame)? {
                return Ok(Some(frame));
            }
        }
        Ok(None)
    }

    /// Verifies that the stream ended outside a partial event.
    ///
    /// # Errors
    ///
    /// Returns [`SseDecodeErrorKind::IncompleteFrame`] when undecoded
    /// non-whitespace bytes remain.
    pub fn finish(self) -> Result<(), SseDecodeError> {
        self.framer.finish().map_err(framing_error)
    }
}

impl BodyDecoder for SseDecoder {
    type Item = SseFrame;
    type Error = SseDecodeError;

    fn push(&mut self, chunk: &[u8]) -> Result<Vec<Self::Item>, Self::Error> {
        Self::push(self, chunk)
    }

    fn decode_chunk<'a>(
        &'a mut self,
        chunk: &'a [u8],
    ) -> impl Iterator<Item = Result<Self::Item, Self::Error>> + 'a {
        Self::decode_chunk(self, chunk)
    }

    fn finish(self) -> Result<(), Self::Error> {
        Self::finish(self)
    }
}

fn decode_frame(frame: &[u8]) -> Result<Option<SseFrame>, SseDecodeError> {
    let text = std::str::from_utf8(frame)
        .map_err(|_| SseDecodeError::new(SseDecodeErrorKind::InvalidUtf8))?;
    let mut name = None;
    let mut data = Vec::new();
    let mut observed_data = false;
    for line in text.split_terminator('\n') {
        if line.starts_with(':') {
            continue;
        }
        if let Some(value) = line.strip_prefix("event:") {
            name = Some(value.trim().to_owned());
        } else if let Some(value) = line.strip_prefix("data:") {
            if observed_data {
                data.push(b'\n');
            }
            observed_data = true;
            let value = value.strip_prefix(' ').unwrap_or(value);
            data.extend_from_slice(value.as_bytes());
        }
    }
    if name.is_none() && !observed_data {
        return Ok(None);
    }
    Ok(Some(SseFrame { name, data }))
}
