//! Tokenize just the original HTML fragments. Escaped text, source code
//! and link destinations never get a second chance to introduce markup.
use super::entities;
use std::borrow::Cow;

pub(super) struct Tag<'a> {
    pub name: Cow<'a, str>,
    pub closing: bool,
    attributes: &'a str,
}

impl<'a> Tag<'a> {
    /// The caller consumed '<'. Return the remaining source after '>'.
    pub fn parse(input: &'a str) -> Option<(Self, &'a str)> {
        let closing = input.starts_with('/');
        let text = input.strip_prefix('/').unwrap_or(input);
        if !text.as_bytes().first()?.is_ascii_alphabetic() {
            return None;
        }
        let name_end =
            text.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/' | '<'))?;
        let (raw, rest) = text.split_at(name_end);
        let mut quote = None;
        for (i, byte) in rest.bytes().enumerate() {
            match byte {
                b'\'' | b'"' if quote.is_none() => quote = Some(byte),
                b if Some(b) == quote => quote = None,
                b'<' if quote.is_none() => return None,
                b'>' if quote.is_none() => {
                    let name = if raw.as_bytes().iter().any(u8::is_ascii_uppercase) {
                        Cow::Owned(raw.to_ascii_lowercase())
                    } else {
                        Cow::Borrowed(raw)
                    };
                    return Some((
                        Self {
                            name,
                            closing,
                            attributes: &rest[..i],
                        },
                        &rest[i + 1..],
                    ));
                }
                _ => {}
            }
        }
        None
    }

    pub fn attribute(&self, target: &str) -> Option<Cow<'a, str>> {
        let mut rest = self.attributes.trim_start();
        while !rest.is_empty() {
            let end = rest
                .find(|c: char| c == '=' || c.is_ascii_whitespace())
                .unwrap_or(rest.len());
            let key = &rest[..end];
            rest = rest[end..].trim_start();
            let mut value = "";
            if let Some(rhs) = rest.strip_prefix('=') {
                let rhs = rhs.trim_start();
                if let Some(delimiter @ ('\'' | '"')) = rhs.chars().next() {
                    (value, rest) = rhs[1..].split_once(delimiter)?;
                } else {
                    (value, rest) = rhs.split_once(char::is_whitespace).unwrap_or((rhs, ""));
                }
                rest = rest.trim_start();
            }
            if key.eq_ignore_ascii_case(target) {
                return Some(entities::decode(value));
            }
        }
        None
    }
}
