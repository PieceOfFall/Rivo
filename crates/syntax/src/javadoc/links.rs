//! Keep just the unbound reference text. Names in labels and examples are
//! not references. Binding happens against the current snapshot.
use super::{block_tags, inline_tags, trim_doc_lines};
use crate::parse::Extractor;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use tree_sitter::Node;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocReference {
    pub start: u32,
    pub context: Option<u32>,
    pub text: Box<str>,
    pub is_java_snippet: bool,
}

/// A missing parameter list and an explicitly empty list have different
/// resolution rules. Keep the spelling separate from the optional label.
#[derive(Debug, Clone, Copy)]
pub struct Link<'a> {
    pub target: &'a str,
    pub qualifier: &'a str,
    pub member: Option<&'a str>,
    pub parameters: Option<&'a str>,
    pub label: Option<&'a str>,
}

impl<'a> Link<'a> {
    pub fn parse(input: &'a str) -> Option<Self> {
        let text = input.trim();
        if text.is_empty() || text.starts_with(['<', '"', '{']) {
            return None;
        }
        let mut nesting = 0usize;
        let end = text
            .find(|ch: char| {
                match ch {
                    '(' | '<' => nesting += 1,
                    ')' | '>' => nesting = nesting.saturating_sub(1),
                    _ => return ch.is_whitespace() && nesting == 0,
                }
                false
            })
            .unwrap_or(text.len());
        let target = &text[..end];
        let rest = text[end..].trim();
        let label = (!rest.is_empty()).then_some(rest);
        let (qualifier, tail) = target
            .split_once('#')
            .map_or((target, None), |(q, t)| (q, Some(t)));
        let (member, parameters) = match tail {
            Some(t) if t.is_empty() => return None,
            Some(t) => match t.split_once('(') {
                Some((m, p)) => (Some(m), Some(p.strip_suffix(')')?.trim())),
                None => (Some(t), None),
            },
            None => (None, None),
        };
        Some(Self {
            target,
            qualifier,
            member,
            parameters,
            label,
        })
    }
}

pub(crate) fn collect(x: &mut Extractor<'_>, node: Node<'_>, owner: Option<u32>) {
    let Some(raw) = x
        .text(node)
        .strip_prefix("/**")
        .and_then(|t| t.strip_suffix("*/"))
    else {
        return;
    };
    if !raw.contains('@') {
        return;
    }
    let first = x.unit.doc_references.len();
    let mut add = |start: usize, body: &str, snippet: bool| {
        let trimmed = trim_doc_lines(body);
        let leading = body.len() - trimmed.len();
        if snippet {
            let mut lines = trimmed.lines();
            let mut text = lines.next().unwrap_or_default().to_owned();
            for line in lines {
                text.push('\n');
                let rest = line.trim_start();
                text.push_str(rest.strip_prefix('*').unwrap_or(line));
            }
            if !text.is_empty() {
                x.unit.doc_references.push(DocReference {
                    context: owner,
                    start: (node.start_byte() + 3 + start + leading) as u32,
                    text: text.into_boxed_str(),
                    is_java_snippet: true,
                });
            }
            return;
        }
        let normalized = if trimmed.contains('\n') {
            Cow::Owned(
                trimmed
                    .lines()
                    .map(|s| s.trim_start().trim_start_matches('*').trim())
                    .collect::<Vec<_>>()
                    .join(" "),
            )
        } else {
            Cow::Borrowed(trimmed)
        };
        if let Some(link) = Link::parse(&normalized) {
            x.unit.doc_references.push(DocReference {
                start: (node.start_byte() + 3 + start + leading) as u32,
                context: owner,
                text: link.target.into(),
                is_java_snippet: false,
            });
        }
    };
    for tag in inline_tags(raw) {
        if matches!(tag.name, "link" | "linkplain" | "value" | "inheritDoc") {
            add(tag.value_start(), tag.body, false);
        } else if tag.name == "snippet"
            && let Some((start, body)) = tag.snippet().java_body()
        {
            add(start, body, true);
        }
    }
    for tag in block_tags(raw) {
        if matches!(
            tag.name,
            "see" | "throws" | "exception" | "provides" | "uses"
        ) {
            add(tag.start + 1 + tag.name.len(), tag.body, false);
        }
    }
    if x.unit.doc_references.len() > first {
        let start = x.at(node);
        x.pending_doc = Some((start.line, start.column, first));
    }
}
