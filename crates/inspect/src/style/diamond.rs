//! `Convert2Diamond` (`ExplicitTypeCanBeDiamondInspection`): detect explicit
//! type arguments on `new Foo<T>(...)` that can be replaced with `<>`.
use super::warn;
use crate::{Collector, flow::children};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const RULE: &str = "Convert2Diamond";

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    if level.is_some_and(|v| v < 7) {
        return Ok(());
    }
    // Skip anonymous classes (`new Foo<T>() { ... }`) to avoid Java < 9 false positives
    // and subtle diamond-anonymous type inference edge cases.
    let mut cursor = node.walk();
    if node
        .named_children(&mut cursor)
        .any(|c| c.kind() == "class_body")
    {
        return Ok(());
    }
    let Some(ty) = node.child_by_field_name("type") else {
        return Ok(());
    };
    if ty.kind() != "generic_type" {
        return Ok(());
    }
    let Some(type_args) = find_child_kind(ty, "type_arguments") else {
        return Ok(());
    };
    let raw_args = &text[type_args.byte_range()];
    let Some(inner) = raw_args
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .map(str::trim)
    else {
        return Ok(());
    };
    if inner.is_empty() || contains_annotation(type_args) {
        return Ok(());
    }
    // Require either a clear target type (variable decl, assignment, return) OR
    // constructor arguments whose inferred generic arguments match `inner`.
    let replaceable = target_type_arguments(r, file, node, text)
        .is_some_and(|expected| normalize_type_args(&expected) == normalize_type_args(inner))
        || ctor_args_infer_type_args(r, file, node, inner);
    if !replaceable {
        return Ok(());
    }
    let offset = type_args.start_byte() + 1;
    warn(
        report,
        node,
        text,
        offset,
        RULE,
        format!("Explicit type argument {inner} can be replaced with <>"),
    )
}

fn find_child_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|c| c.kind() == kind)
}

fn contains_annotation(node: Node<'_>) -> bool {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if matches!(n.kind(), "annotation" | "marker_annotation") {
            return true;
        }
        let mut c = n.walk();
        for ch in n.named_children(&mut c) {
            stack.push(ch);
        }
    }
    false
}

fn target_type_arguments(
    r: &mut Resolver<'_>,
    file: u32,
    new_expr: Node<'_>,
    text: &str,
) -> Option<String> {
    let mut cur = new_expr;
    let mut parent = cur.parent()?;
    while parent.kind() == "parenthesized_expression" {
        cur = parent;
        parent = cur.parent()?;
    }
    match parent.kind() {
        "variable_declarator" if parent.child_by_field_name("value") == Some(cur) => {
            let decl = parent.parent()?;
            if !matches!(
                decl.kind(),
                "local_variable_declaration" | "field_declaration"
            ) {
                return None;
            }
            let declared_ty = decl.child_by_field_name("type")?;
            extract_generic_args(declared_ty, text).map(str::to_owned)
        }
        "assignment_expression"
            if parent.child_by_field_name("right") == Some(cur)
                && parent
                    .child_by_field_name("operator")
                    .is_some_and(|op| op.kind() == "=") =>
        {
            let lhs = parent.child_by_field_name("left")?;
            let anchor = match lhs.kind() {
                "identifier" => lhs,
                "field_access" => lhs.child_by_field_name("field")?,
                _ => return None,
            };
            let site = r.db.reference_at(file, anchor.start_byte() as u32)?;
            let lhs_ty = r.inferred_type(site)?;
            extract_generic_args_from_str(&lhs_ty)
        }
        "return_statement" => {
            let mut anc = parent.parent();
            while let Some(a) = anc {
                match a.kind() {
                    "method_declaration" => {
                        let ret_ty = a.child_by_field_name("type")?;
                        return extract_generic_args(ret_ty, text).map(str::to_owned);
                    }
                    "lambda_expression" | "class_declaration" | "anonymous_class"
                    | "class_body" => return None,
                    _ => anc = a.parent(),
                }
            }
            None
        }
        _ => None,
    }
}

/// Checks if a single-type-parameter `new Foo<T>(arg)` has a constructor argument
/// whose inferred type already carries `<T>` (e.g. `new PageImpl<Vet>(List<Vet>)`).
fn ctor_args_infer_type_args(
    r: &mut Resolver<'_>,
    file: u32,
    new_expr: Node<'_>,
    inner: &str,
) -> bool {
    if inner.contains(',') || inner.contains('?') {
        return false;
    }
    let Some(args) = new_expr.child_by_field_name("arguments") else {
        return false;
    };
    let expected = normalize_type_args(inner);
    for arg in children(args) {
        let anchor = match arg.kind() {
            "method_invocation" => arg.child_by_field_name("name").unwrap_or(arg),
            "field_access" => arg.child_by_field_name("field").unwrap_or(arg),
            _ => arg,
        };
        if let Some(site) = r.db.reference_at(file, anchor.start_byte() as u32)
            && let Some(arg_ty) = r.inferred_type(site)
        {
            if let Some(arg_generic) = extract_generic_args_from_str(&arg_ty) {
                let simple = arg_generic.rsplit('.').next().unwrap_or(&arg_generic);
                if normalize_type_args(simple) == expected
                    || normalize_type_args(&arg_generic) == expected
                {
                    return true;
                }
            }
            let raw_simple = arg_ty.split('<').next().unwrap_or(&arg_ty);
            let raw_simple = raw_simple.rsplit('.').next().unwrap_or(raw_simple);
            if normalize_type_args(raw_simple) == expected {
                return true;
            }
        }
    }
    false
}

fn extract_generic_args_from_str(ty: &str) -> Option<String> {
    let start = ty.find('<')?;
    let end = ty.rfind('>')?;
    if end <= start + 1 {
        return None;
    }
    let inner = ty[start + 1..end].trim();
    if inner.is_empty() {
        return None;
    }
    // Convert FQN type arguments to simple names for matching (`java.io.Serializable` -> `Serializable`).
    let simplified = inner
        .split(',')
        .map(|part| {
            let p = part.trim();
            if p.contains('<') || p.contains(' ') {
                p.to_owned()
            } else {
                p.rsplit('.').next().unwrap_or(p).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(simplified)
}

fn extract_generic_args<'a>(ty: Node<'a>, text: &'a str) -> Option<&'a str> {
    if ty.kind() != "generic_type" {
        return None;
    }
    let args = find_child_kind(ty, "type_arguments")?;
    let raw = &text[args.byte_range()];
    raw.strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn normalize_type_args(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
