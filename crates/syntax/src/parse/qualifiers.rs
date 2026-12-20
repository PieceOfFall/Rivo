//! A restricted view for an SDK source paired with compiled methods.
//! A name filters entire method bodies, never individual expressions.
//! Preserve anything that can contribute a stub (JavaLightStubBuilder),
//! and check the actual syntax of every omitted range before using it.
use super::{Budget, Lang, Result, Tree, parse_once};

struct Body {
    start: usize,
    depth: usize,
    keep: bool,
    creation: bool,
    arguments: bool,
}

impl Body {
    fn visit(&mut self, token: &[u8]) {
        match token {
            b"@" | b"->" | b"::" | b"class" | b"enum" | b"record" | b"interface" => {
                self.keep = true
            }
            b"new" => self.creation = true,
            b"(" if self.creation => self.arguments = true,
            b"{" => self.keep |= self.arguments,
            b";" => {
                self.creation = false;
                self.arguments = false;
            }
            _ => {}
        }
    }
}

// Only punctuation and a handful of ASCII keywords matter here. All
// potential false positives (including enum constants) are checked below.
fn candidates(text: &str, name: Option<&str>, budget: &Budget) -> Result<Vec<(usize, usize)>> {
    let bytes = text.as_bytes();
    let mut ranges = vec![];
    let mut pos = 0;
    let mut check = 0;
    let mut depth = 0usize;
    let mut body: Option<Body> = None;
    let mut after_params = false;
    let mut throws = false;
    let mut type_header = false;
    while pos < bytes.len() {
        if pos >= check {
            budget.check()?;
            check = pos + 8192;
        }
        let start = pos;
        let ch = bytes[pos];
        pos += 1;
        match ch {
            b' ' | b'\t' | b'\r' | b'\n' | 12 => continue,
            b'/' if bytes.get(pos) == Some(&b'/') => {
                pos += text[pos..].find(['\n', '\r']).unwrap_or(bytes.len() - pos);
                continue;
            }
            b'/' if bytes.get(pos) == Some(&b'*') => {
                let Some(end) = text[pos + 1..].find("*/") else {
                    return Ok(vec![]);
                };
                pos += end + 3;
                continue;
            }
            b'"' | b'\'' => loop {
                match bytes.get(pos) {
                    Some(&quote) if quote == ch => {
                        pos += 1;
                        break;
                    }
                    Some(b'\\') => pos += 2,
                    Some(b'\r' | b'\n') | None => return Ok(vec![]),
                    _ => pos += 1,
                }
            },
            b'-' if bytes.get(pos) == Some(&b'>') => pos += 1,
            b':' if bytes.get(pos) == Some(&b':') => pos += 1,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' => {
                while bytes
                    .get(pos)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
                {
                    pos += 1;
                }
            }
            _ => {}
        }
        let token = &bytes[start..pos];
        if let Some(active) = &mut body {
            active.visit(token);
        }
        match token {
            b"{" => {
                if body.is_none() && !type_header && (after_params || throws) {
                    body = Some(Body {
                        start,
                        depth,
                        keep: false,
                        creation: false,
                        arguments: false,
                    });
                }
                depth += 1;
            }
            b"}" => {
                let Some(parent) = depth.checked_sub(1) else {
                    return Ok(vec![]);
                };
                depth = parent;
                if body.as_ref().is_some_and(|b| b.depth == depth)
                    && let Some(done) = body.take()
                    && !done.keep
                    && start - done.start > 8
                    && name.is_none_or(|n| !text[done.start..start].contains(n))
                {
                    ranges.push((done.start, start));
                }
            }
            _ => {}
        }
        match token {
            b"{" | b"}" | b";" => {
                type_header = false;
                throws = false;
            }
            b"new" | b"class" | b"interface" | b"enum" | b"record" => type_header = true,
            b"throws" if after_params => throws = true,
            _ => {}
        }
        after_params = token == b")";
    }
    if depth != 0 {
        ranges.clear();
    }
    Ok(ranges)
}

pub(super) fn tree(text: &str, name: Option<&str>, budget: &Budget) -> Result<Option<Tree>> {
    if name.is_some_and(str::is_empty) || text.contains("\\u") || text.contains("\"\"\"") {
        return Ok(None);
    }
    let ranges = candidates(text, name, budget)?;
    if ranges.is_empty() {
        return Ok(None);
    }
    let mut input = text.as_bytes().to_vec();
    for &(open, close) in &ranges {
        for b in &mut input[open + 1..close] {
            if !matches!(*b, b'\r' | b'\n') {
                *b = b' ';
            }
        }
    }
    let tree = parse_once(Lang::Java, std::str::from_utf8(&input)?, budget)?;
    let root = tree.root_node();
    if root.has_error() {
        return Ok(None);
    }
    for (open, close) in ranges {
        budget.check()?;
        let Some(block) = root.descendant_for_byte_range(open, close + 1) else {
            return Ok(None);
        };
        if block.byte_range() != (open..close + 1)
            || !matches!(block.kind(), "block" | "constructor_body")
            || !block.parent().is_some_and(|p| {
                matches!(p.kind(), "method_declaration" | "constructor_declaration")
            })
        {
            return Ok(None);
        }
    }
    Ok(Some(tree))
}
