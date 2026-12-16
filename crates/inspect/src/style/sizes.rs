//! Size comparisons must respect the target release and the actual receiver.
//! java.lang.CharSequence, for instance, did not have isEmpty() on Java 8.
use super::{unparen, warn};
use crate::{Collector, flow::children};
use anyhow::Result;
use rivo_java::Resolver;
use rivo_syntax::{Lang, expression};
use tree_sitter::Node;

pub(super) const RULE: &str = "SizeReplaceableByIsEmpty";
pub(super) const EQUALITY: &str = "NonStrictComparisonCanBeEquality";

pub(super) fn constant(r: &mut Resolver<'_>, file: u32, n: Node<'_>, text: &str) -> Option<i32> {
    let n = unparen(n);
    if n.kind() == "decimal_integer_literal"
        && let Some(long) = text[n.byte_range()].strip_suffix(['L', 'l'])
    {
        return long.replace('_', "").parse().ok();
    }
    r.constant_int(file, &expression(Lang::Java, text, Some(n)))
}

fn reverse(op: &str) -> &str {
    match op {
        "<" => ">",
        ">" => "<",
        "<=" => ">=",
        ">=" => "<=",
        other => other,
    }
}

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    expr: Node<'_>,
    text: &str,
) -> Result<()> {
    if expr.byte_range().len() > 1024 {
        return Ok(());
    }
    let Some(operator) = expr.child_by_field_name("operator") else {
        return Ok(());
    };
    let mut op = operator.kind();
    if !matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=") {
        return Ok(());
    }
    let (Some(mut call), Some(mut bound)) = (
        expr.child_by_field_name("left").map(unparen),
        expr.child_by_field_name("right").map(unparen),
    ) else {
        return Ok(());
    };
    if call.kind() != "method_invocation" {
        std::mem::swap(&mut call, &mut bound);
        op = reverse(op);
    }
    if call.kind() != "method_invocation" || bound.kind() == "null_literal" {
        return Ok(());
    }
    let Some(name) = call.child_by_field_name("name") else {
        return Ok(());
    };
    if !matches!(&text[name.byte_range()], "length" | "size")
        || !call
            .child_by_field_name("arguments")
            .is_some_and(|args| children(args).next().is_none())
    {
        return Ok(());
    }
    let Some(number @ (0 | 1)) = constant(r, file, bound, text) else {
        return Ok(());
    };
    let Some(site) = r.db.reference_at(file, name.start_byte() as u32) else {
        return Ok(());
    };
    let Some(object) = call.child_by_field_name("object") else {
        return Ok(());
    };
    let raw = &text[expr.byte_range()];
    let receiver = &text[object.byte_range()];
    let comparison = match (op, number) {
        ("==", 0) | ("<", 1) => Some(""),
        ("!=", 0) | (">", 0) | (">=", 1) => Some("!"),
        _ => None,
    };
    if let Some(negation) = comparison
        && let Some(result) = r.no_arg_instance_result(site, "isEmpty")
        && (!report.enhanced
            || matches!(result.as_str(), "boolean" | "Boolean" | "java.lang.Boolean"))
    {
        warn(
            report,
            expr,
            text,
            expr.start_byte(),
            RULE,
            format!("'{raw}' can be replaced with '{negation}{receiver}.isEmpty()'"),
        )?;
    }
    // Non-negativity is a platform contract. User methods with similar
    // names do not have this guarantee.
    if number == 0
        && matches!(op, "<" | ">=" | "<=")
        && r.api_method(site, None).is_some_and(|m| {
            matches!(
                m.owner.as_str(),
                "java.lang.String"
                    | "java.lang.CharSequence"
                    | "java.util.Collection"
                    | "java.util.List"
                    | "java.util.Map"
                    | "java.util.Set"
            )
        })
    {
        if op == "<=" {
            warn(
                report,
                expr,
                text,
                operator.start_byte(),
                EQUALITY,
                "Can be replaced with equality".into(),
            )?;
        } else {
            warn(
                report,
                expr,
                text,
                expr.start_byte(),
                "ConstantValue",
                format!("Condition '{raw}' is always '{}'", op == ">="),
            )?;
        }
    }
    Ok(())
}
