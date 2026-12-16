//! Order already accepted matches, independently of overload resolution.
//! Prefer a leading match, explicit capitals and fewer skipped words.
use super::{Pattern, word_start};

const MAX_NAME: usize = 256;

pub(super) fn quality(pattern: &Pattern<'_>, name: &str, score: u8) -> Option<(u8, u8)> {
    if score <= 1 {
        return Some((score, 0));
    }
    let query = pattern.raw.as_bytes();
    // Retain the general ranking for Unicode and long declarations.
    if !pattern.raw.is_ascii() || !name.is_ascii() || name.len() > MAX_NAME || query.len() >= 128 {
        return None;
    }
    let bytes = name.as_bytes();
    let boundary = |i: usize| {
        i == 0
            || word_start(
                char::from(bytes[i - 1]),
                char::from(bytes[i]),
                bytes.get(i + 1).copied().map(char::from),
            )
    };

    // Bit j marks a viable start for query[j..]. Scan backwards so that
    // matching "rivo" against "rivetVoice" can choose the second V without
    // backtracking. A suffix can follow either directly or at a later word.
    let mut suffix = [0u128; MAX_NAME];
    let done = 1u128 << query.len();
    let mut later = 0;
    let mut next = 0;
    for i in (0..bytes.len()).rev() {
        let mask = pattern.ascii_mask(bytes[i]);
        next = mask & ((done | next | later) >> 1);
        suffix[i] = next;
        if boundary(i)
            && (i == 0 || !bytes[i - 1].is_ascii_digit() || !bytes[i].is_ascii_lowercase())
        {
            later |= next;
        }
    }
    let starts = || (0..bytes.len()).filter(|&i| suffix[i] & 1 != 0);
    let start = starts()
        .find(|&i| boundary(i))
        .or_else(|| starts().next())?;
    // The initial capital immediately following a single leading letter
    // still participates in matching, but is ranked as an inner fragment.
    let group = if start == 0 {
        2
    } else if start > 1 && boundary(start) && score != 6 {
        4
    } else {
        6
    };
    let mut cost = u8::from(boundary(start) && bytes[start] != query[0]) * 2;
    let mut pos = start;
    for (index, &wanted) in query.iter().enumerate() {
        let mut skipped = 0u8;
        let from = pos;
        while pos < bytes.len()
            && (suffix[pos] & (1 << index) == 0 || (pos != from && !boundary(pos)))
        {
            if boundary(pos) {
                skipped = skipped.saturating_add(1);
            }
            pos += 1;
        }
        let &letter = bytes.get(pos)?;
        if pos != from {
            if !wanted.is_ascii_uppercase() || letter != wanted {
                skipped = skipped.saturating_add(1);
            }
            cost = cost.saturating_add(skipped.saturating_mul(10));
        }
        if wanted.is_ascii_uppercase() && letter != wanted {
            cost = cost.saturating_add(50);
        }
        if index > 0 && boundary(pos) {
            cost = cost.saturating_add(1);
        }
        pos += 1;
    }
    Some((group, cost.saturating_add(u8::from(pos != bytes.len()))))
}
