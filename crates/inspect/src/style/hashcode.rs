//! Exact port of IDEA's `UseHashCodeMethodInspection`:
//! detects `(int) (x ^ x >>> 32)` / `(int) (x >>> 32 ^ x)` on a `long` expression
//! (Java 8+, outside `java.lang.*`), suggesting `Double.hashCode()` when `x` is a
//! single-use local variable initialized from `Double.doubleToLongBits(...)`, or
//! `Long.hashCode()` otherwise.
use super::warn;
use crate::{Collector, flow::children, source::unparen};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const RULE: &str = "UseHashCodeMethod";

pub(super) fn check_cast(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    cast: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    if level.is_some_and(|v| v < 8) {
        return Ok(());
    }
    if r.db.unit(file).package.starts_with("java.lang") {
        return Ok(());
    }
    let Some(ty) = cast.child_by_field_name("type") else {
        return Ok(());
    };
    if text[ty.byte_range()].trim() != "int" {
        return Ok(());
    }
    let Some(val) = cast.child_by_field_name("value").map(unparen) else {
        return Ok(());
    };
    if val.kind() != "binary_expression" {
        return Ok(());
    }
    let op = val
        .child_by_field_name("operator")
        .map(|o| &text[o.byte_range()]);
    if op != Some("^") {
        return Ok(());
    }
    let (Some(left), Some(right)) = (
        val.child_by_field_name("left").map(unparen),
        val.child_by_field_name("right").map(unparen),
    ) else {
        return Ok(());
    };
    let target = if is_xor_shift_32(left, right, text) {
        left
    } else if is_xor_shift_32(right, left, text) {
        right
    } else {
        return Ok(());
    };
    if !is_long_expr(r, file, target) {
        return Ok(());
    }
    let wrapper = if is_single_use_double_bits_var(cast, target, text) {
        "Double"
    } else {
        "Long"
    };
    warn(
        report,
        cast,
        text,
        cast.start_byte(),
        RULE,
        format!("Can be replaced with '{wrapper}.hashCode()'"),
    )
}

fn is_xor_shift_32(val: Node<'_>, shift: Node<'_>, text: &str) -> bool {
    if shift.kind() != "binary_expression" {
        return false;
    }
    let op = shift
        .child_by_field_name("operator")
        .map(|o| &text[o.byte_range()]);
    if op != Some(">>>") {
        return false;
    }
    let (Some(lhs), Some(rhs)) = (
        shift.child_by_field_name("left").map(unparen),
        shift.child_by_field_name("right").map(unparen),
    ) else {
        return false;
    };
    if text[rhs.byte_range()].trim() != "32" {
        return false;
    }
    if !is_side_effect_free(val) {
        return false;
    }
    text[val.byte_range()].trim() == text[lhs.byte_range()].trim()
}

fn is_side_effect_free(node: Node<'_>) -> bool {
    matches!(node.kind(), "identifier" | "field_access")
}

fn is_long_expr(r: &mut Resolver<'_>, file: u32, expr: Node<'_>) -> bool {
    let anchor = match expr.kind() {
        "field_access" => expr.child_by_field_name("field").unwrap_or(expr),
        _ => expr,
    };
    r.db.reference_at(file, anchor.start_byte() as u32)
        .and_then(|site| r.inferred_type(site))
        .is_some_and(|ty| matches!(ty.as_str(), "long" | "Long" | "java.lang.Long"))
}

/// Mirrors `UseHashCodeMethodInspection.HashCodeModel.tryReplaceDouble`:
/// checks whether `target` is a local variable declared immediately before with
/// `Double.doubleToLongBits(...)` and referenced only inside `cast`.
fn is_single_use_double_bits_var(cast: Node<'_>, target: Node<'_>, text: &str) -> bool {
    if target.kind() != "identifier" {
        return false;
    }
    let var_name = text[target.byte_range()].trim();
    let mut scope = cast.parent();
    while let Some(n) = scope {
        if matches!(
            n.kind(),
            "method_declaration" | "constructor_declaration" | "lambda_expression"
        ) {
            break;
        }
        scope = n.parent();
    }
    let Some(scope) = scope else {
        return false;
    };
    let mut found_init = false;
    let mut other_refs = 0usize;
    let cast_range = cast.byte_range();
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        if node.kind() == "local_variable_declaration" {
            for decl in children(node).filter(|c| c.kind() == "variable_declarator") {
                if let Some(name) = decl.child_by_field_name("name")
                    && text[name.byte_range()].trim() == var_name
                {
                    if let Some(init) = decl.child_by_field_name("value").map(unparen)
                        && is_double_to_long_bits_call(init, text)
                    {
                        found_init = true;
                    } else {
                        return false;
                    }
                }
            }
            continue;
        }
        if node.kind() == "identifier" && text[node.byte_range()].trim() == var_name {
            let r = node.byte_range();
            if r.start < cast_range.start || r.end > cast_range.end {
                other_refs += 1;
            }
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    found_init && other_refs == 0
}

fn is_double_to_long_bits_call(expr: Node<'_>, text: &str) -> bool {
    if expr.kind() != "method_invocation" {
        return false;
    }
    let Some(name) = expr.child_by_field_name("name") else {
        return false;
    };
    if &text[name.byte_range()] != "doubleToLongBits" {
        return false;
    }
    let Some(args) = expr.child_by_field_name("arguments") else {
        return false;
    };
    if children(args).count() != 1 {
        return false;
    }
    match expr.child_by_field_name("object") {
        None => true,
        Some(obj) => matches!(text[obj.byte_range()].trim(), "Double" | "java.lang.Double"),
    }
}
