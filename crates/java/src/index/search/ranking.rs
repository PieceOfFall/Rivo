//! Independent of matching. Break ties before selecting the bounded result
//! window so every limit yields a prefix of the same ordered result set.
use super::pattern::word_start;
use std::cmp::Ordering;

// 127 pattern positions in the matcher, each at most four UTF-8 bytes.
const MAX_NEEDLE_BYTES: usize = 127 * 4;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Name<'a>(pub(super) &'a str);
impl Ord for Name<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        let letters = |c: u8| c.to_ascii_lowercase();
        self.0
            .bytes()
            .map(letters)
            .cmp(other.0.bytes().map(letters))
            .then_with(|| self.0.cmp(other.0))
    }
}
impl PartialOrd for Name<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(super) struct Ranking<'a> {
    needle: &'a str,
    initial: Option<char>,
    prefer_upper: bool,
    inner_capital: bool,
    exact: bool,
    leading_star: bool,
}

impl<'a> Ranking<'a> {
    pub(super) fn new(raw: &'a str, qualified: bool) -> Self {
        let needle = raw.trim_matches('*');
        let initial = needle.chars().next();
        let inner_capital = needle.chars().skip(1).any(char::is_uppercase);
        Self {
            needle,
            initial,
            prefer_upper: inner_capital || initial.is_some_and(char::is_uppercase),
            inner_capital,
            exact: raw == needle && !qualified,
            leading_star: raw.starts_with('*'),
        }
    }

    /// First rank complete names, then word starts in the requested case.
    /// In a pattern like US the S must also match a capital. For us the
    /// contiguous word in tagUser precedes two initials in tagHttpURLService.
    pub(super) fn quality(&self, name: &str, score: u8) -> (u8, u8) {
        let Some(initial) = self.initial else {
            return (score, 0);
        };
        if self.exact && score <= 1 {
            return (score, 0);
        }
        let start = name.starts_with(initial);
        let precise = |c: char, expected: char| {
            c == expected || (!expected.is_uppercase() && c.eq_ignore_ascii_case(&expected))
        };
        if score <= 4 {
            if self.leading_star
                && self.prefer_upper
                && name
                    .get(..self.needle.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(self.needle))
                && !name.starts_with(self.needle)
            {
                return (6, u8::from(!start));
            }
            let mismatch = !start || self.inner_capital && score >= 3;
            let gap = if self.inner_capital && score == 2 && !name.starts_with(self.needle) {
                self.camel_gap(name, precise).unwrap_or_default()
            } else {
                0
            };
            return (2 + u8::from(mismatch), gap);
        }
        if score != 5 || self.needle.len() > MAX_NEEDLE_BYTES {
            return (8, 0);
        }
        if self.inner_capital {
            // A case-sensitive match later in a name also counts. In
            // OWNER_NAME, the N in OWNER cannot demote the later NAME.
            if name.as_bytes().windows(self.needle.len()).any(|part| {
                part.iter()
                    .zip(self.needle.bytes())
                    .all(|(&a, b)| a == b || !b.is_ascii_uppercase() && a.eq_ignore_ascii_case(&b))
            }) {
                return (4, 0);
            }
            if let Some(skipped) = self.camel_gap(name, precise) {
                return (4, skipped);
            }
            return (6, 0);
        }
        let contiguous = name
            .as_bytes()
            .windows(self.needle.len())
            .any(|s| s.eq_ignore_ascii_case(self.needle.as_bytes()));
        if self.prefer_upper && contiguous && !name.contains(self.needle) {
            return (6, 0);
        }
        (if contiguous { 4 } else { 5 }, 0)
    }

    fn camel_gap(&self, name: &str, matches: impl Fn(char, char) -> bool) -> Option<u8> {
        let mut pattern = self.needle.chars().peekable();
        let mut previous = '\0';
        let mut chars = name.chars().peekable();
        let mut skipped = 0u8;
        let mut started = false;
        let mut adjacent = true;
        while let Some(c) = chars.next() {
            let at_word = word_start(previous, c, chars.peek().copied());
            if (!started || adjacent || at_word)
                && pattern.peek().is_some_and(|&wanted| matches(c, wanted))
            {
                pattern.next();
                if pattern.peek().is_none() {
                    return Some(skipped);
                }
                started = true;
                adjacent = true;
            } else {
                adjacent = false;
                if started && at_word && c.is_alphanumeric() {
                    skipped = skipped.saturating_add(1);
                }
            }
            previous = c;
        }
        None
    }
}

/// The path between a qualified package and a member may contain several
/// words. A fully qualified declaration wins. A partially typed class
/// prefix need not distinguish equally plausible owners.
pub(super) fn owner_distance(
    owner: &str,
    qualifier: &str,
    tail: &str,
    single: bool,
    exact: bool,
) -> u8 {
    if qualifier.starts_with('*') && qualifier != "*" {
        return 0;
    }
    let mut distance = 0u8;
    let mut previous = '\0';
    let mut chars = owner.char_indices().peekable();
    let initial = tail.chars().next().filter(|c| c.len_utf8() == tail.len());
    let mut near = false;
    while let Some((i, c)) = chars.next() {
        if word_start(previous, c, chars.peek().map(|(_, next)| *next)) {
            if !qualifier.is_empty()
                && owner[i..]
                    .get(..qualifier.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(qualifier))
            {
                return if single && qualifier.chars().nth(1).is_some() {
                    u8::from(!exact || owner != qualifier)
                } else {
                    distance
                };
            }
            distance = distance.saturating_add(1);
        }
        // In a one-letter member query the same letter in the first
        // word of the owner provides an earlier match for the path.
        near |= distance == 1 && initial.is_some_and(|t| c.eq_ignore_ascii_case(&t));
        previous = c;
    }
    if initial.is_some() {
        u8::from(!near)
    } else {
        distance.min(2)
    }
}
