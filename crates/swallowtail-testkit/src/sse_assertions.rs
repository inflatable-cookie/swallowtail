use std::fmt::Debug;

/// Checks that an SSE caller delivers the same prefix and terminal error across chunkings.
///
/// `observe` starts a fresh stream for each call and returns its items in
/// delivery order through end of stream. `wire` is sent once as a single chunk
/// and again in two chunks at each supplied byte offset. `expected` contains
/// the valid records in order followed by the terminal error.
///
/// # Panics
///
/// Panics if a split is outside `wire` or a stream's observed items differ
/// from `expected`.
pub fn assert_sse_prefix_across_chunks<Item: Debug + PartialEq, Error: Debug + PartialEq>(
    wire: &[u8],
    splits: impl IntoIterator<Item = usize>,
    expected: &[Result<Item, Error>],
    mut observe: impl FnMut(&[&[u8]]) -> Vec<Result<Item, Error>>,
) {
    assert_eq!(observe(&[wire]), expected, "coalesced SSE input");
    for split in splits {
        let (before, after) = wire.split_at(split);
        assert_eq!(
            observe(&[before, after]),
            expected,
            "SSE input split at byte {split}"
        );
    }
}
