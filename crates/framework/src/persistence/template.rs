//! Interpret mapper syntax only. Conditions are evidence, never evaluated.
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};

static TEST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)\btest\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
static RAW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\{([^{}]+)\}").unwrap());
static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^:([\p{L}_][\w.]*)").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?si)^<(/?)(if|where|when|otherwise|choose|set|trim|foreach|bind|include|script|selectKey)\b(?:[^"'<>]|"[^"]*"|'[^']*')*>"#).unwrap()
});

#[derive(Default)]
pub(super) struct Template {
    pub sql: String,
    pub bound: BTreeSet<String>,
    pub substitutions: BTreeSet<String>,
    pub conditions: BTreeSet<String>,
    pub partial: bool,
}

impl Template {
    pub fn expand(raw: &str) -> Self {
        let mut output = Self::default();
        let mut text = raw;
        while !text.is_empty() {
            let ch = text.chars().next().unwrap();
            if text.starts_with("--") || text.starts_with("/*") {
                text = if text.starts_with("--") {
                    text.split_once('\n').map_or("", |(_, rest)| rest)
                } else {
                    text.split_once("*/").map_or("", |(_, rest)| rest)
                };
                output.sql.push(' ');
                continue;
            }
            if matches!(ch, '\'' | '"' | '`') {
                let end = quote_end(text, ch);
                let quoted = RAW.replace_all(&text[..end], |m: &regex::Captures<'_>| {
                    output.substitutions.insert(m[1].trim().to_owned());
                    output.partial = true;
                    "__rivo_dynamic__"
                });
                output.sql.push_str(&quoted);
                text = &text[end..];
                continue;
            }
            if ch == '<'
                && let Some(c) = TAG.captures(text)
            {
                let raw = c.get(0).unwrap().as_str();
                let closing = !c[1].is_empty();
                if let Some(test) = TEST.captures(raw)
                    && let Some(value) = test.get(1).or_else(|| test.get(2))
                {
                    output.conditions.insert(decode(value.as_str()));
                }
                let word = match (&c[2], closing) {
                    ("where", false) => " WHERE ",
                    ("set", false) => " SET ",
                    ("foreach", false) => " ( ",
                    ("foreach", true) => " ) ",
                    ("include", _) => {
                        output.partial = true;
                        " "
                    }
                    _ => " ",
                };
                output.sql.push_str(word);
                text = &text[raw.len()..];
                continue;
            }
            if (text.starts_with("#{") || text.starts_with("${"))
                && let Some((body, rest)) = text[2..].split_once('}')
            {
                let path = body.split(',').next().unwrap_or("").trim();
                if ch == '#' {
                    output.bound.insert(path.into());
                    output.sql.push_str(" ? ");
                } else {
                    output.substitutions.insert(path.into());
                    output.partial = true;
                    output.sql.push_str(" __rivo_dynamic__ ");
                }
                text = rest;
                continue;
            }
            if text.starts_with("::") {
                output.sql.push_str("::");
                text = &text[2..];
                continue;
            }
            if ch == ':'
                && let Some(c) = NAMED.captures(text)
            {
                output.bound.insert(c[1].to_string());
                output.sql.push('?');
                text = &text[c[0].len()..];
                continue;
            }
            if ch == '?' {
                let n = text[1..].bytes().take_while(u8::is_ascii_digit).count();
                output.bound.insert(text[..1 + n].to_owned());
                output.sql.push('?');
                text = &text[1 + n..];
                continue;
            }
            output.sql.push(ch);
            text = &text[ch.len_utf8()..];
        }
        output.sql = decode(&output.sql);
        output
    }
}
fn quote_end(s: &str, quote: char) -> usize {
    let mut chars = s.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
            continue;
        }
        if c == quote {
            if chars.peek().is_some_and(|(_, c)| *c == quote) {
                chars.next();
                continue;
            }
            return i + 1;
        }
    }
    s.len()
}
fn decode(text: &str) -> String {
    quick_xml::escape::unescape(text).map_or_else(|_| text.to_owned(), |s| s.into_owned())
}
