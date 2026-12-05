//! Work fraction arithmetic and canonical gameplay projection checks.
use super::*;
#[test]
fn progress_is_bounded_and_never_divides_by_zero() {
    for (now, expected) in [(0, 0.0), (10, 0.0), (15, 0.5), (20, 1.0), (25, 1.0)] {
        assert_eq!(fraction(now, 10, 20), expected);
    }
    assert_eq!(fraction(u64::MAX, 5, 5), 0.0);
    assert_eq!(fraction(u64::MAX, u64::MAX - 4, u64::MAX), 1.0);
}
