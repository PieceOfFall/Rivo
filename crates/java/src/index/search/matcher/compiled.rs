//! MinusculeMatcherImpl has two execution paths. The switch counts pattern
//! units *including* wildcards. The minimum length counts only literal units.
use super::{Fragments, STAR, Text, fragments, text, wildcard};

const HUMP_LIMIT: usize = 100;

pub(super) struct Compiled {
    pub pattern: Vec<u16>,
    meaningful: Vec<text::Pair>,
    pub mixed: bool,
    pub dotted: bool,
}

impl Compiled {
    pub fn new(raw: &str) -> Self {
        let raw = raw.strip_suffix("* ").unwrap_or(raw);
        let pattern: Vec<_> = raw.encode_utf16().collect();
        let mut meaningful = Vec::with_capacity(pattern.len());
        let (mut lower, mut upper_after_first) = (false, false);
        for &c in &pattern {
            if !wildcard(c) {
                lower |= text::lower(c);
                upper_after_first |= !meaningful.is_empty() && text::upper(c);
                meaningful.push(text::Pair::new(c));
            }
        }
        Self {
            pattern,
            meaningful,
            mixed: lower && upper_after_first,
            dotted: raw.contains('.'),
        }
    }

    pub fn find(&self, text: &Text<'_>) -> Option<Fragments> {
        if self.meaningful.len() > text.len() {
            return None;
        }
        if self.pattern.len() > HUMP_LIMIT {
            return self.substring(text);
        }
        let mut pos = 0;
        for wanted in &self.meaningful {
            while pos < text.len() && !wanted.accepts(text.at(pos)) {
                pos += 1;
            }
            if pos == text.len() {
                return None;
            }
            pos += 1;
        }
        fragments::find(self, text)
    }

    fn substring(&self, text: &Text<'_>) -> Option<Fragments> {
        if self.meaningful.is_empty() {
            return None;
        }
        let last = if self.pattern.first() == Some(&STAR) {
            text.len() - self.meaningful.len()
        } else {
            0
        };
        for start in 0..=last {
            let length = self.match_at(text, start);
            if length != 0 {
                return Some(Fragments::single(start..start + length));
            }
        }
        None
    }

    // meaningfulCharsMatchAt returns the number of *candidate* units consumed.
    // Reaching the candidate end after skipping a space or star is a success
    // even if there are pattern units left.
    fn match_at(&self, text: &Text<'_>, start: usize) -> usize {
        let mut pos = start;
        let mut index = 0;
        while pos < text.len() && index < self.meaningful.len() {
            let c = text.at(pos);
            if self.meaningful[index].accepts(c) {
                index += 1;
            } else if !wildcard(c) {
                return 0;
            }
            pos += 1;
        }
        pos - start
    }
}
