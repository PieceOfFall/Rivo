//! Rank only positions the matcher actually consumed. A gap costs one
//! run plus the word starts it crossed. Exact capitals carry more weight
//! than the case of a word's first lowercase letter.
use super::{
    Text,
    text::{ignore_case, lower, upper},
};
use std::ops::Range;

const WORD: i32 = 1_000;
const CAPITAL: i32 = 50;
const GAP: i32 = 10;

pub(super) fn degree(pattern: &[u16], name: &Text<'_>, runs: &[Range<usize>]) -> i32 {
    let (Some(first), Some(last)) = (runs.first(), runs.last()) else {
        return 0;
    };
    let start = first.start;
    let initial = start == 0 || (name.word(start) && !name.word(start - 1));
    let mut value =
        2 + WORD * i32::from(initial) + i32::from(start == 0) + i32::from(last.end == name.len())
            - runs.len() as i32;
    let mut cursor = 0;
    let mut capital = false;
    let mut previous = start;
    let mut next = 0;
    for span in runs {
        while next < span.start {
            if next >= previous {
                value = value.saturating_sub(GAP);
            }
            next = name.next_hump(next);
        }
        for i in span.clone() {
            let c = name.at(i);
            while cursor < pattern.len() && !ignore_case(c, pattern[cursor]) {
                cursor += 1;
            }
            let Some(&wanted) = pattern.get(cursor) else {
                break;
            };
            cursor += 1;
            let hump = i == next;
            let exact = c == wanted;
            if hump {
                capital = exact && upper(wanted);
                if i + 1 < last.end {
                    next = name.next_hump(i);
                }
            }
            let delta = if hump && i == span.start && previous < i && lower(wanted) {
                -GAP
            } else if exact && upper(wanted) {
                CAPITAL
            } else if exact {
                i32::from(hump)
            } else {
                -i32::from(hump || (capital && lower(wanted)))
            };
            value = value.saturating_add(delta);
        }
        previous = span.end;
    }
    value
}
