//! Compact source evidence for getter, unused-result and write-only checks.
//! A new snapshot must still bind every field, method and parameter reference.
use super::{Node, field};
use crate::SimpleBody;

fn first(n: Node<'_>) -> Option<Node<'_>> {
    n.named_children(&mut n.walk())
        .find(|child| !child.is_extra())
}

fn member(n: Node<'_>) -> Option<u32> {
    let name = match n.kind() {
        "identifier" => n,
        "field_access" if field(n, "object")?.kind() == "this" => field(n, "field")?,
        _ => return None,
    };
    Some(name.start_byte() as u32)
}

fn literal(n: Node<'_>) -> bool {
    matches!(
        n.kind(),
        "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal"
            | "true"
            | "false"
    )
}

fn input(n: Node<'_>) -> Option<Option<u32>> {
    if literal(n) {
        Some(None)
    } else {
        Some(Some(member(n)?))
    }
}

fn update(n: Node<'_>, returns_this: bool) -> Option<SimpleBody> {
    let (target, rhs) = match n.kind() {
        "update_expression" => (first(n)?, None),
        "assignment_expression" => {
            let right = field(n, "right")?;
            let argument = if right.kind() == "method_invocation"
                && field(right, "object")?.kind() == "identifier"
                && first(field(right, "arguments")?).is_none()
            {
                Some(field(right, "name")?.start_byte() as u32)
            } else {
                input(right)?
            };
            (field(n, "left")?, argument)
        }
        _ => return None,
    };
    Some(SimpleBody::Updates {
        field: member(target)?,
        input: rhs,
        returns_this,
    })
}

pub(super) fn classify(method: Node<'_>) -> Option<SimpleBody> {
    let body = field(method, "body")?;
    let mut cursor = body.walk();
    let mut statements = body.named_children(&mut cursor).filter(|n| !n.is_extra());
    let one = statements.next();
    if method.kind() == "constructor_declaration" {
        return one.is_none().then_some(SimpleBody::EmptyConstructor);
    }
    let statement = one?;
    let value = first(statement)?;
    let two = statements.next();
    if statement.kind() == "expression_statement" {
        let returns_this = if let Some(second) = two {
            if second.kind() != "return_statement" || statements.next().is_some() {
                return None;
            }
            let last = first(second)?;
            match last.kind() {
                "this" => true,
                _ if literal(last) => false,
                _ => return None,
            }
        } else {
            false
        };
        return update(value, returns_this);
    }
    if statement.kind() != "return_statement" || two.is_some() {
        return None;
    }
    if literal(value) || matches!(value.kind(), "null_literal" | "string_literal") {
        return Some(SimpleBody::ReturnsLiteral);
    }
    if let Some(at) = member(value) {
        return Some(SimpleBody::ReturnsMember(at));
    }
    if value.kind() == "binary_expression"
        && matches!(
            field(value, "operator")?.kind(),
            "+" | "-" | "*" | "&" | "|" | "^" | "<<" | ">>" | ">>>"
        )
    {
        return Some(SimpleBody::Computes {
            left: input(field(value, "left")?)?,
            right: input(field(value, "right")?)?,
        });
    }
    update(value, false)
}

/// An instance initializer can publish this before the first call. Even a
/// bare method call can carry this as its implicit receiver.
pub(super) fn may_publish_instance(class: Node<'_>) -> bool {
    let Some(body) = field(class, "body") else {
        return true;
    };
    body.named_children(&mut body.walk())
        .any(|part| match part.kind() {
            "block" => first(part).is_some(),
            "field_declaration" => part.named_children(&mut part.walk()).any(|child| {
                child.kind() == "variable_declarator"
                    && field(child, "value").is_some_and(|value| {
                        !literal(value)
                            && !matches!(value.kind(), "string_literal" | "null_literal")
                    })
            }),
            _ => false,
        })
}
