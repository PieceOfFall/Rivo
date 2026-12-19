//! Port of IDEA's `EqualsReplaceableByObjectsCallInspection`:
//! detects `a == null ? b == null : a.equals(b)` and `a != null ? a.equals(b) : b == null`
//! on Java 7+ (`JavaFeature.OBJECTS_CLASS`) and emits a WeakWarning.
use super::warn;
use crate::{Collector, flow::children, source::unparen};
use anyhow::Result;
use tree_sitter::Node;

pub(super) const RULE: &str = "EqualsReplaceableByObjectsCall";

pub(super) fn check_ternary(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    if level.is_some_and(|v| v < 7) {
        return Ok(());
    }
    let (Some(cond), Some(yes), Some(no)) = (
        node.child_by_field_name("condition").map(unparen),
        node.child_by_field_name("consequence").map(unparen),
        node.child_by_field_name("alternative").map(unparen),
    ) else {
        return Ok(());
    };
    let Some((checked, is_eq_null)) = null_check(cond, text) else {
        return Ok(());
    };
    let (null_branch, nonnull_branch) = if is_eq_null { (yes, no) } else { (no, yes) };
    let Some((other, true)) = null_check(null_branch, text) else {
        return Ok(());
    };
    if checked == other {
        return Ok(());
    }
    if equals_call_pair(nonnull_branch, text).is_some_and(|(recv, arg)| {
        (recv == checked && arg == other) || (recv == other && arg == checked)
    }) {
        let snippet = &text[node.byte_range()];
        warn(
            report,
            node,
            text,
            node.start_byte(),
            RULE,
            format!("'{snippet}' replaceable by 'Objects.equals()' expression"),
        )?;
    }
    Ok(())
}

/// Returns `(expr_text, true)` for `x == null` and `(expr_text, false)` for `x != null`
/// when `x` is a simple pure expression (`identifier` or `field_access`).
fn null_check<'a>(expr: Node<'a>, text: &'a str) -> Option<(&'a str, bool)> {
    if expr.kind() != "binary_expression" {
        return None;
    }
    let op = expr
        .child_by_field_name("operator")
        .map(|o| &text[o.byte_range()])?;
    let is_eq = match op {
        "==" => true,
        "!=" => false,
        _ => return None,
    };
    let left = expr.child_by_field_name("left").map(unparen)?;
    let right = expr.child_by_field_name("right").map(unparen)?;
    let var = if right.kind() == "null_literal" {
        left
    } else if left.kind() == "null_literal" {
        right
    } else {
        return None;
    };
    if !matches!(var.kind(), "identifier" | "field_access") {
        return None;
    }
    Some((text[var.byte_range()].trim(), is_eq))
}

fn equals_call_pair<'a>(expr: Node<'a>, text: &'a str) -> Option<(&'a str, &'a str)> {
    if expr.kind() != "method_invocation" {
        return None;
    }
    let name = expr.child_by_field_name("name")?;
    if &text[name.byte_range()] != "equals" {
        return None;
    }
    let obj = expr.child_by_field_name("object").map(unparen)?;
    let args = expr.child_by_field_name("arguments")?;
    let mut it = children(args);
    let arg = unparen(it.next()?);
    if it.next().is_some() {
        return None;
    }
    if !matches!(obj.kind(), "identifier" | "field_access")
        || !matches!(arg.kind(), "identifier" | "field_access")
    {
        return None;
    }
    Some((text[obj.byte_range()].trim(), text[arg.byte_range()].trim()))
}
