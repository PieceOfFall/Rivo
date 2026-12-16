//! Match contiguous text, word starts and explicit wildcards in one pass.
//! A bit at position i means the first i pattern characters have matched.
//! Carrying every viable prefix avoids backtracking on repeated initials.
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatchMode {
    Symbol,
    Call,
    WordCall,
}

pub(super) struct Pattern<'a> {
    pub(super) raw: &'a str,
    folded: String,
    ascii: Box<[u128; 128]>,
    other: HashMap<char, u128>,
    accept: u128,
    skip: u128,
    boundary: u128,
    upper: u128,
    attached: u128,
    capitals: bool,
    plain: bool,
}

fn fold(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}
pub(super) fn word_start(last: char, c: char, next: Option<char>) -> bool {
    !last.is_alphanumeric()
        || !c.is_alphanumeric()
        || matches!(c,'\u{3400}'..='\u{9fff}' | '\u{20000}'..='\u{2fa1f}')
        || c.is_numeric() != last.is_numeric()
        || (c.is_uppercase() && (!last.is_uppercase() || next.is_some_and(char::is_lowercase)))
}

impl<'a> Pattern<'a> {
    pub(super) fn new(raw: &'a str) -> Self {
        let mut p = Self {
            raw,
            folded: raw.to_lowercase(),
            ascii: Box::new([0; 128]),
            other: HashMap::new(),
            accept: 1,
            skip: 0,
            boundary: 0,
            upper: 0,
            attached: 0,
            capitals: false,
            plain: true,
        };
        for c in raw.chars() {
            if c == '*' {
                p.skip |= p.accept;
                p.plain = false;
            } else if c.is_whitespace() {
                p.boundary |= p.accept;
                p.plain = false;
            } else {
                if c.is_uppercase() {
                    p.upper |= p.accept;
                    p.capitals |= p.accept != 1;
                }
                // An internal capital introduces a word. Its following
                // lowercase letter belongs to that word, e.g. the Us in tUs.
                if c.is_lowercase()
                    && p.accept > 2
                    && (p.upper << 1) & p.accept != 0
                    && (p.skip | p.boundary) & p.accept == 0
                {
                    p.attached |= p.accept;
                }
                let c = fold(c);
                if c.is_ascii() {
                    p.ascii[c as usize] |= p.accept;
                } else {
                    *p.other.entry(c).or_default() |= p.accept;
                }
                p.accept <<= 1;
                if p.accept == 0 {
                    break;
                }
            }
        }
        p
    }
    pub(super) fn ascii_mask(&self, ch: u8) -> u128 {
        self.ascii[ch.to_ascii_lowercase() as usize]
    }

    pub(super) fn owner(&self, name: &str, loose: bool) -> bool {
        if self.accept == 2 && self.plain {
            let mut prior = '\0';
            let mut chars = name.chars().peekable();
            while let Some(c) = chars.next() {
                if (loose || chars.peek().is_none() || word_start(prior, c, chars.peek().copied()))
                    && self.folded.starts_with(fold(c))
                {
                    return true;
                }
                prior = c;
            }
            return false;
        }
        self.rank(name)
            .is_some_and(|score| score < 6 || self.raw.contains('*'))
    }
    /// Exact case, folded equality, prefix, initialism, word and substring.
    /// A two-letter uppercase query such as US favors UserService over User.
    pub(super) fn rank(&self, name: &str) -> Option<u8> {
        self.rank_in(name, false)
    }
    pub(super) fn rank_in(&self, name: &str, qualified: bool) -> Option<u8> {
        self.rank_text(name, qualified, MatchMode::Symbol)
    }

    pub(super) fn rank_call(&self, name: &str, qualified: bool, words: bool) -> Option<u8> {
        let mode = if !self.plain {
            MatchMode::Symbol
        } else if words {
            MatchMode::WordCall
        } else {
            MatchMode::Call
        };
        self.rank_text(name, qualified, mode)
    }

