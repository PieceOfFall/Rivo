//! Positions for the bounded Java owner scan. Offsets identify declarations
//! and parameters, ordinals count preorder visits before those elements.
mod cost;
mod doc;
use crate::{Unit, parse::field};
use anyhow::Result;
use rivo_core::Budget;
use tree_sitter::Node;

pub const OWNER_VISIT_LIMIT: u32 = 5_000;

fn declaration_offset(node: Node<'_>) -> Option<u32> {
    match node.kind() {
        "class_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "annotation_type_declaration"
        | "record_declaration"
        | "method_declaration"
        | "constructor_declaration"
        | "compact_constructor_declaration"
        | "variable_declarator"
        | "formal_parameter"
        | "catch_formal_parameter"
        | "enum_constant" => field(node, "name").map(|id| id.start_byte() as u32),
        _ => None,
    }
}

pub(crate) fn index(root: Node<'_>, source: &str, budget: &Budget) -> Result<Box<[(u32, u32)]>> {
    // A syntax production accounts for at most five nodes plus a preceding
    // gap. A doc comment can expand to a full subtree of its own.
    let max_nodes = root.descendant_count().saturating_mul(6);
    if max_nodes < OWNER_VISIT_LIMIT as usize
        && (max_nodes.saturating_add(source.len().saturating_mul(4)) < OWNER_VISIT_LIMIT as usize
            || (!source.contains("/**") && !source.contains("///")))
    {
        return Ok(Box::default());
    }
    let mut positions = Vec::new();
    let mut parents = Vec::new();
    let mut comments = Vec::new();
    let mut cursor = root.walk();
    let (mut end, mut total, mut steps) = (0, 0u32, 0usize);
    loop {
        if steps.is_multiple_of(512) {
            budget.check()?;
        }
        steps += 1;
        let node = cursor.node();
        if node.start_byte() > end {
            total += 1;
        }
        if matches!(node.kind(), "line_comment" | "block_comment") {
            comments.push((node.start_byte(), total));
        } else {
            if let Some(offset) = declaration_offset(node) {
                let mut start = total;
                if !comments.is_empty() {
                    // PSI visits a declaration before its attached comments.
                    // Use the same binding as the displayed navigation range.
                    let first = super::ranges::preceding(source, node).start_byte();
                    if let Ok(i) = comments.binary_search_by_key(&first, |&(at, _)| at) {
                        start = comments[i].1;
                    }
                }
                positions.push((offset, start));
            }
            comments.clear();
        }
        let parent = parents.last().copied().unwrap_or("");
        total += cost::nodes(node, parent, source);
        end = node.start_byte();
        if node.kind() != "string_literal" && cursor.goto_first_child() {
            parents.push(node.kind());
            continue;
        }
        end = node.end_byte();
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                if total <= OWNER_VISIT_LIMIT {
                    return Ok(Box::default());
                }
                positions.sort_unstable();
                return Ok(positions.into_boxed_slice());
            }
            parents.pop();
        }
    }
}

impl Unit {
    /// A short unit or a declaration outside the Java source tree has no
    /// saved position. The caller also keeps an independent traversal bound.
    pub fn owner_position(&self, offset: u32) -> Option<u32> {
        let i = self
            .owner_positions
            .binary_search_by_key(&offset, |&(at, _)| at)
            .ok()?;
        Some(self.owner_positions[i].1)
    }
}
