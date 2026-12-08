use super::TokenUsage;

#[test]
fn disjoint_usage_addition_preserves_dimensions_and_rejects_overflow() {
    let first = TokenUsage::new(Some(12), Some(4))
        .with_reasoning_tokens(Some(2))
        .with_cache_tokens(Some(3), Some(1));
    let second = TokenUsage::new(Some(8), Some(6))
        .with_reasoning_tokens(Some(1))
        .with_cache_tokens(Some(1), Some(0));
    let total = first
        .checked_add_disjoint(second)
        .expect("bounded components add");

    assert_eq!(total.input_tokens(), Some(20));
    assert_eq!(total.output_tokens(), Some(10));
    assert_eq!(total.reasoning_tokens(), Some(3));
    assert_eq!(total.cache_read_input_tokens(), Some(4));
    assert_eq!(total.cache_write_input_tokens(), Some(1));
    assert!(
        TokenUsage::new(Some(u64::MAX), None)
            .checked_add_disjoint(TokenUsage::new(Some(1), None))
            .is_none()
    );
}
