//! Top-level Java documentation tags. Offsets are relative to the supplied
//! text, so callers can keep the original source and its UTF-16 locations.
mod attached;
pub use attached::{attached, attached_range};
mod links;
mod snippet;
pub(crate) use links::collect;
pub use links::{DocReference, DocTypeIssue, Link, SourceLink};
pub use snippet::{Snippet, snippet_file};

#[derive(Clone, Copy, Debug)]
pub struct InlineTag<'a> {
    pub start: usize,
    pub name: &'a str,
    pub body: &'a str,
    pub end: usize,
    pub closed: bool,
}

impl InlineTag<'_> {
    pub fn value_start(self) -> usize {
        self.start + 2 + self.name.len()
    }
}

/// Tag names are case sensitive. The caller has consumed the at sign.
pub fn tag_name(input: &str) -> &str {
    let end = input
        .find(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.' | ':' | '$'))
        .unwrap_or(input.len());
    &input[..end]
}

/// Walk complete elements instead of matching substrings inside literal
/// text. The brace counter is iterative even for deeply nested examples.
pub fn inline_tags(input: &str) -> impl Iterator<Item = InlineTag<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let start = at + input[at..].find("{@")?;
            at = start + 2;
            let name = tag_name(&input[at..]);
            if name.is_empty() {
                continue;
            }
            at += name.len();
            let body_start = at;
            let mut depth = 1;
            let mut close = input.len();
            for (rel, ch) in input[at..].bytes().enumerate() {
                match ch {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            close = at + rel;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let closed = close < input.len();
            at = close + usize::from(closed);
            return Some(InlineTag {
                start,
                name,
                body: &input[body_start..close],
                end: at,
                closed,
            });
        }
    })
}

/// A block tag owns all continuation lines up to the next top-level tag.
#[derive(Clone, Copy, Debug)]
pub struct BlockTag<'a> {
    pub start: usize,
    pub name: &'a str,
    pub body: &'a str,
}

impl<'a> BlockTag<'a> {
    /// Source offset and text of the first token, ignoring line prefixes.
    pub fn value(self) -> (usize, &'a str) {
        let value = trim_doc_lines(self.body);
        (
            self.start + 1 + self.name.len() + (self.body.len() - value.len()),
            value,
        )
    }
}

/// Skip indentation and the optional leading asterisks on continuation lines.
pub fn trim_doc_lines(mut input: &str) -> &str {
    loop {
        input = input.trim_start_matches([' ', '\t', '\r', '\x0c']);
        let Some(next) = input.strip_prefix('\n') else {
            return input;
        };
        input = next.trim_start_matches([' ', '\t']).trim_start_matches('*');
    }
}

pub fn block_tags(input: &str) -> impl Iterator<Item = BlockTag<'_>> {
    let mut inline = inline_tags(input).peekable();
    let mut offset = 0;
    let mut starts = input
        .split_inclusive('\n')
        .filter_map(move |line| {
            let line_start = offset;
            offset += line.len();
            let text = line.trim_start().trim_start_matches('*').trim_start();
            let raw = text.strip_prefix('@')?;
            let start = offset - text.len();
            while inline.next_if(|tag| tag.end <= start).is_some() {}
            if inline.peek().is_some_and(|tag| tag.start < start) {
                return None;
            }
            let name = tag_name(raw);
            (!name.is_empty()).then_some((line_start, start, name))
        })
        .peekable();
    std::iter::from_fn(move || {
        let (_, start, name) = starts.next()?;
        let end = starts.peek().map_or(input.len(), |next| next.0);
        Some(BlockTag {
            start,
            name,
            body: &input[start + 1 + name.len()..end],
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{block_tags, inline_tags};

    #[test]
    fn only_top_level_at_signs_begin_block_tags() {
        let doc = "例 {@code {\n * @return ignored\n * }}\r\n * @param\n *     x description\n * @a$bc hello";
        let tags = block_tags(doc).collect::<Vec<_>>();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].name, "param");
        let (start, body) = tags[0].value();
        assert_eq!(start, doc.find("x desc").unwrap());
        assert_eq!(body, "x description\n");
        assert_eq!(tags[1].name, "a$bc");
    }
    #[test]
    fn literal_braces_and_unclosed_tags_do_not_rescan_nested_text() {
        let s = "例 {@code new X() { {@literal a} }} {@snippet : if (ok) { go(); } } {@link A";
        let tags = inline_tags(s).collect::<Vec<_>>();
        assert_eq!(tags.len(), 3);
        assert_eq!(tags[0].body, " new X() { {@literal a} }");
        assert_eq!(
            &s[tags[1].start..tags[1].end],
            "{@snippet : if (ok) { go(); } }"
        );
        assert_eq!(&s[tags[1].value_start()..tags[1].end - 1], tags[1].body);
        assert_eq!(tags[2].body, " A");
        assert!(!tags[2].closed);
    }
}
