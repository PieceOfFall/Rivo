//! Mirrors IDEA's `StringBufferMayBeStringBuilderInspection` and
//! `StringBufferReplaceableByStringInspection` for local `StringBuffer` /
//! `StringBuilder` variables.
use super::super::{unparen, warn};
use crate::Collector;
use anyhow::Result;
use tree_sitter::Node;

pub(in crate::style) const BUFFER_MAY_BE_BUILDER: &str = "StringBufferMayBeStringBuilder";
pub(in crate::style) const BUFFER_REPLACEABLE_BY_STRING: &str = "StringBufferReplaceableByString";

pub(in crate::style) fn check_local_buffer(
    report: &mut Collector<'_>,
    decl: Node<'_>,
    text: &str,
    check_may_be_builder: bool,
    check_replaceable_by_string: bool,
) -> Result<()> {
    let Some(ty_node) = decl.child_by_field_name("type") else {
        return Ok(());
    };
    let ty_raw = text[ty_node.byte_range()].trim();
    let short_ty = match ty_raw {
        "StringBuffer" | "java.lang.StringBuffer" => "StringBuffer",
        "StringBuilder" | "java.lang.StringBuilder" => "StringBuilder",
        _ => return Ok(()),
    };
    let Some(parent_block) = decl.parent().filter(|p| p.kind() == "block") else {
        return Ok(());
    };
    let mut c = decl.walk();
    for ch in decl.named_children(&mut c) {
        if ch.kind() != "variable_declarator" {
            continue;
        }
        let Some(name_node) = ch.child_by_field_name("name") else {
            continue;
        };
        let var_name = &text[name_node.byte_range()];
        let Some(init) = ch.child_by_field_name("value").map(unparen) else {
            continue;
        };
        if !is_new_buffer(init, short_ty, text) {
            continue;
        }
        // Scan all references to `var_name` inside `parent_block` after `decl`.
        let analysis = analyze_usages(parent_block, decl, var_name, text);
        if check_may_be_builder && short_ty == "StringBuffer" && !analysis.escapes {
            warn(
                report,
                decl,
                text,
                name_node.start_byte(),
                BUFFER_MAY_BE_BUILDER,
                format!("'StringBuffer {var_name}' may be declared as 'StringBuilder'"),
            )?;
        }
        if check_replaceable_by_string
            && !analysis.escapes
            && analysis.all_straight_line_appends_then_tostring
            && analysis.has_to_string
            && init_args_count(init) <= 1
        {
            warn(
                report,
                decl,
                text,
                name_node.start_byte(),
                BUFFER_REPLACEABLE_BY_STRING,
                format!("'{short_ty} {var_name}' can be replaced with 'String'"),
            )?;
        }
    }
    Ok(())
}

fn is_new_buffer(expr: Node<'_>, expected_short: &str, text: &str) -> bool {
    if expr.kind() != "object_creation_expression" {
        return false;
    }
    let Some(ty) = expr.child_by_field_name("type") else {
        return false;
    };
    let raw = text[ty.byte_range()].trim();
    raw == expected_short || raw.ends_with(&format!(".{expected_short}"))
}

fn init_args_count(expr: Node<'_>) -> usize {
    expr.child_by_field_name("arguments")
        .map_or(0, |a| a.named_child_count())
}

struct UsageSummary {
    escapes: bool,
    all_straight_line_appends_then_tostring: bool,
    has_to_string: bool,
}

