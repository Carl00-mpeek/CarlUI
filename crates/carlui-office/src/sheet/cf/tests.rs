//! Bu modül "aralık çıkarma ve kaydırma doğru mu" sorununu çözüyor.

use super::*;

#[test]
fn areas() {
    assert_eq!(parse_sqref("A1:B3 D5"), vec![((0, 0), (2, 1)), ((4, 3), (4, 3))]);
    assert_eq!(sqref(&parse_sqref("A1:B3 D5")), "A1:B3 D5");
    // Ortadan bir hücre çıkınca 4 parça kalır.
    let left = subtract(((0, 0), (2, 2)), ((1, 1), (1, 1)));
    assert_eq!(left.len(), 4);
    assert_eq!(left.iter().map(|((a, b), (c, d))| (c - a + 1) * (d - b + 1)).sum::<u32>(), 8);
    assert!(subtract(((0, 0), (2, 2)), ((0, 0), (5, 5))).is_empty());
    assert_eq!(shift_span(2, 5, 3, 2, 100), Some((2, 7)));
    assert_eq!(shift_span(2, 5, 0, -2, 100), Some((0, 3)));
    assert_eq!(shift_span(2, 5, 2, -4, 100), None);
    assert_eq!(shift_span(2, 5, 4, -5, 100), Some((2, 3)));
}
