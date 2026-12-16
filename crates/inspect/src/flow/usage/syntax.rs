//! Map syntax to uses without treating incidental text or a field of the
//! same name as a local. A cast is a conversion, not just grouping.
use super::{Node, children};

pub(super) fn ungroup(mut expr: Node<'_>) -> Node<'_> {
    for _ in 0..32 {
        if expr.kind() != "parenthesized_expression" {
            break;
        }
        let Some(child) = children(expr).next() else {
            break;
        };
        expr = child;
    }
    expr
}

pub(super) fn parent(mut expr: Node<'_>) -> Option<Node<'_>> {
    for _ in 0..32 {
        let up = expr.parent()?;
        if up.kind() != "parenthesized_expression" {
            return Some(up);
        }
        expr = up;
    }
    None
}

/// Reading the old value to implement a stand-alone increment or compound
/// assignment is relevant to dead stores, but does not expose the result.
pub(super) fn exposed(id: Node<'_>) -> bool {
    let Some(expr) = parent(id) else { return true };
    let update = match expr.kind() {
        "update_expression" => true,
        "assignment_expression" => expr
            .child_by_field_name("left")
            .is_some_and(|v| ungroup(v) == id),
        _ => false,
    };
    !update
        || !parent(expr)
            .is_some_and(|p| matches!(p.kind(), "expression_statement" | "for_statement"))
}

/// Return the identifier directly consumed by the next statement. The
/// subsequent binding and use count decide whether it is this declaration.
pub(super) fn immediate_use(declaration: Node<'_>) -> Option<usize> {
    if !declaration.parent().is_some_and(|n| {
        matches!(
            n.kind(),
            "block" | "constructor_body" | "switch_block_statement_group"
        )
    }) {
        return None;
    }
    let mut next = declaration.next_named_sibling()?;
    for _ in 0..64 {
        if super::super::code(next) {
            break;
        }
        next = next.next_named_sibling()?;
    }
    let value = match next.kind() {
        "return_statement" | "throw_statement" => children(next).next()?,
        "local_variable_declaration" => children(next)
            .find(|c| c.kind() == "variable_declarator")?
            .child_by_field_name("value")?,
        _ => return None,
    };
    let id = ungroup(value);
    (id.kind() == "identifier").then(|| id.start_byte())
}
