//! A lambda parameter is a local declaration whose scope is exactly the
//! lambda body. Its inferred type must not be cached across source snapshots.
use crate::{
    Expr, FunctionalKind, FunctionalSite, FunctionalTarget as Target, Kind,
    parse::{Extractor, field},
    uses::{expr, reference_member},
};
use tree_sitter::Node;

pub(super) fn visit(x: &mut Extractor<'_>, node: Node<'_>, owner: Option<u32>) {
    let Some(params) = field(node, "parameters") else {
        return;
    };
    let Some(body) = field(node, "body") else {
        return;
    };
    let start = node.start_byte() as u32;
    let mut arity = 0u16;
    let mut add = |p: Node<'_>| {
        if p.is_extra() || arity == u16::MAX {
            return;
        }
        let (name, ty) = match p.kind() {
            "identifier" => (p, String::new()),
            "formal_parameter" | "spread_parameter" => {
                let Some(param) = super::parameter(x, p) else {
                    return;
                };
                let Some(name) = p.named_descendant_for_byte_range(
                    param.at.start as usize,
                    param.at.end as usize,
                ) else {
                    return;
                };
                (name, param.ty)
            }
            _ => return,
        };
        let mut local = x.symbol(Kind::Local, p, name, owner);
        local.extent = body.start_byte() as u32..body.end_byte() as u32;
        local.ty = ty;
        local.value = Expr::LambdaInput(start, arity);
        x.add(local);
        arity += 1;
    };
    if params.kind() == "identifier" {
        add(params);
    } else {
        for p in params.named_children(&mut params.walk()) {
            add(p);
        }
    }
    // Declaration-only units still need the parameter symbols above: local
    // IDs must be identical to the full parse, even for nested declarations.
    if !x.references {
        return;
    }
    let result = if body.kind() == "block" {
        let mut cursor = body.walk();
        let mut stmts = body.named_children(&mut cursor).filter(|n| !n.is_extra());
        match (stmts.next(), stmts.next()) {
            (Some(stmt), None) if stmt.kind() == "return_statement" => expr(
                x,
                stmt.named_children(&mut stmt.walk())
                    .find(|n| !n.is_extra()),
            ),
            _ => Expr::Unknown,
        }
    } else {
        expr(x, Some(body))
    };
    let target = target(x, node).unwrap_or(Target::Unknown);
    x.unit.functions.push((
        start,
        FunctionalSite {
            kind: FunctionalKind::Lambda(arity),
            target,
            result,
        },
    ));
}

fn target(x: &Extractor<'_>, mut n: Node<'_>) -> Option<Target> {
    let declared = |node| field(node, "type").map(|t| Target::Declared(x.text(t).to_owned()));
    for _ in 0..48 {
        let parent = n.parent()?;
        match parent.kind() {
            "variable_declarator" => return declared(parent.parent()?),
            "cast_expression" => return declared(parent),
            "assignment_expression" => {
                return match expr(x, field(parent, "left")) {
                    Expr::Ref(offset) => Some(Target::Assigned(offset)),
                    _ => None,
                };
            }
            "lambda_expression" => return Some(Target::Outer(parent.start_byte() as u32)),
            "argument_list" => {
                let method = parent.parent()?;
                let call = match method.kind() {
                    "method_invocation" => field(method, "name")?,
                    "object_creation_expression" => {
                        let mut ty = field(method, "type")?;
                        if ty.kind() == "generic_type" {
                            ty = ty.named_child(0)?;
                        }
                        if ty.kind() == "scoped_type_identifier" {
                            ty = ty.named_child(ty.named_child_count().checked_sub(1)? as u32)?;
                        }
                        ty
                    }
                    _ => return None,
                }
                .start_byte() as u32;
                let index = parent
                    .named_children(&mut parent.walk())
                    .filter(|child| !child.is_extra())
                    .position(|arg| arg == n)?
                    .try_into()
                    .ok()?;
                return Some(Target::Argument { call, index });
            }
            "return_statement" => {
                let mut current = parent;
                for _ in 0..64 {
                    current = current.parent()?;
                    match current.kind() {
                        "method_declaration" => return declared(current),
                        "lambda_expression" => {
                            return Some(Target::Outer(current.start_byte() as u32));
                        }
                        "class_body" | "constructor_declaration" => return None,
                        _ => {}
                    }
                }
                return None;
            }
            "parenthesized_expression" | "ternary_expression" => n = parent,
            _ => return None,
        }
    }
    None
}

/// A reference's target type comes from the same context as a lambda.
/// Record the actual member identifier, not the start of its qualifier.
pub(super) fn reference(x: &mut Extractor<'_>, node: Node<'_>) {
    let mut cursor = node.walk();
    let Some(qualifier) = node.named_children(&mut cursor).find(|n| !n.is_extra()) else {
        return;
    };
    let Some(member) = reference_member(node) else {
        return;
    };
    let offset = member.start_byte() as u32;
    let result = match member.kind() {
        "identifier" => Expr::Ref(offset),
        "new" => Expr::Typed(x.text(qualifier).into()),
        _ => return,
    };
    let type_qualifier = matches!(
        qualifier.kind(),
        "type_identifier" | "generic_type" | "scoped_type_identifier" | "array_type"
    );
    let kind = match member.kind() {
        "new" if let Some(token) = super::anonymous::terminal_type(qualifier) => {
            FunctionalKind::ConstructorRef {
                token: token.start_byte() as u32,
            }
        }
        _ => FunctionalKind::MethodRef { type_qualifier },
    };
    let target = target(x, node).unwrap_or(Target::Unknown);
    x.unit.functions.push((
        offset,
        FunctionalSite {
            kind,
            result,
            target,
        },
    ));
}
