//! Search the possible starts of contiguous runs. A transition always
//! advances both cursors, so a repeated initial can never reuse a letter.
use super::{
    Compiled, DOT, SPACE, STAR, Text,
    text::{alphanumeric, char_equals, digit, lower, occurrence, scalar, upper},
    wildcard,
};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Fragments {
    runs: Vec<Range<usize>>,
}

impl Fragments {
    pub(super) fn single(range: Range<usize>) -> Self {
        Self {
            runs: std::iter::once(range).collect(),
        }
    }

    pub(super) fn ranges(&self) -> &[Range<usize>] {
        &self.runs
    }

    fn add(&mut self, span: Range<usize>) {
        if let Some(next) = self.runs.last_mut()
            && next.start == span.end
        {
            next.start = span.start;
        } else {
            self.runs.push(span);
        }
    }
}

// Branching is restricted to short patterns. Memorize failed suffixes by
// name offset, then bound total probing even for adversarial repeated runs.
struct Walk<'a> {
    query: &'a Compiled,
    text: &'a Text<'a>,
    dead: Vec<u128>,
    remaining: usize,
    path: Fragments,
}

pub(super) fn find(query: &Compiled, text: &Text<'_>) -> Option<Fragments> {
    let mut walk = Walk {
        query,
        text,
        dead: Vec::new(),
        remaining: 64 * 1024 + 2 * text.len(),
        path: Fragments::default(),
    };
    if !walk.resume(0, 0) {
        return None;
    }
    walk.path.runs.reverse();
    Some(walk.path)
}

fn separator(unit: u16) -> bool {
    let c = scalar(unit);
    c.is_whitespace() || matches!(c, '_' | '-' | ':' | '+' | '.')
}

impl Walk<'_> {
    // A star can restart anywhere. A space seeks the next word. At the
    // beginning, a lone undecorated initial is anchored to position zero.
    fn resume(&mut self, mut q: usize, from: usize) -> bool {
        let p = &self.query.pattern;
        let begin = q;
        while q < p.len() && wildcard(p[q]) {
            q += 1;
        }
        if q == p.len() {
            if p.last() != Some(&SPACE)
                || from == self.text.len()
                || q >= 2 && (upper(p[q - 2]) || digit(p[q - 2]))
            {
                return true;
            }
            let Some(space) = (from..self.text.len()).find(|&i| self.text.at(i) == SPACE) else {
                return false;
            };
            self.path.add(space..space + 1);
            return true;
        }
        if q == begin {
            return self.at(q, from);
        }
        self.seek(q, from, true)
    }

    fn seek(&mut self, q: usize, from: usize, explicit: bool) -> bool {
        let p = &self.query.pattern;
        let wanted = p[q];
        let anywhere = p[q - 1] == STAR || separator(wanted);
        if !anywhere && self.query.mixed && lower(wanted) && !separator(p[q - 1]) {
            return false;
        }
        let stop_at_dot = self.query.dotted && !explicit && p[q - 1] != DOT;
        let mut longest = 0;
        for i in from..self.text.len() {
            if self.remaining == 0 {
                return false;
            }
            self.remaining -= 1;
            let ch = self.text.at(i);
            if (explicit || i > from) && occurrence(ch, wanted) {
                let initial = self.text.word(i);
                let upper_ok = !self.query.mixed || !upper(wanted) || upper(ch);
                if initial || (upper_ok && (anywhere || !alphanumeric(wanted))) {
                    let n = self.run(q, i);
                    let middle = p[q - 1] == STAR
                        && !initial
                        && alphanumeric(ch)
                        && !p.get(q + 1).is_some_and(|&c| wildcard(c));
                    if n > longest
                        || (n != 0 && i + n == self.text.len() && p.last() == Some(&SPACE))
                    {
                        if !middle {
                            longest = n;
                        }
                        if self.extend(q, i, n, if middle { 3 } else { 1 }) {
                            return true;
                        }
                    }
                }
            }
            if stop_at_dot && ch == DOT {
                break;
            }
        }
        false
    }

    fn run(&self, q: usize, i: usize) -> usize {
        let p = &self.query.pattern;
        let n = (p.len() - q).min(self.text.len() - i);
        for k in 0..n {
            let c = self.text.at(i + k);
            if !char_equals(c, p[q + k]) {
                // Inside adjacent query digits, a different digit invalidates
                // this run. A non-digit may still separate two numbers.
                if k > 0 && digit(c) && digit(p[q + k]) && digit(p[q + k - 1]) {
                    return 0;
                }
                return k;
            }
        }
        n
    }

    fn at(&mut self, q: usize, i: usize) -> bool {
        let n = self.run(q, i);
        n > 0 && self.extend(q, i, n, 1)
    }

    fn extend(&mut self, q: usize, i: usize, n: usize, min: usize) -> bool {
        let flag = 1u128 << q;
        if self.remaining == 0 || self.dead.get(i).is_some_and(|mask| mask & flag != 0) {
            return false;
        }
        self.remaining -= 1;
        let p = &self.query.pattern;
        // An explicit capital has first choice of a later word with that
        // initial. If that suffix fails, keep the literal run available.
        for k in min..n {
            let wanted = p[q + k];
            if !upper(wanted) || wanted == self.text.at(i + k) {
                continue;
            }
            for next in i + k..self.text.len() {
                if self.remaining == 0 {
                    return false;
                }
                self.remaining -= 1;
                if self.text.word(next) && occurrence(self.text.at(next), wanted) {
                    if self.at(q + k, next) {
                        self.path.add(i..i + k);
                        return true;
                    }
                    break;
                }
            }
        }
        for k in (1..=n).rev() {
            let end = q + k;
            let ok = if end == p.len() || wildcard(p[end]) {
                self.resume(end, i + k)
            } else {
                k >= min && self.seek(end, i + k, false)
            };
            if ok {
                self.path.add(i..i + k);
                return true;
            }
            if k < min || self.remaining == 0 {
                break;
            }
        }
        if i < 4096 {
            if self.dead.is_empty() {
                self.dead.resize(self.text.len().min(4096), 0);
            }
            self.dead[i] |= flag;
        }
        false
    }
}
