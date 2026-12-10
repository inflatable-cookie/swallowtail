/// Executor-neutral point on an execution host's monotonic clock.
///
/// One tick is one second: `as-of`, signal, and evaluation instants share that
/// unit, and so does the default decay half-life. The host owns the clock
/// origin. Values are plain so fixtures can pin exact decay behavior.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MonotonicInstant(u64);

impl MonotonicInstant {
    /// Creates an instant from whole seconds on the host's monotonic clock.
    #[must_use]
    pub const fn from_ticks(ticks: u64) -> Self {
        Self(ticks)
    }

    /// Returns the tick value in whole seconds.
    #[must_use]
    pub const fn ticks(self) -> u64 {
        self.0
    }
}