    fn rank_text(&self, name: &str, qualified: bool, mode: MatchMode) -> Option<u8> {
        if name == self.raw {
            return Some(0);
        }
        if self.raw.is_empty() {
            return None;
        }
        if self.accept == 1 {
            return Some(6);
        }
        if self.accept == 0 {
            return name.to_lowercase().contains(&self.folded).then_some(6);
        }
        if self.raw.ends_with(' ')
            && self.raw.trim_end().ends_with(char::is_lowercase)
            && !name
                .to_lowercase()
                .ends_with(self.folded.trim().trim_start_matches('*'))
        {
            return None;
        }
        if self.plain && name.eq_ignore_ascii_case(self.raw) {
            return Some(1);
        }
        let prefix_match = self.plain
            && name
                .get(..self.raw.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(self.raw));
        if prefix_match && (!self.capitals || name.starts_with(self.raw)) {
            return Some(2);
        }
        if self.accept == 2 && self.plain {
            return None;
        }
        let mut plain = 0u128;
        let mut across = 0u128;
        let mut acronym = 0u128;
        let mut words = Progress::default();
        let mut anchored = Progress::default();
        let mut exact = Progress::default();
        let mut last = '\0';
        let mut input = name.chars().peekable();
        let mut best = prefix_match.then_some(3);
        if qualified
            && self.plain
            && self.upper == self.accept - 1
            && name
                .get(name.len().saturating_sub(self.raw.len())..)
                .is_some_and(|end| end.eq_ignore_ascii_case(self.raw))
        {
            best = Some(best.unwrap_or(6).min(6));
        }
        // Symbol search starts abbreviations on boundaries or explicit
        // wildcards. The call chooser also accepts a contiguous fragment
        // of three or more letters inside a word before another initial.
        let substring = self.boundary == 0
            && !(self.upper & 1 != 0
                && (qualified || (self.capitals && self.raw.chars().any(char::is_lowercase))));
        while let Some(c) = input.next() {
            let key = fold(c);
            let mask = if key.is_ascii() {
                self.ascii[key as usize]
            } else {
                self.other.get(&key).copied().unwrap_or(0)
            };
            let initial = u128::from(last == '\0');
            let boundary = word_start(last, c, input.peek().copied());
            // A word jump may only land on a new initial. A digit
            // does not capitalize a suffix.
            let initial_letter = !last.is_alphanumeric() || c.is_uppercase();
            // A numeric suffix does not turn a following lowercase
            // run into an initial for unqualified name abbreviations.
            let boundary =
                boundary && !(mode == MatchMode::WordCall && last.is_numeric() && c.is_lowercase());
            let at_word = u128::from(boundary || self.skip & !1 & !self.accept != 0);
            let gap = if mode == MatchMode::Call {
                if initial_letter && boundary {
                    self.upper
                } else {
                    0
                }
            } else if boundary {
                !self.attached
            } else {
                self.skip
            };
            let allowed = if boundary {
                mask
            } else {
                mask & !self.boundary
            };
            let case_mask = if c.is_uppercase() {
                allowed
            } else {
                allowed & !self.upper
            };
            if mode != MatchMode::Symbol {
                // A short interior fragment must be contiguous, even in
                // an acronym (Id in GUID, but no oC in DOMClass). Only
                // previous characters may authorize a jump at this one.
                if substring {
                    words.seen |= plain & !7;
                }
                words.seen |= acronym & !7;
                acronym = ((acronym | u128::from(c.is_uppercase())) & mask) << 1;
                if acronym & self.accept != 0 {
                    best = Some(best.unwrap_or(5).min(5));
                }
            } else if substring {
                // General symbol search requires an intervening boundary.
                across = ((across | if boundary { plain } else { 0 }) & mask) << 1;
                words.seen |= across & !7;
            }
            plain = ((plain | 1) & mask) << 1;
            if substring && plain & self.accept != 0 {
                best = Some(best.unwrap_or(6).min(6));
            }
            words.advance(at_word, gap, allowed);
            anchored.advance(initial, gap, allowed);
            exact.advance(initial, gap, case_mask);
            if self.capitals && exact.current & self.accept != 0 {
                return Some(2);
            }
            if anchored.current & self.accept != 0 {
                best = Some(best.unwrap_or(4).min(4));
                if !self.capitals {
                    return best;
                }
            } else if words.current & self.accept != 0 {
                best = Some(best.unwrap_or(5).min(5));
            }
            last = c;
        }
        best
    }
}

#[derive(Default)]
struct Progress {
    current: u128,
    seen: u128,
}
impl Progress {
    fn advance(&mut self, start: u128, gap: u128, allowed: u128) {
        self.current = ((self.current | (self.seen & gap) | start) & allowed) << 1;
        self.seen |= self.current;
    }
}
