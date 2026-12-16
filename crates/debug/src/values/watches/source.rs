//! Select nearby Java array/field observations, confined to one method.
//! Never transform the source or interpret comments/strings as expressions.
use std::{collections::HashSet, ops::RangeInclusive};
use tree_sitter::{Node, Point, Tree};

fn window(src: &str, center: usize) -> RangeInclusive<usize> {
    let mut start = center;
    let mut end = center;
    let mut after = 0;
    let mut before = None;
    for (i, line) in src.lines().enumerate().take(center.saturating_add(18)) {
        if i.abs_diff(center) > 16 {
            continue;
        }
        let text = line.trim();
        if text.is_empty() || matches!(text, "{" | "}") || text.starts_with("//") {
            continue;
        }
        if i < center {
            // An opening control block still belongs to the next statement.
            start = if text.ends_with('{') {
                before.unwrap_or(i)
            } else {
                i
            };
            before = Some(i);
        } else if i > center {
            end = i;
            after += 1;
            if after == 2 {
                break;
            }
        }
    }
    start..=end
}

fn method<'t>(tree: &'t Tree, src: &str, row: usize) -> Option<Node<'t>> {
    let line = src.lines().nth(row)?;
    let p = Point::new(row, line.len() - line.trim_start().len());
    let mut node = tree.root_node().named_descendant_for_point_range(p, p)?;
    loop {
        if matches!(
            node.kind(),
            "method_declaration" | "constructor_declaration" | "static_initializer"
        ) {
            return node.child_by_field_name("body").or(Some(node));
        }
        node = node.parent()?;
    }
}

/// This grammar excludes calls, allocations, assignments and increments,
/// including inside array indices. Runtime interpretation also denies them.
fn observable(node: Node<'_>, depth: u32) -> bool {
    if depth > 12 || node.is_error() || node.is_missing() {
        return false;
    }
    match node.kind() {
        "identifier"
        | "this"
        | "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal" => true,
        "field_access"
        | "array_access"
        | "binary_expression"
        | "unary_expression"
        | "parenthesized_expression" => {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .all(|c| observable(c, depth + 1))
        }
        _ => false,
    }
}

fn visible_name(node: Node<'_>) -> bool {
    let Some(p) = node.parent() else {
        return false;
    };
    match p.kind() {
        "field_access" => p.child_by_field_name("object") == Some(node),
        "method_invocation" => p.child_by_field_name("object") == Some(node),
        "variable_declarator" => p.child_by_field_name("value") == Some(node),
        "formal_parameter" | "type_identifier" | "labeled_statement" | "method_reference" => false,
        _ => true,
    }
}

pub(super) fn candidates<'t>(tree: &'t Tree, src: &str, line: u32) -> Vec<Node<'t>> {
    let center = (line as usize).saturating_sub(1);
    let Some(root) = method(tree, src, center) else {
        return vec![];
    };
    let rows = window(src, center);
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    let mut cursor = root.walk();
    for _ in 0..8192 {
        let node = cursor.node();
        if node.start_position().row > *rows.end() {
            break;
        }
        if node.end_position().row >= *rows.start()
            && (!matches!(
                node.kind(),
                "lambda_expression"
                    | "class_body"
                    | "method_declaration"
                    | "constructor_declaration"
                    | "line_comment"
                    | "block_comment"
            ) || node == root)
        {
            if rows.contains(&node.start_position().row) && node.byte_range().len() <= 256 {
                let valid = match node.kind() {
                    "identifier" => visible_name(node),
                    "field_access" | "array_access" => observable(node, 0),
                    _ => false,
                };
                if valid
                    && let Some(s) = src.get(node.byte_range())
                    && !s.contains(['\n', '\r'])
                    && seen.insert(s)
                {
                    candidates.push(node);
                    if candidates.len() == 128 {
                        break;
                    }
                }
            }
            if cursor.goto_first_child() {
                continue;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return candidates;
            }
        }
    }
    candidates
}
