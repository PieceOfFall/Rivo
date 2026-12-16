//! Work around a clean but incorrect Kotlin parse of stacked annotations.
//! A reserved 'class' token can become an infix operand which absorbs the
//! declaration and later siblings. Use a temporary empty primary constructor
//! to disambiguate only such a node, then map every range back onto the input.
use anyhow::Result;
use rivo_core::Budget;
use tree_sitter::{InputEdit, Node, Point, Tree};

fn class_name<'a>(node: Node<'a>, src: &str) -> Option<Node<'a>> {
    if node.kind() != "identifier"
        || &src[node.byte_range()] != "class"
        || node.parent()?.kind() != "infix_expression"
    {
        return None;
    }
    let name = node.next_named_sibling()?;
    if name.kind() != "identifier" || !src[node.end_byte()..name.start_byte()].trim().is_empty() {
        return None;
    }
    let tail = &src[name.end_byte()..];
    if tail.trim_start().starts_with(['(', '<', ':']) {
        return None;
    }
    let mut ancestor = node.parent()?;
    while ancestor.kind() == "infix_expression" {
        ancestor = ancestor.parent()?;
    }
    (ancestor.kind() == "annotated_expression").then_some(name)
}

pub(super) fn retry(tree: &Tree, src: &str, budget: &Budget) -> Result<Option<Tree>> {
    if !src.contains('@') || !src.contains("class") {
        return Ok(None);
    }
    let mut cursor = tree.walk();
    let mut insertions = Vec::new();
    let mut n = 0;
    'walk: loop {
        n += 1;
        if n % 512 == 0 {
            budget.check()?;
        }
        let node = cursor.node();
        if let Some(name) = class_name(node, src) {
            if insertions.len() == 64 {
                return Ok(None);
            }
            insertions.push((name.byte_range(), name.end_position()));
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    if insertions.is_empty() {
        return Ok(None);
    }
    let mut input = String::with_capacity(src.len() + insertions.len() * 2);
    let mut start = 0;
    for (range, _) in &insertions {
        input.push_str(&src[start..range.end]);
        input.push_str("()");
        start = range.end;
    }
    input.push_str(&src[start..]);
    let mut second = crate::parse::parse_once(crate::Lang::Kotlin, &input, budget)?;
    if second.root_node().has_error() {
        return Ok(None);
    }
    // Remove from left to right so the next byte and point always have
    // their original coordinates. The inserted punctuation has zero width.
    for (range, point) in insertions {
        budget.check()?;
        second.edit(&InputEdit {
            start_byte: range.end,
            old_end_byte: range.end + 2,
            new_end_byte: range.end,
            start_position: point,
            old_end_position: Point {
                row: point.row,
                column: point.column + 2,
            },
            new_end_position: point,
        });
        let Some(name) = second
            .root_node()
            .named_descendant_for_byte_range(range.start, range.end)
        else {
            return Ok(None);
        };
        if name.byte_range() != range
            || !name.parent().is_some_and(|p| {
                p.kind() == "class_declaration" && p.child_by_field_name("name") == Some(name)
            })
        {
            return Ok(None);
        }
    }
    Ok(Some(second))
}

/// The tree-sitter-kotlin-ng 1.1 lexer accepts only the two endpoints of several
/// Unicode letter ranges. Even a clean parse may silently drop the rest of
/// an identifier. Substitute a letter of identical UTF-8 and UTF-16 width
/// only in the parser's view. Extraction and all edits read the real source.
pub(super) fn lexer_input(src: &str) -> Option<String> {
    if src.is_ascii() {
        return None;
    }
    let mut adjusted = None;
    for (at, c) in src.char_indices() {
        let letter = match c {
            '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' => "一",
            '\u{17000}'..='\u{18dff}' | '\u{20000}'..='\u{3347f}' if c.is_alphabetic() => "𐐀",
            _ => continue,
        };
        adjusted
            .get_or_insert_with(|| src.to_owned())
            .replace_range(at..at + c.len_utf8(), letter);
    }
    adjusted
}
