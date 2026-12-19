//! Mirrors IDEA's `FieldCanBeLocalInspection` (default options:
//! `IGNORE_FIELDS_USED_IN_MULTIPLE_METHODS = true`): flags a `private`,
//! non-`volatile`, non-(`static final`), unannotated field that is only used in
//! a single method/constructor body and whose value does not need to persist
//! across calls (either initialized to a compile-time constant/literal and
//! never written elsewhere, or always overwritten before first read).
use super::warn;
use crate::Collector;
use anyhow::Result;
use tree_sitter::Node;

pub(super) const RULE: &str = "FieldCanBeLocal";

pub(super) fn check_class(
    report: &mut Collector<'_>,
    class_node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(body) = class_node.child_by_field_name("body") else {
        return Ok(());
    };
    // Collect candidate `private` fields declared directly in `body`.
    let mut candidates: Vec<(String, Node<'_>, bool)> = Vec::new();
    let mut c = body.walk();
    for ch in body.named_children(&mut c) {
        if ch.kind() != "field_declaration" {
            continue;
        }
        let Some(mods) = ch
            .named_children(&mut ch.walk())
            .find(|m| m.kind() == "modifiers")
        else {
            continue;
        };
        let mut is_private = false;
        let mut is_static = false;
        let mut is_final = false;
        let mut is_volatile = false;
        let mut has_annotation = false;
        let mut mc = mods.walk();
        for m in mods.children(&mut mc) {
            match m.kind() {
                "annotation" | "marker_annotation" => has_annotation = true,
                _ => match &text[m.byte_range()] {
                    "private" => is_private = true,
                    "static" => is_static = true,
                    "final" => is_final = true,
                    "volatile" => is_volatile = true,
                    _ => {}
                },
            }
        }
        if !is_private || is_volatile || has_annotation || (is_static && is_final) {
            continue;
        }
        let mut dc = ch.walk();
        for decl in ch.named_children(&mut dc) {
            if decl.kind() != "variable_declarator" {
                continue;
            }
            let Some(name_node) = decl.child_by_field_name("name") else {
                continue;
            };
            let has_const_init = decl
                .child_by_field_name("value")
                .is_some_and(|v| is_simple_constant_init(v));
            candidates.push((
                text[name_node.byte_range()].to_owned(),
                name_node,
                has_const_init,
            ));
        }
    }
    if candidates.is_empty() {
        return Ok(());
    }
    // Check each candidate field across all members of `class_node`.
    for (name, name_node, has_const_init) in candidates {
        let can_be_local = if has_const_init {
            field_can_be_local_readonly(body, &name, text)
        } else {
            field_can_be_local_write_before_read(body, &name, text)
        };
        if can_be_local {
            warn(
                report,
                name_node,
                text,
                name_node.start_byte(),
                RULE,
                "Field can be converted to a local variable".to_owned(),
            )?;
        }
    }
    Ok(())
}

/// Mirrors `FieldCanBeLocalInspection.checkCodeBlock` for fields without a constant
/// initializer: returns `true` when the field is accessed in EXACTLY ONE method or
/// constructor, is never accessed in initializers/inner classes/Javadoc/lambdas,
/// and its very first top-level statement access in that body is an unconditional
/// simple assignment (`this.f = ...;` or `f = ...;`) whose RHS does not read `f`.
fn field_can_be_local_write_before_read(class_body: Node<'_>, name: &str, text: &str) -> bool {
    let mut single_body: Option<(Node<'_>, bool)> = None;
    let mut c = class_body.walk();
    for member in class_body.named_children(&mut c) {
        match member.kind() {
            "field_declaration" => {
                let mut dc = member.walk();
                for ch in member.named_children(&mut dc) {
                    if ch.kind() == "variable_declarator"
                        && let Some(val) = ch.child_by_field_name("value")
                        && has_field_ref(val, name, text).used
                    {
                        return false;
                    }
                }
            }
            "method_declaration" | "constructor_declaration" => {
                let Some(body) = member.child_by_field_name("body") else {
                    continue;
                };
                let param_shadows = member
                    .child_by_field_name("parameters")
                    .is_some_and(|p| has_param_named(p, name, text));
                let usage = scan_member_body(body, name, text, param_shadows);
                if usage.disqualified {
                    return false;
                }
                if usage.used {
                    if single_body.is_some() || !usage.written || !usage.read {
                        return false;
                    }
                    single_body = Some((body, param_shadows));
                }
            }
            "block" | "static_initializer" => {
                let usage = scan_member_body(member, name, text, false);
                if usage.used || usage.disqualified {
                    return false;
                }
            }
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration" => {
                if has_field_ref(member, name, text).used {
                    return false;
                }
            }
            "block_comment" => {
                let raw = &text[member.byte_range()];
                if raw.starts_with("/**") && raw.contains(&format!("#{name}")) {
                    return false;
                }
            }
            _ => {}
        }
    }
    let Some((body, param_shadows)) = single_body else {
        return false;
    };
    // Walk top-level statements of `body` in source order: the FIRST statement that
    // mentions `name` must be a direct unconditional simple assignment `f = rhs;` (or `this.f = rhs;`)
    // where `rhs` itself does not read `f`.
    let mut sc = body.walk();
    for stmt in body.named_children(&mut sc) {
        if matches!(stmt.kind(), "line_comment" | "block_comment") {
            continue;
        }
        let u = scan_member_body(stmt, name, text, param_shadows);
        if !u.used {
            continue;
        }
        if stmt.kind() != "expression_statement" {
            return false;
        }
        let Some(assign) = stmt
            .named_children(&mut stmt.walk())
            .find(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
            .filter(|n| n.kind() == "assignment_expression")
        else {
            return false;
        };
        if assign
            .child_by_field_name("operator")
            .is_none_or(|op| &text[op.byte_range()] != "=")
        {
            return false;
        }
        let Some(lhs) = assign.child_by_field_name("left") else {
            return false;
        };
        let lhs_matches =
            (lhs.kind() == "identifier" && !param_shadows && &text[lhs.byte_range()] == name)
                || (lhs.kind() == "field_access"
                    && lhs
                        .child_by_field_name("object")
                        .is_some_and(|o| o.kind() == "this")
                    && lhs
                        .child_by_field_name("field")
                        .is_some_and(|f| &text[f.byte_range()] == name));
        if !lhs_matches {
            return false;
        }
        let rhs_reads = assign
            .child_by_field_name("right")
            .is_some_and(|rhs| scan_member_body(rhs, name, text, param_shadows).used);
        return !rhs_reads;
    }
    false
}

fn is_simple_constant_init(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "string_literal"
            | "text_block"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal"
            | "true"
            | "false"
            | "null_literal"
    )
}

fn field_can_be_local_readonly(class_body: Node<'_>, name: &str, text: &str) -> bool {
    let mut used_in_members = 0usize;
    let mut c = class_body.walk();
    for member in class_body.named_children(&mut c) {
        match member.kind() {
            "field_declaration" => {
                // Referenced in another field's initializer -> cannot be local.
                let mut dc = member.walk();
                for ch in member.named_children(&mut dc) {
                    if ch.kind() == "variable_declarator"
                        && let Some(val) = ch.child_by_field_name("value")
                        && has_field_ref(val, name, text).used
                    {
                        return false;
                    }
                }
            }
            "method_declaration" | "constructor_declaration" => {
                let Some(body) = member.child_by_field_name("body") else {
                    continue;
                };
                // Skip if shadowed by a parameter with the same name without `this.name`.
                let param_shadows = member
                    .child_by_field_name("parameters")
                    .is_some_and(|p| has_param_named(p, name, text));
                let usage = scan_member_body(body, name, text, param_shadows);
                if usage.disqualified || usage.written {
                    return false;
                }
                if usage.used {
                    // Constructor referencing field -> cannot be converted to method-local unless
                    // it's the only place; skip constructors conservatively.
                    if member.kind() == "constructor_declaration" {
                        return false;
                    }
                    used_in_members += 1;
                    if used_in_members > 1 {
                        return false;
                    }
                }
            }
            "block" | "static_initializer" => {
                let usage = scan_member_body(member, name, text, false);
                if usage.used || usage.disqualified {
                    return false;
                }
            }
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration" => {
                // Inner class referencing outer field -> cannot be local.
                let usage = has_field_ref(member, name, text);
                if usage.used {
                    return false;
                }
            }
            "block_comment" => {
                // Referenced in Javadoc `@link #field` -> IDEA excludes it.
                let raw = &text[member.byte_range()];
                if raw.starts_with("/**") && raw.contains(&format!("#{name}")) {
                    return false;
                }
            }
            _ => {}
        }
    }
    used_in_members == 1
}

