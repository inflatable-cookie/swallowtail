use std::fmt;

/// Default maximum bytes for one idiom pattern.
pub const DEFAULT_MAX_PATTERN_BYTES: usize = 512;
/// Default maximum bytes for one signal target or correlation value.
pub const DEFAULT_MAX_CORRELATION_BYTES: usize = 64;
/// Default maximum bytes for one identifier, source, or package name.
pub const DEFAULT_MAX_ID_BYTES: usize = 128;
/// Default maximum bytes for one provenance source reference.
pub const DEFAULT_MAX_SOURCE_BYTES: usize = 256;
/// Default maximum bytes for one signal target reference.
pub const DEFAULT_MAX_TARGET_BYTES: usize = 256;

/// Bounded non-blank text value carried by idiom records.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BoundedText<const MAX_BYTES: usize> {
    value: String,
}

impl<const MAX_BYTES: usize> BoundedText<MAX_BYTES> {
    /// Creates text bounded by the field's compile-time byte limit.
    ///
    /// # Errors
    ///
    /// Rejects blank text or text longer than `MAX_BYTES`.
    pub fn new(value: impl Into<String>) -> Result<Self, BoundedTextError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(BoundedTextError::Blank);
        }
        if value.len() > MAX_BYTES {
            return Err(BoundedTextError::TooLong(MAX_BYTES));
        }
        Ok(Self { value })
    }

    /// Returns the retained text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }

    /// Returns the retained byte length.
    #[must_use]
    pub fn len(&self) -> usize {
        self.value.len()
    }

    /// Returns whether the retained text is empty (never true by construction).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }
}

/// Why bounded text was rejected.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundedTextError {
    /// The value was blank after trimming.
    Blank,
    /// The value exceeded the byte bound.
    TooLong(usize),
}

impl fmt::Display for BoundedTextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => formatter.write_str("bounded text is blank"),
            Self::TooLong(maximum_bytes) => {
                write!(formatter, "bounded text exceeds {maximum_bytes} bytes")
            }
        }
    }
}

impl std::error::Error for BoundedTextError {}

#[cfg(test)]
mod tests {
    use super::{BoundedText, BoundedTextError};

    #[test]
    fn accepts_bounded_text() {
        let value = BoundedText::<64>::new("named exports").expect("bounded text");
        assert_eq!(value.as_str(), "named exports");
        assert_eq!(value.len(), 13);
    }

    #[test]
    fn rejects_blank_and_overflow() {
        assert_eq!(
            BoundedText::<64>::new("   ").expect_err("blank"),
            BoundedTextError::Blank
        );
        assert_eq!(
            BoundedText::<64>::new("x".repeat(65)).expect_err("long"),
            BoundedTextError::TooLong(64)
        );
    }
}
