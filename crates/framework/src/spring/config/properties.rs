//! Java properties, including continued logical lines, escaped separators,
//! UTF-16 escapes and Spring Boot document separators.
use super::resources::Setting;
use anyhow::{Result, anyhow};
use rivo_core::Budget;
fn space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{c}')
}

fn decode(text: &str) -> Result<String> {
    if !text.contains('\\') {
        return Ok(text.to_owned());
    }
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let c = if c == '\\' {
            match chars.next() {
                Some('u') => {
                    let mut word = 0u16;
                    for _ in 0..4 {
                        let digit = chars
                            .next()
                            .and_then(|ch| ch.to_digit(16))
                            .ok_or_else(|| anyhow!("Invalid Unicode escape"))?;
                        word = (word << 4) | digit as u16;
                    }
                    out.push(word);
                    continue;
                }
                Some('t') => '\t',
                Some('r') => '\r',
                Some('n') => '\n',
                Some('f') => '\u{c}',
                Some(other) => other,
                None => break,
            }
        } else {
            c
        };
        out.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
    Ok(String::from_utf16(&out)?)
}

fn entry(text: &str, line: usize, doc: usize) -> Result<Setting> {
    let mut escaped = false;
    let pos = text
        .find(|c: char| {
            if escaped {
                escaped = false;
                return false;
            }
            escaped = c == '\\';
            c == '=' || c == ':' || space(c)
        })
        .unwrap_or(text.len());
    let tail = text[pos..].trim_start_matches(space);
    let rest = tail
        .strip_prefix(['=', ':'])
        .unwrap_or(tail)
        .trim_start_matches(space);
    Ok(Setting {
        key: decode(&text[..pos])?,
        value: decode(rest)?,
        line,
        doc,
    })
}

pub(in crate::spring) fn parse(input: &str, budget: &Budget) -> Result<Vec<Setting>> {
    let mut output = vec![];
    let mut logical = String::new();
    let mut start = 1;
    let mut doc = 1;
    let mut continued = false;
    for (n, line) in input.lines().enumerate() {
        if n % 128 == 0 {
            budget.check()?;
        }
        let text = line.trim_start_matches(space);
        if !continued {
            if matches!(line, "#---" | "!---") {
                doc += 1;
                continue;
            }
            if text.is_empty() || text.starts_with(['#', '!']) {
                continue;
            }
            start = n + 1;
        }
        continued = text
            .as_bytes()
            .iter()
            .rev()
            .take_while(|c| **c == b'\\')
            .count()
            % 2
            == 1;
        if continued {
            logical.push_str(&text[..text.len() - 1]);
            continue;
        }
        logical.push_str(text);
        output.push(entry(&logical, start, doc)?);
        logical.clear();
    }
    if !logical.is_empty() {
        output.push(entry(&logical, start, doc)?);
    }
    Ok(output)
}
