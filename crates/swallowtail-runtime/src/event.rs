#![deny(missing_docs)]

use crate::{
    ActivityObservation, CallbackId, DirectToolCallId, HarnessUiDisplay, OperationContent,
    ProviderObservation,
};

/// Buffering strength required for one runtime event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventDelivery {
    /// Ordered evidence that cannot be discarded without semantic loss.
    Semantic,
    /// Replaceable progress evidence that may be coalesced under pressure.
    Coalescible,
}

/// Portable kind of an ordered runtime operation event.
#[derive(Clone, Debug, Eq, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "keep streamed activity inline and preserve the event shape used by retained callers"
)]
pub enum RuntimeEventKind {
    /// Operation execution has started.
    Started,
    /// Provider or runtime progress carrying semantic ordering.
    Progress,
    /// Provider-owned external-search progress.
    ExternalSearchProgress,
    /// Readable reasoning-summary progress.
    ReasoningProgress,
    /// Replaceable current progress snapshot.
    ProgressSnapshot,
    /// Liveness signal with no new semantic state.
    Keepalive,
    /// Incremental operation output.
    OutputDelta,
    /// Complete operation output is available.
    OutputAvailable,
    /// A correlated consumer callback is waiting for a response.
    CallbackRequested(CallbackId),
    /// Compatibility case for consumers that match the full event vocabulary.
    DirectToolCallAvailable(DirectToolCallId),
    /// Provider-visible agent activity.
    Activity(ActivityObservation),
    /// Typed provider metadata distinct from activity.
    ProviderObservation(ProviderObservation),
    /// Provider-requested harness display state.
    HarnessUiDisplay(HarnessUiDisplay),
}

impl RuntimeEventKind {
    /// Returns whether buffering may coalesce this event.
    #[must_use]
    pub const fn delivery(&self) -> EventDelivery {
        match self {
            Self::ProgressSnapshot | Self::Keepalive => EventDelivery::Coalescible,
            Self::Started
            | Self::Progress
            | Self::ExternalSearchProgress
            | Self::ReasoningProgress
            | Self::OutputDelta
            | Self::OutputAvailable
            | Self::CallbackRequested(_)
            | Self::DirectToolCallAvailable(_)
            | Self::Activity(_)
            | Self::ProviderObservation(_) => EventDelivery::Semantic,
            Self::HarnessUiDisplay(_) => EventDelivery::Semantic,
        }
    }
}

/// One sequenced portable event emitted by a run or turn.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeEvent {
    sequence: u64,
    kind: RuntimeEventKind,
    content: Option<OperationContent>,
}

impl RuntimeEvent {
    /// Creates an event without operation content.
    #[must_use]
    pub const fn new(sequence: u64, kind: RuntimeEventKind) -> Self {
        Self {
            sequence,
            kind,
            content: None,
        }
    }

    #[must_use]
    /// Creates an event carrying potentially sensitive operation content.
    pub fn with_content(sequence: u64, kind: RuntimeEventKind, content: OperationContent) -> Self {
        Self {
            sequence,
            kind,
            content: Some(content),
        }
    }

    #[must_use]
    /// Returns the operation-local monotonic event sequence.
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }

    #[must_use]
    /// Returns the portable event kind.
    pub const fn kind(&self) -> &RuntimeEventKind {
        &self.kind
    }

    #[must_use]
    /// Returns potentially sensitive operation content when present.
    pub const fn content(&self) -> Option<&OperationContent> {
        self.content.as_ref()
    }

    #[must_use]
    /// Returns the buffering strength of this complete event.
    pub const fn delivery(&self) -> EventDelivery {
        self.kind.delivery()
    }
}
