//! Mirrors IDEA's `RegExpRedundantEscapeInspection` (`Redundant character escape
//! '\\X' in RegExp`) for Java regex string literals passed directly to
//! `Pattern.compile` / `Pattern.matches` / `String.matches` / `String.replaceAll`
//! / `String.replaceFirst` / `String.split` or declared in constants passed to
//! those regex APIs in the same compilation unit.
use super::warn;
use crate::Collector;
use anyhow::Result;
use std::collections::HashSet;
use tree_sitter::Node;

pub(crate) const RULE: &str = "RegExpRedundantEscape";

pub(crate) fn check_file(report: &mut Collector<'_>, root: Node<'_>, text: &str) -> Result<()> {
    // Pass 1: find all regex string literals AND names of fields/locals passed as
    // regex arguments to standard Java regex APIs in this file.
    let mut regex_var_names: HashSet<&str> = HashSet::new();
    let mut direct_literals: Vec<Node<'_>> = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "method_invocation"
            && let Some(regex_arg) = regex_argument_node(node, text)
        {
            match regex_arg.kind() {
                "string_literal" => direct_literals.push(regex_arg),
                "identifier" => {
                    regex_var_names.insert(&text[regex_arg.byte_range()]);
                }
                "field_access" => {
                    if let Some(f) = regex_arg.child_by_field_name("field") {
                        regex_var_names.insert(&text[f.byte_range()]);
                    }
                }
                _ => {}
            }
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    // Pass 2: collect string-literal initializers for variables/fields in `regex_var_names`.
    if !regex_var_names.is_empty() {
        let mut stack2 = vec![root];
        while let Some(node) = stack2.pop() {
            if node.kind() == "variable_declarator"
                && let Some(name) = node.child_by_field_name("name")
                && regex_var_names.contains(&text[name.byte_range()])
                && let Some(val) = node.child_by_field_name("value")
                && val.kind() == "string_literal"
            {
                direct_literals.push(val);
            }
            let mut c = node.walk();
            for ch in node.named_children(&mut c) {
                stack2.push(ch);
            }
        }
    }
    direct_literals.sort_by_key(|n| n.start_byte());
    direct_literals.dedup_by_key(|n| n.start_byte());
    for lit in direct_literals {
        check_regex_literal(report, lit, text)?;
    }
    Ok(())
}

fn regex_argument_node<'a>(call: Node<'a>, text: &str) -> Option<Node<'a>> {
    let name_node = call.child_by_field_name("name")?;
    let name = &text[name_node.byte_range()];
    let args = call.child_by_field_name("arguments")?;
    let mut arg_nodes = Vec::new();
    let mut c = args.walk();
    for ch in args.named_children(&mut c) {
        if !matches!(ch.kind(), "line_comment" | "block_comment") {
            arg_nodes.push(ch);
        }
    }
    match name {
        "compile" | "matches" => {
            if let Some(obj) = call.child_by_field_name("object") {
                let obj_txt = text[obj.byte_range()].trim();
                if obj_txt == "Pattern" || obj_txt == "java.util.regex.Pattern" {
                    return arg_nodes.first().copied();
                }
            }
            if name == "matches" && arg_nodes.len() == 1 {
                return arg_nodes.first().copied();
            }
            None
        }
        "replaceAll" | "replaceFirst" if arg_nodes.len() == 2 => arg_nodes.first().copied(),
        "split" if matches!(arg_nodes.len(), 1 | 2) => arg_nodes.first().copied(),
        _ => None,
    }
}

/// Decode a Java string literal into `(source_byte_offset, char)` pairs, then scan
/// Java RegExp character classes `[...]` for redundant escapes (`\\ `, `\\,`, `\\.`, etc.).
fn check_regex_literal(report: &mut Collector<'_>, lit: Node<'_>, text: &str) -> Result<()> {
    let raw = &text[lit.byte_range()];
    if !raw.starts_with('"') || !raw.ends_with('"') || raw.len() < 4 {
        return Ok(());
    }
    let base = lit.start_byte() + 1;
    let inner = &raw[1..raw.len() - 1];
    // Decode Java string escapes into `(source_offset_start, source_offset_end, decoded_char)`.
    let mut chars: Vec<(usize, usize, char)> = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let decoded = match bytes[i + 1] {
                b'\\' => '\\',
                b'"' => '"',
                b'\'' => '\'',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'b' => '\u{0008}',
                b'f' => '\u{000c}',
                _ => return Ok(()),
            };
            chars.push((base + i, base + i + 2, decoded));
            i += 2;
        } else {
            let ch = inner[i..].chars().next().unwrap();
            let len = ch.len_utf8();
            chars.push((base + i, base + i + len, ch));
            i += len;
        }
    }
    // Walk decoded regex characters tracking `[...]` character class depth and `\Q...\E`.
    let mut class_depth = 0usize;
    let mut in_quote = false;
    let mut idx = 0;
    while idx < chars.len() {
        let (off, _, ch) = chars[idx];
        if in_quote {
            if ch == '\\' && idx + 1 < chars.len() && chars[idx + 1].2 == 'E' {
                in_quote = false;
                idx += 2;
            } else {
                idx += 1;
            }
            continue;
        }
        if ch == '\\' && idx + 1 < chars.len() {
            let (_, end_next, esc) = chars[idx + 1];
            if esc == 'Q' {
                in_quote = true;
                idx += 2;
                continue;
            }
            if class_depth > 0 && is_redundant_in_char_class(esc) {
                let raw_escape = &text[off..end_next];
                warn(
                    report,
                    lit,
                    text,
                    off,
                    RULE,
                    format!("Redundant character escape '{raw_escape}' in RegExp"),
                )?;
            }
            idx += 2;
            continue;
        }
        match ch {
            '[' => {
                class_depth += 1;
                // Handle `[^]` or `[]...]` where leading `]` is literal.
                if idx + 1 < chars.len() && chars[idx + 1].2 == '^' {
                    idx += 2;
                    if idx < chars.len() && chars[idx].2 == ']' {
                        idx += 1;
                    }
                    continue;
                }
                if idx + 1 < chars.len() && chars[idx + 1].2 == ']' {
                    idx += 2;
                    continue;
                }
            }
            ']' if class_depth > 0 => {
                class_depth -= 1;
            }
            _ => {}
        }
        idx += 1;
    }
    Ok(())
}

/// Characters that have NO special meaning inside a Java `Pattern` character class `[...]`
/// and are therefore flagged by IDEA's `RegExpRedundantEscapeInspection` (`JavaRegExpHost`).
fn is_redundant_in_char_class(ch: char) -> bool {
    matches!(
        ch,
        ' ' | ','
            | '.'
            | ':'
            | ';'
            | '!'
            | '?'
            | '*'
            | '+'
            | '('
            | ')'
            | '{'
            | '}'
            | '|'
            | '$'
            | '/'
            | '='
            | '<'
            | '>'
            | '@'
            | '#'
            | '%'
            | '~'
            | '`'
            | '\''
            | '"'
    )
}
