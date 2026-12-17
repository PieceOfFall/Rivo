//! Stable ordering for the declaration names that share a score.
use super::matcher::fold;
use std::cmp::Ordering;

pub(super) fn compare(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        let fold = |c: u8| c.to_ascii_lowercase();
        a.bytes().map(fold).cmp(b.bytes().map(fold))
    } else {
        a.chars().map(fold).cmp(b.chars().map(fold))
    }
}