fn analyze_usages(block: Node<'_>, decl: Node<'_>, var_name: &str, text: &str) -> UsageSummary {
    let mut summary = UsageSummary {
        escapes: false,
        all_straight_line_appends_then_tostring: true,
        has_to_string: false,
    };
    let mut seen_to_string = false;
    let mut stack = Vec::new();
    let mut c = block.walk();
    let mut after_decl = false;
    let mut stmts = Vec::new();
    for ch in block.named_children(&mut c) {
        if ch.id() == decl.id() {
            after_decl = true;
            continue;
        }
        if after_decl && !matches!(ch.kind(), "line_comment" | "block_comment") {
            stmts.push(ch);
        }
    }
    // Walk statements in source order.
    for stmt in stmts {
        // Check if `var_name` is shadowed by a later local declaration in the same block (unlikely in valid Java).
        stack.clear();
        stack.push((stmt, false));
        while let Some((node, in_nested_control)) = stack.pop() {
            match node.kind() {
                "lambda_expression" | "class_body" | "class_declaration" => {
                    if contains_ident(node, var_name, text) {
                        summary.escapes = true;
                        summary.all_straight_line_appends_then_tostring = false;
                    }
                    continue;
                }
                "identifier" if &text[node.byte_range()] == var_name => {
                    let Some(parent) = node.parent() else {
                        summary.escapes = true;
                        summary.all_straight_line_appends_then_tostring = false;
                        continue;
                    };
                    if parent.kind() == "method_invocation"
                        && parent
                            .child_by_field_name("object")
                            .is_some_and(|o| o.id() == node.id())
                        && let Some(m) = parent.child_by_field_name("name")
                    {
                        let mname = &text[m.byte_range()];
                        let arg_count = parent
                            .child_by_field_name("arguments")
                            .map_or(0, |a| a.named_child_count());
                        if !is_safe_buffer_method(mname) {
                            summary.escapes = true;
                        }
                        if mname == "append" && arg_count == 1 {
                            // Allowed in straight-line code only before `toString()` and not in loops/branches,
                            // and only as a standalone expression statement or chained `.append(...)`.
                            if in_nested_control || seen_to_string {
                                summary.all_straight_line_appends_then_tostring = false;
                            }
                            // If `append` return value is passed as argument/returned/assigned (not expr stmt or chained), it escapes!
                            if let Some(gp) = parent.parent()
                                && !matches!(
                                    gp.kind(),
                                    "expression_statement" | "method_invocation"
                                )
                            {
                                summary.escapes = true;
                                summary.all_straight_line_appends_then_tostring = false;
                            }
                        } else if mname == "toString" && arg_count == 0 {
                            if in_nested_control || seen_to_string {
                                summary.all_straight_line_appends_then_tostring = false;
                            }
                            seen_to_string = true;
                            summary.has_to_string = true;
                        } else {
                            summary.all_straight_line_appends_then_tostring = false;
                        }
                    } else if parent.kind() == "method_invocation"
                        && parent
                            .child_by_field_name("name")
                            .is_some_and(|n| n.id() == node.id())
                    {
                        // Method name happens to match `var_name` — not a reference to the variable.
                    } else if parent.kind() == "field_access"
                        && parent
                            .child_by_field_name("field")
                            .is_some_and(|f| f.id() == node.id())
                    {
                        // Field name happens to match `var_name`.
                    } else {
                        // Passed as argument, returned, assigned to field/other var, etc. -> escapes!
                        summary.escapes = true;
                        summary.all_straight_line_appends_then_tostring = false;
                    }
                    continue;
                }
                _ => {}
            }
            let next_nested = in_nested_control
                || matches!(
                    node.kind(),
                    "if_statement"
                        | "for_statement"
                        | "enhanced_for_statement"
                        | "while_statement"
                        | "do_statement"
                        | "switch_expression"
                        | "try_statement"
                        | "try_with_resources_statement"
                        | "catch_clause"
                        | "ternary_expression"
                );
            let mut ch_cursor = node.walk();
            let children_vec: Vec<_> = node.named_children(&mut ch_cursor).collect();
            for ch in children_vec.into_iter().rev() {
                stack.push((ch, next_nested));
            }
        }
    }
    summary
}

fn is_safe_buffer_method(name: &str) -> bool {
    matches!(
        name,
        "append"
            | "appendCodePoint"
            | "insert"
            | "delete"
            | "deleteCharAt"
            | "replace"
            | "reverse"
            | "setLength"
            | "setCharAt"
            | "toString"
            | "length"
            | "charAt"
            | "substring"
            | "subSequence"
            | "indexOf"
            | "lastIndexOf"
            | "isEmpty"
            | "capacity"
            | "ensureCapacity"
            | "trimToSize"
            | "getChars"
            | "codePointAt"
            | "codePointBefore"
            | "codePointCount"
    )
}

fn contains_ident(root: Node<'_>, name: &str, text: &str) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "identifier" && &text[node.byte_range()] == name {
            return true;
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    false
}
