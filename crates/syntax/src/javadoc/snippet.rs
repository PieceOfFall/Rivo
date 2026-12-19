//! The snippet header belongs to the doc tag. Only the content following
//! its colon is part of the injected language.
use super::InlineTag;

fn trim_prefix(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || c == '*')
}

pub struct Snippet<'a> {
    rest: &'a str,
    end: usize,
}

impl<'a> InlineTag<'a> {
    pub fn snippet(self) -> Snippet<'a> {
        Snippet {
            rest: trim_prefix(self.body),
            end: self.value_start() + self.body.len(),
        }
    }
}

impl<'a> Snippet<'a> {
    /// Name, unquoted value, and offset of the value including an optional
    /// opening quote. File diagnostics need the offset in the original text.
    pub fn attribute(&mut self) -> Option<(&'a str, &'a str, usize)> {
        while !self.rest.is_empty() && !self.rest.starts_with(':') {
            let key = self
                .rest
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .next()?;
            if key.is_empty() {
                return None;
            }
            self.rest = trim_prefix(&self.rest[key.len()..]);
            let Some(after) = self.rest.strip_prefix('=') else {
                continue;
            };
            self.rest = trim_prefix(after);
            let at = self.end - self.rest.len();
            let value = if let Some(quote @ ('\'' | '"')) = self.rest.chars().next() {
                let (value, tail) = self.rest[1..].split_once(quote)?;
                self.rest = trim_prefix(tail);
                value
            } else {
                let len = self
                    .rest
                    .find(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '$')
                    .unwrap_or(self.rest.len());
                if len == 0 {
                    return None;
                }
                let value = &self.rest[..len];
                self.rest = trim_prefix(&self.rest[len..]);
                value
            };
            return Some((key, value, at));
        }
        None
    }

    pub fn java_body(mut self) -> Option<(usize, &'a str)> {
        while let Some((key, value, _)) = self.attribute() {
            if key == "lang" && !value.eq_ignore_ascii_case("java") {
                return None;
            }
        }
        let body = self.rest.strip_prefix(':')?;
        Some((self.end - body.len(), body))
    }
}
