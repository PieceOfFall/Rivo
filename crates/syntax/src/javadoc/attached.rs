//! Token boundaries for Java's preceding comment binder. A comment may
//! contain further opening delimiters, including in a Javadoc code sample.
use crate::{JavaText, Unit, java::ranges::breaks};
use std::ops::Range;

pub fn attached_range(
    unit: &Unit,
    src: &str,
    start: usize,
    release: Option<u16>,
) -> Option<Range<usize>> {
    let tokens = unit.java_text();
    let before = tokens.partition_point(|(range, _)| (range.start as usize) < start);
    let mut right = start;
    let mut markdown: Option<Range<usize>> = None;
    for (range, kind) in tokens[..before].iter().rev() {
        let range = range.start as usize..range.end as usize;
        let gap = src.get(range.end..right)?;
        if *kind != JavaText::Comment || !gap.trim().is_empty() {
            break;
        }
        let token = src.get(range.clone())?;
        if token.starts_with("/**") && token != "/**/" && token.ends_with("*/") {
            if release.is_some_and(|n| n >= 23) && markdown.is_some() {
                break;
            }
            return Some(range);
        }
        if token.starts_with("///") {
            match &mut markdown {
                None => markdown = Some(range.clone()),
                Some(previous) if previous.start == right && breaks(gap) == 1 => {
                    previous.start = range.start;
                }
                _ => {}
            }
        }
        right = range.start;
    }
    markdown
}

/// Match AsteriskStripperLexer. Only leaders *after* a line break are
/// consumed, and whitespace following them belongs to the example.
pub fn attached(unit: &Unit, src: &str, start: usize, release: Option<u16>) -> Option<String> {
    let range = attached_range(unit, src, start, release)?;
    let text = src.get(range)?;
    if let Some(comment) = text.strip_prefix("/**") {
        let body = comment.strip_suffix("*/")?;
        let mut out = String::with_capacity(body.len());
        let mut pos = 0;
        if body.contains("{@snippet") {
            for tag in super::inline_tags(body).filter(|t| t.name == "snippet") {
                if let Some((start, code)) = tag.snippet().body() {
                    strip_leaders(&mut out, &body[pos..start]);
                    out.push_str(&super::snippet::injected_text(code));
                    pos = start + code.len();
                }
            }
        }
        strip_leaders(&mut out, &body[pos..]);
        Some(out)
    } else {
        Some(
            text.lines()
                .map(|line| line.trim_start().trim_start_matches("///").trim_start())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}

fn strip_leaders(out: &mut String, part: &str) {
    let mut lines = part.lines();
    out.push_str(lines.next().unwrap_or_default());
    for line in lines {
        let trimmed = line.trim_start();
        out.push('\n');
        out.push_str(if trimmed.starts_with('*') {
            trimmed.trim_start_matches('*')
        } else {
            line
        });
    }
}
