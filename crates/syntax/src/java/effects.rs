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

/// Mirrors IDEA's `MethodReturnInferenceVisitor` for `@Nullable` return inference:
/// returns `true` if a non-overridable reference-returning method body can directly
/// return `null` (via `return null;`, a ternary returning `null`, or a local variable
/// initialized/assigned `null` without a dominating non-null guard).
pub(super) fn inferred_nullable_return(method: Node<'_>, src: &str) -> bool {
    let Some(body) = field(method, "body") else {
        return false;
    };
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "lambda_expression"
            | "class_body" => continue,
            "return_statement" => {
                if let Some(expr) = first(node)
                    && expr_can_be_null(expr, body, src)
                {
                    return true;
                }
                continue;
            }
            _ => {}
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    false
}

fn unwrap_parens_casts<'a>(mut node: Node<'a>) -> Node<'a> {
    loop {
        match node.kind() {
            "parenthesized_expression" => match first(node) {
                Some(inner) => node = inner,
                None => return node,
            },
            "cast_expression" => match field(node, "value") {
                Some(inner) => node = inner,
                None => return node,
            },
            _ => return node,
        }
    }
}

fn expr_can_be_null(expr: Node<'_>, body: Node<'_>, src: &str) -> bool {
    let expr = unwrap_parens_casts(expr);
    match expr.kind() {
        "null_literal" => true,
        "ternary_expression" => {
            field(expr, "consequence").is_some_and(|e| expr_can_be_null(e, body, src))
                || field(expr, "alternative").is_some_and(|e| expr_can_be_null(e, body, src))
        }
        "identifier" => {
            let name = &src[expr.byte_range()];
            local_may_be_null(body, expr, name, src)
        }
        _ => false,
    }
}

fn local_may_be_null(body: Node<'_>, ret_ident: Node<'_>, name: &str, src: &str) -> bool {
    // Only check a local declared directly in `body` (e.g. `T x = null; if (...) { x = ...; } return x;`)
    // that is initialized to `null` (or assigned `null`) and not unconditionally reassigned before `ret_ident`.
    let before = ret_ident.start_byte();
    let mut null_init_stmt: Option<usize> = None;
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        if node.start_byte() >= before {
            continue;
        }
        match node.kind() {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "lambda_expression"
            | "class_body" => continue,
            "local_variable_declaration" => {
                let mut c = node.walk();
                for ch in node.named_children(&mut c) {
                    if ch.kind() == "variable_declarator"
                        && field(ch, "name").is_some_and(|n| &src[n.byte_range()] == name)
                        && field(ch, "value")
                            .map(unwrap_parens_casts)
                            .is_some_and(|v| v.kind() == "null_literal")
                    {
                        null_init_stmt = Some(node.end_byte());
                    }
                }
            }
            _ => {}
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    let Some(init_end) = null_init_stmt else {
        return false;
    };
    // If the return is directly inside `body` (not guarded by an `if (x != null)`), and no
    // top-level unconditional assignment to `name` occurs between `init_end` and `before`, it may be null.
    let mut cur = ret_ident;
    while let Some(p) = cur.parent() {
        if p.id() == body.id() {
            break;
        }
        if matches!(p.kind(), "if_statement" | "while_statement") {
            return false;
        }
        cur = p;
    }
    let mut c = body.walk();
    for stmt in body.named_children(&mut c) {
        if stmt.start_byte() < init_end || stmt.start_byte() >= before {
            continue;
        }
        if stmt.kind() == "expression_statement"
            && let Some(assign) = first(stmt)
            && assign.kind() == "assignment_expression"
            && field(assign, "left")
                .map(unwrap_parens_casts)
                .is_some_and(|l| l.kind() == "identifier" && &src[l.byte_range()] == name)
        {
            return false;
        }
    }
    true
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
