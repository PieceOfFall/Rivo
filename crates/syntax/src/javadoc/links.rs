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
            Some("") => return None,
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
            let text = super::snippet::injected_text(body);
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
        if tag.name == "value" && trim_doc_lines(tag.body).starts_with('%') {
            // The format specifier is its own lexer token. Bind and
            // highlight the following reference, including in usage search.
            let value = trim_doc_lines(tag.body);
            if let Some(end) = value.find(char::is_whitespace) {
                let offset = tag.body.len() - value.len() + end;
                add(tag.value_start() + offset, &tag.body[offset..], false);
            }
        } else if matches!(tag.name, "link" | "linkplain" | "value" | "inheritDoc") {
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

/// The index stores normalized targets for binding. Diagnostics also need
/// the original spelling and offsets, e.g. for a signature spanning lines.
pub struct SourceLink<'a> {
    pub tag: &'a str,
    pub link: Link<'a>,
    pub raw: &'a str,
    pub qualifier_start: usize,
    /// A '#' without a method name ends the method reference. Names
    /// following it are independent holders, including bare references.
    pub bare_holders: bool,
}

impl DocReference {
    pub fn in_source<'a>(&'a self, text: &'a str) -> Option<SourceLink<'a>> {
        if self.is_java_snippet {
            return None;
        }
        let start = self.start as usize;
        let prefix = text
            .get(..start)?
            .trim_end_matches(|c: char| c.is_whitespace() || c == '*');
        let (_, tag) = prefix.rsplit_once('@')?;
        let tag = super::tag_name(tag);
        let forward = text.get(start..)?;
        let mut link = Link::parse(&self.text)?;
        let raw = if forward.starts_with(link.target) {
            &forward[..link.target.len()]
        } else if link.parameters.is_some() {
            // Whitespace and optional leading '*' were folded by collect().
            let end = forward.find([')', '}'])?;
            forward.get(..=end)?.strip_suffix(')')?;
            &forward[..=end]
        } else {
            return None;
        };
        // JavaDocParser separates a module reference. Java code references
        // exclude the trailing array/ellipsis tokens and URL punctuation.
        let qualifier = link.qualifier.split(':').next()?;
        let qualifier_start = qualifier.find('/').map_or(0, |at| at + 1);
        link.qualifier = qualifier[qualifier_start..]
            .trim_end_matches("[]")
            .trim_end_matches("...");
        let bare_holders = link.member.is_some_and(|name| name.starts_with('<'));
        if link.qualifier.contains('<') || bare_holders || link.member == Some("") {
            // _JavaDocLexer returns to COMMENT_DATA after the outer '>'.
            // Tokens after it are no longer part of the reference.
            link.member = None;
            link.parameters = None;
        } else if link.member.is_none() && (tag == "value" || link.target.ends_with(')')) {
            link = link.bare_member();
        }
        Some(SourceLink {
            tag,
            link,
            raw,
            qualifier_start,
            bare_holders,
        })
    }
}

impl<'a> Link<'a> {
    /// The lexer can leave the signature before the closing parenthesis.
    /// Keep the full text for display but resolve only the parsed prefix.
    pub fn signature(self) -> Option<&'a str> {
        self.parameters.map(|args| parameter_parts(args).0.trim())
    }

    /// PsiDocReferenceHolder also tries a member when an unqualified
    /// reference does not bind to a type or a package.
    pub fn bare_member(self) -> Self {
        let (name, parameters) = self
            .target
            .split_once('(')
            .map_or((self.target, None), |(name, tail)| {
                (name, tail.strip_suffix(')').map(str::trim))
            });
        Self {
            qualifier: "",
            member: Some(name),
            parameters,
            ..self
        }
    }
}

fn value_char(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '.' | '-' | '[' | ']') || crate::java_identifier_start(c)
}

/// _JavaDocLexer in DOC_TAG_VALUE_IN_PAREN, after the comment lexer
/// has handled leading asterisks. BAD_CHARACTER ends parseMethodRef.
fn parameter_parts(args: &str) -> (&str, &str) {
    let mut line_start = false;
    for (at, c) in args.char_indices() {
        match c {
            '\r' | '\n' => line_start = true,
            ' ' | '\t' | '\x0c' => (),
            '*' if line_start => (),
            ',' | '<' | '>' => line_start = false,
            _ if value_char(c) => line_start = false,
            _ => return args.split_at(at),
        }
    }
    (args, "")
}

/// Subsequent value tokens are independent holders. Consume separators
/// by byte length to keep offsets correct for non-ASCII identifiers.
fn remaining_types(mut rest: &str, end: usize) -> impl Iterator<Item = (usize, &str)> {
    std::iter::from_fn(move || {
        loop {
            rest = rest.trim_start_matches(|c| !value_char(c));
            if rest.is_empty() {
                return None;
            }
            let at = end - rest.len();
            let len = rest.find(|c| !value_char(c)).unwrap_or(rest.len());
            let token = &rest[..len];
            rest = &rest[len..];
            let ty = token.split('[').next()?.trim_end_matches("...");
            if !ty.is_empty() && !crate::java_keyword(ty) {
                return Some((at, ty));
            }
        }
    })
}

impl<'a> SourceLink<'a> {
    pub fn member(&self) -> Option<(usize, &'a str)> {
        self.link.member?;
        let index = self.raw.find('#').map_or(0, |i| i + 1);
        let mut name = &self.raw[index..];
        if let Some((_, args)) = name.split_once('(')
            && let Some(args) = args.strip_suffix(')')
        {
            let (_, rest) = parameter_parts(args);
            if !rest.is_empty() {
                name = &name[..name.len() - rest.len() - 1];
            }
        }
        Some((index, name))
    }

    /// JavaDocParser creates a type holder for each parameter, excluding
    /// the optional variable name. visitTypeElement visits the innermost
    /// array component, without recursing into its type arguments.
    pub fn component_types(&self) -> impl Iterator<Item = (usize, &'a str)> {
        let (args, rest, mut offset) = if self.link.parameters.is_some() {
            let args = self
                .raw
                .split_once('(')
                .and_then(|(_, tail)| tail.strip_suffix(')'))
                .unwrap_or_default();
            let offset = self.raw.len().saturating_sub(args.len() + 1);
            let (prefix, rest) = parameter_parts(args);
            (prefix, rest, offset)
        } else if let Some((before, tail)) = self.raw.split_once('<') {
            (
                tail.rsplit_once('>').map_or(tail, |(args, _)| args),
                "",
                before.len() + 1,
            )
        } else {
            ("", "", 0)
        };
        let end = offset + args.len() + rest.len();
        let mut depth = 0usize;
        args.split(move |c| {
            match c {
                '<' => depth += 1,
                '>' => depth = depth.saturating_sub(1),
                ',' => return depth == 0,
                _ => (),
            }
            false
        })
        .filter_map(move |arg| {
            let trimmed = trim_doc_lines(arg);
            let at = offset + arg.len() - trimmed.len();
            offset += arg.len() + 1;
            let mut nesting = 0usize;
            let end = trimmed
                .find(|c: char| {
                    match c {
                        '<' => nesting += 1,
                        '>' => nesting = nesting.saturating_sub(1),
                        '?' => return true,
                        _ if nesting == 0 => return c == '[' || c.is_whitespace(),
                        _ => (),
                    }
                    false
                })
                .unwrap_or(trimmed.len());
            let target = trimmed[..end].trim_end().trim_end_matches("...");
            (!target.is_empty() && !crate::java_keyword(target)).then_some((at, target))
        })
        .chain(remaining_types(rest, end))
    }
}
