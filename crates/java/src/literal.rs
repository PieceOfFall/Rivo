//! Decode a Java literal *token* after the parser has established its kind.
//! Annotation values and constant initializers use the same escape rules.
//! A text block strips incidental whitespace before processing escapes.
use std::{iter::Peekable, str::EncodeUtf16};

pub fn java_string_literal(token: &str) -> Option<String> {
    if token.starts_with("\"\"\"") {
        let text = block_content(token)?;
        return decode(&text);
    }
    let body = token.strip_prefix('"')?.strip_suffix('"')?;
    decode(body)
}

pub(crate) fn java_character_literal(token: &str) -> Option<char> {
    let body = token.strip_prefix('\'')?.strip_suffix('\'')?;
    let value = decode(body)?;
    if value.encode_utf16().count() != 1 {
        return None;
    }
    value.chars().next()
}

fn whitespace(c: char) -> bool {
    // java.lang.Character.isWhitespace excludes non-breaking spaces.
    matches!(c, '\u{1c}'..='\u{1f}')
        || (c.is_whitespace() && !matches!(c, '\u{85}' | '\u{a0}' | '\u{2007}' | '\u{202f}'))
}

fn block_content(token: &str) -> Option<String> {
    let raw = token.strip_prefix("\"\"\"")?.strip_suffix("\"\"\"")?;
    let normalized;
    let raw = if raw.contains('\r') {
        normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        normalized.as_str()
    } else {
        raw
    };
    let (opener, body) = raw.split_once('\n')?;
    if !opener.chars().all(|c| matches!(c, ' ' | '\t' | '\x0c')) {
        return None;
    }
    // The final line contributes even when it is otherwise empty.
    let leading = |s: &str| s.chars().take_while(|&c| whitespace(c)).count();
    let mut lines = body.split('\n').rev();
    let mut indent = leading(lines.next()?);
    for line in lines {
        if indent == 0 {
            break;
        }
        if !line.trim_start_matches(whitespace).is_empty() {
            indent = indent.min(leading(line));
        }
    }
    let mut content = String::with_capacity(body.len());
    for (i, line) in body.split('\n').enumerate() {
        if i != 0 {
            content.push('\n');
        }
        let start = line
            .char_indices()
            .nth(indent)
            .map_or(line.len(), |(pos, _)| pos);
        content.push_str(trim_end(&line[start..]));
    }
    Some(content)
}

/// PsiLiteralUtil also removes whitespace written as an unescaped Unicode
/// escape at the end of a line. A trailing \s is preserved for decoding.
fn trim_end(mut line: &str) -> &str {
    loop {
        line = line.trim_end_matches(whitespace);
        let Some((prefix, value)) = trailing_unicode(line) else {
            return line;
        };
        if !whitespace(value) {
            return line;
        }
        let mut before = prefix;
        let mut escaped = false;
        loop {
            if let Some(prev) = before.strip_suffix('\\') {
                before = prev;
            } else if let Some((prev, '\\')) = trailing_unicode(before) {
                before = prev;
            } else {
                break;
            }
            escaped = !escaped;
        }
        if escaped {
            return line;
        }
        line = prefix;
    }
}

fn trailing_unicode(line: &str) -> Option<(&str, char)> {
    let start = line.len().checked_sub(4)?;
    let digits = line.get(start..)?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let prefix = line[..start]
        .strip_suffix('u')?
        .trim_end_matches('u')
        .strip_suffix('\\')?;
    Some((
        prefix,
        char::from_u32(u32::from_str_radix(digits, 16).ok()?)?,
    ))
}

type Units<'a> = Peekable<EncodeUtf16<'a>>;

fn unicode(units: &mut Units<'_>) -> Option<u16> {
    while units.next_if_eq(&(b'u' as u16)).is_some() {}
    let mut n = 0;
    for _ in 0..4 {
        n = n * 16 + char::from_u32(u32::from(units.next()?))?.to_digit(16)? as u16;
    }
    Some(n)
}

fn decode(body: &str) -> Option<String> {
    if !body.contains('\\') {
        return Some(body.to_owned());
    }
    let mut result = Vec::new();
    let mut units = body.encode_utf16().peekable();
    while let Some(unit) = units.next() {
        if unit != 92 {
            result.push(unit);
            continue;
        }
        let mut code = char::from_u32(u32::from(units.next()?))?;
        if code == 'u' {
            let value = unicode(&mut units)?;
            if value != 92 {
                result.push(value);
                continue;
            }
            // A Unicode escape for '\' can itself introduce an escape.
            code = char::from_u32(u32::from(units.next()?))?;
            if code == '\\' && units.next_if_eq(&(b'u' as u16)).is_some() {
                code = char::from_u32(u32::from(unicode(&mut units)?))?;
                if code.is_ascii_digit() {
                    return None;
                }
            }
        }
        result.push(match code {
            'b' => 8,
            't' => 9,
            'n' => 10,
            'f' => 12,
            'r' => 13,
            's' => 32,
            '\'' | '"' | '\\' => code as u16,
            '\n' => continue,
            '0'..='7' => {
                let mut value = code as u16 - 48;
                let remaining = if value <= 3 { 2 } else { 1 };
                for _ in 0..remaining {
                    let Some(n) = units.next_if(|u| (48..=55).contains(u)) else {
                        break;
                    };
                    value = value * 8 + n - 48;
                }
                value
            }
            _ => return None,
        });
    }
    String::from_utf16(&result).ok()
}

#[cfg(test)]
mod tests {
    use super::{java_character_literal, java_string_literal};

    #[test]
    fn java_escapes_are_not_json_escapes() {
        for (source, expected) in [
            (r#""\103lass""#, "Class"),
            (r#""\400""#, " 0"),
            (r#""\u005cn""#, "\n"),
            (r#""\u005c\u006e""#, "\n"),
            (r#""\uD83D\uDE03""#, "😃"),
            (r#""\\u006e""#, "\\u006e"),
            (r#""\s""#, " "),
        ] {
            assert_eq!(
                java_string_literal(source).as_deref(),
                Some(expected),
                "{source}"
            );
        }
        assert_eq!(java_string_literal(r#""\u00ZZ""#), None);
        assert_eq!(java_character_literal(r"'\123'"), Some('S'));
        assert_eq!(java_character_literal("'😃'"), None);
    }

    #[test]
    fn incidental_indentation_is_stripped_before_escapes() {
        let block = "\"\"\"\r\n    first\\\r\n    second\\s  \r\n    last\\u0020\r\n  \"\"\"";
        assert_eq!(
            java_string_literal(block).as_deref(),
            Some("  first  second \n  last\n")
        );
        assert_eq!(java_string_literal("\"\"\"invalid\"\"\""), None);
    }
}
