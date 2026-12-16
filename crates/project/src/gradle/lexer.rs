//! Read the literal portion of both Groovy and Kotlin build DSLs. Comments
//! and quoted strings are opaque tokens, and interpolation is never executed.
use anyhow::{Result, ensure};
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Token<'a> {
    Word(&'a str),
    Text(&'a str),
    Punct(char),
    Break,
}
impl<'a> Token<'a> {
    pub fn string(self) -> Option<&'a str> {
        if let Token::Text(value) = self {
            Some(value)
        } else {
            None
        }
    }
    pub fn word(self) -> Option<&'a str> {
        if let Token::Word(value) = self {
            Some(value)
        } else {
            None
        }
    }
}

pub fn tokens(mut input: &str) -> Result<Vec<Token<'_>>> {
    let mut out = Vec::new();
    while let Some(ch) = input.chars().next() {
        ensure!(out.len() < 250_000, "Gradle script exceeds token budget");
        if input.starts_with("//") {
            input = input.split_once('\n').map_or("", |(_, rest)| rest);
            out.push(Token::Break);
            continue;
        }
        if input.starts_with("/*") {
            input = input.split_once("*/").map_or("", |(_, tail)| tail);
            continue;
        }
        if ch == '\'' || ch == '"' {
            let quote = if input.starts_with("\"\"\"") || input.starts_with("'''") {
                &input[..3]
            } else {
                &input[..1]
            };
            input = &input[quote.len()..];
            let mut i = 0;
            loop {
                if i >= input.len() {
                    input = "";
                    break;
                }
                if input[i..].starts_with(quote) {
                    out.push(Token::Text(&input[..i]));
                    input = &input[i + quote.len()..];
                    break;
                }
                if input.as_bytes()[i] == b'\\' && quote.len() == 1 {
                    i += 1;
                }
                i += input[i..].chars().next().map_or(0, char::len_utf8);
            }
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' {
            let end = input
                .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.' | '$'))
                .unwrap_or(input.len());
            out.push(Token::Word(&input[..end]));
            input = &input[end..];
        } else {
            if matches!(ch, '\n' | ';') {
                out.push(Token::Break);
            } else if !ch.is_whitespace() {
                out.push(Token::Punct(ch));
            }
            input = &input[ch.len_utf8()..];
        }
    }
    Ok(out)
}

/// Split top-level statements. Blocks are returned individually, with the
/// surrounding block names. Function arguments may span lines.
pub fn statements<'a>(tokens: &'a [Token<'a>], mut consume: impl FnMut(&[&str], &[Token<'a>])) {
    let mut stack = vec![];
    let mut depth = 0usize;
    let mut start = 0;
    for (i, t) in tokens.iter().enumerate() {
        match t {
            Token::Punct('(' | '[') => depth += 1,
            Token::Punct(')' | ']') => depth = depth.saturating_sub(1),
            Token::Punct('{' | '}') | Token::Break if depth == 0 => {
                let stmt = &tokens[start..i];
                if !stmt.is_empty() {
                    consume(&stack, stmt);
                }
                match t {
                    Token::Punct('{') => {
                        stack.push(stmt.first().and_then(|t| t.word()).unwrap_or(""))
                    }
                    Token::Punct('}') => {
                        stack.pop();
                    }
                    _ => {}
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        consume(&stack, &tokens[start..]);
    }
}
