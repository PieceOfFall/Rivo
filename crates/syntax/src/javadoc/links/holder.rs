//! Token boundaries for the two Javadoc type contexts. A broken token
//! closes the lazy Java type fragment, but the comment lexer continues.
use super::{Link, SourceLink};
use anyhow::Result;

#[derive(Clone, Copy, Debug)]
pub enum DocTypeIssue {
    BadCharacter,
    Identifier,
    /// Nested parameter lists can each end at the same offset.
    Separator(usize),
    Void,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Parameters,
    Class,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Token {
    Word,
    Wildcard,
    Open,
    Close,
    Comma,
    Space,
    Bad,
}

fn value_char(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '.' | '-') || crate::java_identifier_start(c)
}

fn tokens(input: &str, mode: Mode) -> impl Iterator<Item = (usize, Token, &str)> {
    let mut rest = input;
    let mut line_start = false;
    std::iter::from_fn(move || {
        let at = input.len() - rest.len();
        let c = rest.chars().next()?;
        let mut len = c.len_utf8();
        let parens = mode == Mode::Parameters;
        let kind = match c {
            '\r' | '\n' => {
                line_start = true;
                Token::Space
            }
            ' ' | '\t' | '\x0c' => Token::Space,
            '*' if line_start => Token::Space,
            '<' => Token::Open,
            '>' => Token::Close,
            ',' => Token::Comma,
            '?' if !parens => Token::Wildcard,
            '[' | ']' if parens => Token::Word,
            _ if crate::java_identifier_start(c) || parens && value_char(c) => {
                len = rest.find(|ch| !value_char(ch)).unwrap_or(rest.len());
                Token::Word
            }
            _ => Token::Bad,
        };
        if kind != Token::Space {
            line_start = false;
        }
        let token = &rest[..len];
        rest = &rest[len..];
        Some((at, kind, token))
    })
}

/// The outer '>' ends the class holder, even when a later label contains
/// another generic signature. Leave the unconsumed text for the provider.
pub(super) fn class_holder(input: &str) -> &str {
    let Some(open) = input.find('<') else {
        return input;
    };
    let mut depth = 0usize;
    for (at, kind, _) in tokens(&input[open..], Mode::Class) {
        match kind {
            Token::Open => depth += 1,
            Token::Close => {
                depth -= 1;
                if depth == 0 {
                    return &input[..open + at + 1];
                }
            }
            Token::Bad => return &input[..open + at],
            _ => (),
        }
    }
    input
}

pub(super) fn parameter_parts(args: &str) -> (&str, &str) {
    let end = tokens(args, Mode::Parameters)
        .find(|(_, kind, _)| *kind == Token::Bad)
        .map_or(args.len(), |(at, _, _)| at);
    args.split_at(end)
}

/// Value tokens beyond a broken signature are independent holders.
pub(super) fn remaining_types(rest: &str, end: usize) -> impl Iterator<Item = (usize, &str)> {
    let start = end - rest.len();
    tokens(rest, Mode::Parameters).filter_map(move |(at, kind, token)| {
        let ty = token.trim_end_matches("...");
        (kind == Token::Word && !matches!(ty, "" | "[" | "]") && !crate::java_keyword(ty))
            .then_some((start + at, ty))
    })
}

impl<'a> Link<'a> {
    pub fn class_holder(self) -> &'a str {
        class_holder(self.qualifier)
    }

    /// JavaDocInfoGenerator collects data elements after the reference.
    /// The method lacks a right parenthesis in this case, so it cannot be
    /// a navigation target. Spaces inside its parameter list are skipped.
    pub fn interrupted_label(self, inline: bool) -> Option<String> {
        let (_, rest) = parameter_parts(self.parameters?);
        if rest.is_empty() {
            return None;
        }
        let mut label = String::new();
        for (_, kind, token) in tokens(rest, Mode::Parameters) {
            if kind != Token::Space && (inline || kind != Token::Bad) {
                label.push_str(token);
            }
        }
        label.push(')');
        if let Some(tail) = self.label {
            label.push_str(tail);
        }
        Some(label)
    }
}

impl SourceLink<'_> {
    /// Visit syntax errors independently of the JavadocReference tool.
    /// Track unfinished parameter lists iteratively. Each outer list has
    /// already consumed a type when the parser enters a nested list.
    pub fn visit_type_issues(
        &self,
        mut emit: impl FnMut(usize, DocTypeIssue) -> Result<()>,
    ) -> Result<()> {
        let (offset, input, mode) = if self.link.parameters.is_some()
            && let Some((head, tail)) = self.raw.split_once('(')
            && let Some(args) = tail.strip_suffix(')')
        {
            (head.len() + 1, args, Mode::Parameters)
        } else if self.link.qualifier.contains('<') {
            let qualifier = self.raw.split('#').next().unwrap_or(self.raw);
            let Some(open) = qualifier.find('<') else {
                return Ok(());
            };
            (open, &qualifier[open..], Mode::Class)
        } else {
            if self.link.qualifier == "void" {
                emit(self.qualifier_start, DocTypeIssue::Void)?;
            }
            return Ok(());
        };
        let mut depth = 0usize;
        // parseJavadocReference enables diamonds. The first comma in a
        // reference parameter list clears that flag for subsequent types
        // and their descendants, until the list closes. parseJavadocType
        // does not enable it in the first place.
        let mut after_comma = None;
        let mut want_type = true;
        let mut end = offset;
        let mut in_holder = true;
        for (at, kind, token) in tokens(input, mode) {
            let start = offset + at;
            if kind == Token::Bad {
                emit(start, DocTypeIssue::BadCharacter)?;
                in_holder = false;
            }
            if !in_holder || kind == Token::Space {
                continue;
            }
            match kind {
                Token::Open => {
                    depth += 1;
                    want_type = true;
                }
                Token::Close | Token::Comma => {
                    let diamond =
                        mode == Mode::Class && kind == Token::Close && after_comma.is_none();
                    if depth != 0 && want_type && !diamond {
                        emit(end, DocTypeIssue::Identifier)?;
                    }
                    if kind == Token::Close {
                        if after_comma == Some(depth) {
                            after_comma = None;
                        }
                        depth = depth.saturating_sub(1);
                        if mode == Mode::Class && depth == 0 {
                            break;
                        }
                    } else if depth != 0 {
                        after_comma.get_or_insert(depth);
                    }
                    want_type = kind == Token::Comma;
                }
                Token::Wildcard => want_type = false,
                Token::Word if matches!(token, "[" | "]") => (),
                Token::Word if matches!(token, "super" | "extends") => want_type = true,
                Token::Word => {
                    if depth > 0 && !want_type {
                        // ReferenceParser expects a delimiter here. The
                        // fragment parser swallows the remaining tokens.
                        in_holder = false;
                        continue;
                    }
                    if want_type && token == "void" {
                        emit(start, DocTypeIssue::Void)?;
                    }
                    want_type = false;
                }
                Token::Space | Token::Bad => unreachable!(),
            }
            end = start + token.len();
        }
        if depth > 0 && want_type {
            emit(end, DocTypeIssue::Identifier)?;
        }
        for level in 0..depth {
            emit(end, DocTypeIssue::Separator(level))?;
        }
        Ok(())
    }
}