fn has_param_named(params: Node<'_>, name: &str, text: &str) -> bool {
    let mut stack = vec![params];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "formal_parameter" | "spread_parameter")
            && node
                .child_by_field_name("name")
                .is_some_and(|n| &text[n.byte_range()] == name)
        {
            return true;
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    false
}

struct FieldUsage {
    used: bool,
    read: bool,
    written: bool,
    disqualified: bool,
}

fn has_field_ref(root: Node<'_>, name: &str, text: &str) -> FieldUsage {
    scan_member_body(root, name, text, false)
}

fn scan_member_body(root: Node<'_>, name: &str, text: &str, param_shadows: bool) -> FieldUsage {
    let mut res = FieldUsage {
        used: false,
        read: false,
        written: false,
        disqualified: false,
    };
    let mut stack = vec![(root, false)];
    while let Some((node, in_nested_type)) = stack.pop() {
        match node.kind() {
            "lambda_expression" | "class_body" => {
                let mut c = node.walk();
                for ch in node.named_children(&mut c) {
                    stack.push((ch, true));
                }
                continue;
            }
            "field_access" => {
                if node
                    .child_by_field_name("field")
                    .is_some_and(|f| &text[f.byte_range()] == name)
                {
                    let is_this = node
                        .child_by_field_name("object")
                        .is_some_and(|o| o.kind() == "this");
                    if is_this {
                        res.used = true;
                        if is_write_target(node) {
                            res.written = true;
                        } else {
                            res.read = true;
                        }
                        if in_nested_type {
                            res.disqualified = true;
                        }
                    } else {
                        // `other.name` or `Outer.this.name` -> disqualifies field-to-local.
                        res.disqualified = true;
                    }
                    continue;
                }
            }
            "identifier" if &text[node.byte_range()] == name => {
                let Some(parent) = node.parent() else {
                    continue;
                };
                if parent.kind() == "field_access"
                    && parent.child_by_field_name("field") == Some(node)
                {
                    continue;
                }
                if parent.kind() == "method_invocation"
                    && parent.child_by_field_name("name") == Some(node)
                {
                    continue;
                }
                if parent.kind() == "variable_declarator"
                    && parent.child_by_field_name("name") == Some(node)
                {
                    continue;
                }
                if param_shadows {
                    continue;
                }
                res.used = true;
                if is_write_target(node) {
                    res.written = true;
                } else {
                    res.read = true;
                }
                if in_nested_type {
                    res.disqualified = true;
                }
                continue;
            }
            _ => {}
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push((ch, in_nested_type));
        }
    }
    res
}

fn is_write_target(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "assignment_expression" => parent.child_by_field_name("left") == Some(node),
        "update_expression" => true,
        _ => false,
    }
}
