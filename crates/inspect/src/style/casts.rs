use super::{Checks, Collector, children, warn};
use crate::source::unparen;
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use tree_sitter::Node;

pub(super) const RULE: &str = "RedundantCast";
pub(super) const UNCHECKED: &str = "UNCHECKED_WARNING";

impl Checks {
    pub(crate) fn cast(
        &self,
        report: &mut Collector<'_>,
        resolver: &mut Resolver<'_>,
        owner: SymbolId,
        node: Node<'_>,
        text: &str,
    ) -> Result<()> {
        if !(self.casts || self.unchecked_cast)
            || report.problems.len() >= 1000
            || node.byte_range().len() > 4096
        {
            return Ok(());
        }
        let (Some(ty), Some(value)) = (
            node.child_by_field_name("type"),
            node.child_by_field_name("value"),
        ) else {
            return Ok(());
        };
        if self.casts && resolver.redundant_cast(owner, text, node) {
            let label = operand(value, text, 0);
            let name = &text[ty.byte_range()];
            warn(
                report,
                node,
                text,
                ty.start_byte(),
                RULE,
                format!("Casting '{label}' to '{name}' is redundant"),
            )?;
            return Ok(());
        }
        if self.unchecked_cast && self.level.is_none_or(|v| v >= 5) {
            check_unchecked_cast(report, resolver, owner, node, ty, value, text)?;
        }
        Ok(())
    }
}

/// Mirrors IDEA's `UncheckedWarningLocalInspection.visitTypeCastExpression`:
/// casting a non-null `java.lang.Object` expression to an in-scope type parameter
/// `T` is always an unchecked cast per JLS §5.5.2.
fn check_unchecked_cast(
    report: &mut Collector<'_>,
    resolver: &mut Resolver<'_>,
    owner: SymbolId,
    cast: Node<'_>,
    ty: Node<'_>,
    value: Node<'_>,
    text: &str,
) -> Result<()> {
    if ty.kind() != "type_identifier" {
        return Ok(());
    }
    let cast_name = text[ty.byte_range()].trim();
    if !is_type_param_in_scope(resolver, owner, cast_name) {
        return Ok(());
    }
    let expr = unparen(value);
    if expr.kind() == "null_literal" {
        return Ok(());
    }
    let Some(expr_ty) = expr_object_type(resolver, owner.file, expr, text) else {
        return Ok(());
    };
    if expr_ty == "java.lang.Object" {
        warn(
            report,
            cast,
            text,
            cast.start_byte(),
            UNCHECKED,
            format!("Unchecked cast: 'java.lang.Object' to '{cast_name}'"),
        )?;
    }
    Ok(())
}

fn is_type_param_in_scope(resolver: &Resolver<'_>, owner: SymbolId, name: &str) -> bool {
    let mut cur = Some(owner);
    while let Some(id) = cur {
        let sym = resolver.db.symbol(id);
        if sym.type_params.iter().any(|tp| tp == name) {
            return true;
        }
        cur = sym.owner.map(|local| SymbolId {
            file: id.file,
            local,
        });
    }
    false
}

fn expr_object_type(
    resolver: &mut Resolver<'_>,
    file: u32,
    expr: Node<'_>,
    text: &str,
) -> Option<String> {
    let anchor = match expr.kind() {
        "method_invocation" => expr.child_by_field_name("name").unwrap_or(expr),
        "field_access" => expr.child_by_field_name("field").unwrap_or(expr),
        "identifier" => expr,
        _ => return None,
    };
    let site = resolver.db.reference_at(file, anchor.start_byte() as u32)?;
    if let Some(ty) = resolver.inferred_type(site) {
        return matches!(ty.as_str(), "Object" | "java.lang.Object")
            .then(|| "java.lang.Object".to_owned());
    }
    // Fallback for inherited JDK platform methods returning `java.lang.Object`
    // (e.g. `ObjectInputStream.readObject()` on a workspace subclass).
    if expr.kind() == "method_invocation"
        && let Some(args) = expr.child_by_field_name("arguments")
        && let Some(recv) = resolver.receiver_type(site)
    {
        let mname = &text[anchor.byte_range()];
        let argc = children(args).count();
        let raw_cls = recv.split('<').next().unwrap_or(&recv).trim();
        let owner_local = resolver.db.reference(site).owner().unwrap_or(0);
        let fqn = resolver.type_name(
            SymbolId {
                file,
                local: owner_local,
            },
            raw_cls,
        );
        let mut queue = std::collections::VecDeque::from([fqn]);
        let mut visited = std::collections::HashSet::new();
        while let Some(cur) = queue.pop_front() {
            if !visited.insert(cur.clone()) || visited.len() > 32 {
                continue;
            }
            if let Some(cls) = rivo_java_se::generics::class(&cur, None) {
                for m in cls.methods(mname) {
                    if let Some(sig) = m.signature()
                        && sig.inputs.len() == argc
                        && sig.output.dimensions == 0
                        && sig.output.name == "java.lang.Object"
                    {
                        return Some("java.lang.Object".to_owned());
                    }
                }
                for sup in &cls.parents {
                    queue.push_back(sup.name.clone());
                }
            } else if let [ws_id] = resolver.db.types_named(&cur) {
                for parent in &resolver.db.symbol(*ws_id).parents {
                    let raw = parent.split('<').next().unwrap_or(parent).trim();
                    let next = resolver.type_name(*ws_id, raw);
                    queue.push_back(next);
                }
            }
        }
    }
    None
}

// IDEA shows an expression preview with binary operator spacing. Leave
// quoted text intact and avoid including an entire lambda body.
fn operand(node: Node<'_>, text: &str, depth: u8) -> String {
    let render = |n| operand(n, text, depth + 1);
    if depth < 16 {
        match node.kind() {
            "parenthesized_expression" => {
                if let Some(child) = children(node).next() {
                    return format!("({})", render(child));
                }
            }
            "binary_expression" => {
                if let Some(left) = node.child_by_field_name("left")
                    && let Some(op) = node.child_by_field_name("operator")
                    && let Some(right) = node.child_by_field_name("right")
                {
                    return format!("{} {} {}", render(left), op.kind(), render(right));
                }
            }
            "ternary_expression" => {
                if let Some(test) = node.child_by_field_name("condition")
                    && let Some(yes) = node.child_by_field_name("consequence")
                    && let Some(no) = node.child_by_field_name("alternative")
                {
                    return format!("{} ? {} : {}", render(test), render(yes), render(no));
                }
            }
            "method_invocation" => {
                if let Some(args) = node.child_by_field_name("arguments")
                    && children(args).next().is_some()
                {
                    return format!("{}(...)", &text[node.start_byte()..args.start_byte()]);
                }
            }
            "lambda_expression" => {
                if let Some(params) = node.child_by_field_name("parameters") {
                    return format!("{} -> {{...}}", &text[params.byte_range()]);
                }
            }
            _ => {}
        }
    }
    text[node.byte_range()].to_owned()
}
