//! A local binding can still refer to a shared monitor. A single source
//! from a field or accessor is distinct from a fresh allocation or parameter.
use super::{MONITOR, unparen, warn};
use crate::{Collector, flow::children};
use anyhow::Result;
use rivo_java::{Definition, Resolver};
use rivo_syntax::{Kind, UseKind};
use tree_sitter::Node;

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(lock) = children(node)
        .next()
        .map(unparen)
        .filter(|n| n.kind() == "identifier")
    else {
        return Ok(());
    };
    let Some(d) =
        r.db.reference_at(file, lock.start_byte() as u32)
            .and_then(|site| r.definition(site))
    else {
        return Ok(());
    };
    let symbol = r.db.symbol(d.symbol);
    // Captures of a surrounding method can be shared by many invocations.
    let Some(scope) = std::iter::successors(node.parent(), |p| p.parent())
        .take(128)
        .find(|p| {
            matches!(
                p.kind(),
                "lambda_expression"
                    | "method_declaration"
                    | "constructor_declaration"
                    | "compact_constructor_declaration"
                    | "class_body"
            )
        })
    else {
        return Ok(());
    };
    if d.symbol.file != file || !scope.byte_range().contains(&(symbol.at.start as usize)) {
        return Ok(());
    }
    let description = if d.parameter.is_some() {
        "method parameter"
    } else if symbol.kind == Kind::Local {
        if shared_source(report, r, scope, d)? {
            return Ok(());
        }
        "local variable"
    } else {
        return Ok(());
    };
    let name = &text[lock.byte_range()];
    warn(
        report,
        lock,
        text,
        lock.start_byte(),
        MONITOR,
        format!("Synchronization on {description} '{name}'"),
    )
}

// A local with no initializer can be assigned its value later. Restrict the
// search to this lexical scope and verify the resolved target of each write.
fn shared_source(
    report: &Collector<'_>,
    r: &mut Resolver<'_>,
    scope: Node<'_>,
    d: Definition,
) -> Result<bool> {
    let file = d.symbol.file;
    let symbol = r.db.symbol(d.symbol);
    let at = symbol.at.range();
    let Some(decl) = scope
        .descendant_for_byte_range(at.start, at.end)
        .and_then(|id| id.parent())
        .filter(|parent| parent.kind() == "variable_declarator")
    else {
        return Ok(false);
    };
    let mut value = decl.child_by_field_name("value");
    if !symbol.has_flag("final") || value.is_none() {
        let refs = &r.db.unit(file).refs;
        let start = refs.partition_point(|site| site.at.start < symbol.at.end);
        for (n, site) in refs[start..].iter().enumerate() {
            if site.at.start as usize >= scope.end_byte() {
                break;
            }
            if n.is_multiple_of(256) {
                report.budget.check()?;
            }
            if site.kind != UseKind::Value || site.name.as_str() != symbol.name {
                continue;
            }
            let span = site.at.range();
            let Some(id) = scope.descendant_for_byte_range(span.start, span.end) else {
                continue;
            };
            let Some(parent) = id.parent().filter(|p| p.kind() == "assignment_expression") else {
                continue;
            };
            if parent.child_by_field_name("left") != Some(id)
                || r.db
                    .reference_at(file, site.at.start)
                    .and_then(|s| r.definition(s))
                    != Some(d)
            {
                continue;
            }
            if value.is_some() {
                return Ok(false);
            }
            value = parent.child_by_field_name("right");
        }
    }
    let Some(expr) = value.map(unparen) else {
        return Ok(false);
    };
    let id = match expr.kind() {
        "method_invocation" => return Ok(true),
        "identifier" => Some(expr),
        "field_access" => expr.child_by_field_name("field"),
        _ => None,
    };
    Ok(id
        .and_then(|id| r.db.reference_at(file, id.start_byte() as u32))
        .and_then(|site| r.definition(site))
        .is_some_and(|initial| {
            initial.parameter.is_none() && r.db.symbol(initial.symbol).kind == Kind::Field
        }))
}
