//! Translate Java Pattern escapes with rules scoped to their original groups.
//! Do not reinterpret quoted literals or escaped backslashes as flag changes.
use std::borrow::Cow;

pub(super) struct Translated<'a> {
    pub expression: Cow<'a, str>,
    pub line_anchor: bool,
}

pub(super) fn translate(expr: &str) -> Translated<'_> {
    if !expr.contains(['\\', '^', '$', '(']) {
        return Translated {
            expression: expr.into(),
            line_anchor: false,
        };
    }
    let mut out = String::with_capacity(expr.len());
    let mut rest = expr;
    let mut class = 0_usize;
    let mut unicode = false;
    let mut flags = vec![];
    let mut line_anchor = false;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '[' => class += 1,
            ']' => class = class.saturating_sub(1),
            '(' if class == 0 => {
                let saved = unicode;
                if let Some((after, group)) = read_flags(rest, &mut out, &mut unicode) {
                    if group {
                        flags.push(saved);
                    }
                    rest = after;
                    continue;
                }
                flags.push(saved);
            }
            ')' if class == 0 => unicode = flags.pop().unwrap_or_default(),
            '^' | '$' if class == 0 => line_anchor = true,
            '\\' => {
                if let Some(quoted) = rest.strip_prefix('Q') {
                    let (literal, after) = quoted.split_once(r"\E").unwrap_or((quoted, ""));
                    out.push_str(&regex::escape(literal));
                    rest = after;
                    continue;
                }
                if let Some(code) = rest.chars().next() {
                    rest = &rest[code.len_utf8()..];
                    if code == 'Z' && class == 0 {
                        line_anchor = true;
                    }
                    escape(code, unicode, class > 0, &mut out);
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    Translated {
        expression: out.into(),
        line_anchor,
    }
}

/// In Java U enables Unicode character classes. In regex it reverses greediness.
fn read_flags<'a>(rest: &'a str, out: &mut String, unicode: &mut bool) -> Option<(&'a str, bool)> {
    let flags = rest.strip_prefix('?')?;
    let (i, term) = flags
        .char_indices()
        .find(|(_, c)| !matches!(c, 'i' | 'd' | 'm' | 's' | 'u' | 'x' | 'U' | '-'))?;
    if i == 0 || !matches!(term, ':' | ')') || !flags[..i].contains('U') {
        return None;
    }
    let mut enabled = true;
    let mut kept = String::new();
    for c in flags[..i].chars() {
        match c {
            'U' => *unicode = enabled,
            '-' => {
                enabled = false;
                kept.push(c);
            }
            _ => kept.push(c),
        }
    }
    let other = kept.trim_end_matches('-');
    if term == ':' || !other.is_empty() {
        out.push_str("(?");
        out.push_str(other);
        out.push(term);
    }
    Some((&flags[i + 1..], term == ':'))
}

fn escape(c: char, unicode: bool, class: bool, out: &mut String) {
    let translation = match c {
        'R' if !class => r"(?:\r\n|[\n\x0B\x0C\r\u{0085}\u{2028}\u{2029}])",
        'h' => r"[\t \u{a0}\u{1680}\u{180e}\u{2000}-\u{200a}\u{202f}\u{205f}\u{3000}]",
        'H' => r"[^\t \u{a0}\u{1680}\u{180e}\u{2000}-\u{200a}\u{202f}\u{205f}\u{3000}]",
        'v' => r"[\n\x0B\x0C\r\u{0085}\u{2028}\u{2029}]",
        'V' => r"[^\n\x0B\x0C\r\u{0085}\u{2028}\u{2029}]",
        'Z' if !class => r"(?=\n?\z)",
        'b' if class => r"\x08",
        'b' if !unicode => r"(?-u:\b)",
        'B' if !unicode && !class => r"(?-u:\B)",
        'w' if !unicode => r"[A-Za-z0-9_]",
        'W' if !unicode => r"[^A-Za-z0-9_]",
        'd' if !unicode => r"[0-9]",
        'D' if !unicode => r"[^0-9]",
        's' if !unicode => r"[\x09-\x0d ]",
        'S' if !unicode => r"[^\x09-\x0d ]",
        _ => {
            out.push('\\');
            out.push(c);
            return;
        }
    };
    out.push_str(translation);
}
