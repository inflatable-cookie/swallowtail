#![deny(missing_docs)]

use swallowtail_core::ProviderRequestRef;

/// Provider-reported token counts with independent optional dimensions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TokenUsage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    reasoning_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_write_input_tokens: Option<u64>,
    cache_miss_input_tokens: Option<u64>,
}

impl TokenUsage {
    /// Creates usage from optional input and output counts.
    #[must_use]
    pub const fn new(input_tokens: Option<u64>, output_tokens: Option<u64>) -> Self {
        Self {
            input_tokens,
            output_tokens,
            reasoning_tokens: None,
            cache_read_input_tokens: None,
            cache_write_input_tokens: None,
            cache_miss_input_tokens: None,
        }
    }

    #[must_use]
    /// Adds optional cache-read and cache-write input counts.
    pub const fn with_cache_tokens(
        mut self,
        cache_read_input_tokens: Option<u64>,
        cache_write_input_tokens: Option<u64>,
    ) -> Self {
        self.cache_read_input_tokens = cache_read_input_tokens;
        self.cache_write_input_tokens = cache_write_input_tokens;
        self
    }

    #[must_use]
    /// Returns provider-reported input tokens.
    pub const fn input_tokens(&self) -> Option<u64> {
        self.input_tokens
    }

    #[must_use]
    /// Returns provider-reported output tokens.
    pub const fn output_tokens(&self) -> Option<u64> {
        self.output_tokens
    }

    #[must_use]
    /// Adds the optional provider-reported reasoning-token count.
    pub const fn with_reasoning_tokens(mut self, reasoning_tokens: Option<u64>) -> Self {
        self.reasoning_tokens = reasoning_tokens;
        self
    }

    #[must_use]
    /// Returns provider-reported reasoning tokens.
    pub const fn reasoning_tokens(&self) -> Option<u64> {
        self.reasoning_tokens
    }

    #[must_use]
    /// Returns provider-reported cache-read input tokens.
    pub const fn cache_read_input_tokens(&self) -> Option<u64> {
        self.cache_read_input_tokens
    }

    #[must_use]
    /// Returns provider-reported cache-write input tokens.
    pub const fn cache_write_input_tokens(&self) -> Option<u64> {
        self.cache_write_input_tokens
    }

    #[must_use]
    /// Adds the optional provider-reported cache-miss input count.
    pub const fn with_cache_miss_input_tokens(mut self, tokens: Option<u64>) -> Self {
        self.cache_miss_input_tokens = tokens;
        self
    }

    #[must_use]
    /// Returns provider-reported cache-miss input tokens.
    pub const fn cache_miss_input_tokens(&self) -> Option<u64> {
        self.cache_miss_input_tokens
    }

    /// Adds usage records known to describe disjoint provider work.
    #[must_use]
    pub fn checked_add_disjoint(self, other: Self) -> Option<Self> {
        Some(Self {
            input_tokens: checked_add_optional(self.input_tokens, other.input_tokens)?,
            output_tokens: checked_add_optional(self.output_tokens, other.output_tokens)?,
            reasoning_tokens: checked_add_optional(self.reasoning_tokens, other.reasoning_tokens)?,
            cache_read_input_tokens: checked_add_optional(
                self.cache_read_input_tokens,
                other.cache_read_input_tokens,
            )?,
            cache_write_input_tokens: checked_add_optional(
                self.cache_write_input_tokens,
                other.cache_write_input_tokens,
            )?,
            cache_miss_input_tokens: checked_add_optional(
                self.cache_miss_input_tokens,
                other.cache_miss_input_tokens,
            )?,
        })
    }
}

fn checked_add_optional(left: Option<u64>, right: Option<u64>) -> Option<Option<u64>> {
    match (left, right) {
        (Some(left), Some(right)) => left.checked_add(right).map(Some),
        (Some(value), None) | (None, Some(value)) => Some(Some(value)),
        (None, None) => Some(None),
    }
}

/// Ordered evidence from a harness whose model dispatches are bounded before send.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProviderManagedRecoveryObservation {
    /// The harness scheduled recovery after a request counted at the dispatch boundary.
    RetryScheduled {
        /// Request ordinal counted by the enforcing boundary, starting at one.
        after_request: u32,
        /// Total requests authorized for this submitted prompt.
        maximum_requests: u32,
        /// The harness's next-retry timestamp, in Unix epoch milliseconds.
        next_retry_at_unix_ms: u64,
        /// Ordered native record position within the selected provider aggregate.
        provider_sequence: u64,
    },
    /// The enforcing boundary refused a request before it could reach the provider.
    BudgetExhausted {
        /// Total requests already admitted for the prompt.
        maximum_requests: u32,
    },
}

/// Portable provider metadata observed during an operation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProviderObservation {
    /// Route-level token usage.
    Usage(TokenUsage),
    /// Safe retry timing and gateway budget evidence for a managed prompt.
    ManagedRecovery(ProviderManagedRecoveryObservation),
    /// Representation-aware correlation with a provider request.
    RequestCorrelation(ProviderRequestRef),
}

#[cfg(test)]
mod tests;
