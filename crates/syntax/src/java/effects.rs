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
/// initialized/assigned `null` without a dominating non-null guard), excluding returns
/// that are purely parameter null-forwarding (`if (p == null) return null;` /
/// `p == null ? null : nonNull`), which IDEA models as a `null -> null` contract rather
/// than unconditional `@Nullable`.
pub(super) fn inferred_nullable_return(method: Node<'_>, src: &str) -> bool {
    let Some(body) = field(method, "body") else {
        return false;
    };
    let params = method_param_names(method, src);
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
                    && expr_can_be_null(expr, body, src, &params)
                    && !guarded_by_param_null_check(node, body, src, &params)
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

fn method_param_names<'a>(method: Node<'_>, src: &'a str) -> Vec<&'a str> {
    let Some(list) = field(method, "parameters") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut c = list.walk();
    for ch in list.named_children(&mut c) {
        if matches!(ch.kind(), "formal_parameter" | "spread_parameter") {
            if let Some(n) = field(ch, "name") {
                out.push(&src[n.byte_range()]);
            } else {
                let mut pc = ch.walk();
                for sub in ch.named_children(&mut pc) {
                    if sub.kind() == "variable_declarator"
                        && let Some(n) = field(sub, "name")
                    {
                        out.push(&src[n.byte_range()]);
                    }
                }
            }
        }
    }
    out
}

fn condition_tests_param_null(
    cond: Node<'_>,
    src: &str,
    params: &[&str],
    expect_null: bool,
) -> bool {
    let cond = unwrap_parens_casts(cond);
    if cond.kind() == "binary_expression"
        && let Some(op) = field(cond, "operator")
        && let Some(left) = field(cond, "left").map(unwrap_parens_casts)
        && let Some(right) = field(cond, "right").map(unwrap_parens_casts)
    {
        let op_str = &src[op.byte_range()];
        let want_op = if expect_null { "==" } else { "!=" };
        if op_str == want_op {
            let (id, lit) = if left.kind() == "null_literal" {
                (right, left)
            } else {
                (left, right)
            };
            if lit.kind() == "null_literal"
                && id.kind() == "identifier"
                && params.contains(&&src[id.byte_range()])
            {
                return true;
            }
        }
    }
    false
}

fn guarded_by_param_null_check(ret: Node<'_>, body: Node<'_>, src: &str, params: &[&str]) -> bool {
    if params.is_empty() {
        return false;
    }
    let mut cur = ret;
    while let Some(parent) = cur.parent() {
        if parent == body {
            break;
        }
        if parent.kind() == "if_statement" {
            let in_then = field(parent, "consequence").is_some_and(|c| c == cur);
            let in_else = field(parent, "alternative").is_some_and(|a| a == cur);
            if let Some(cond) = field(parent, "condition") {
                if in_then && condition_tests_param_null(cond, src, params, true) {
                    return true;
                }
                if in_else && condition_tests_param_null(cond, src, params, false) {
                    return true;
                }
            }
        }
        if parent.kind() != "block" && parent.kind() != "if_statement" {
            break;
        }
        cur = parent;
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

fn expr_can_be_null(expr: Node<'_>, body: Node<'_>, src: &str, params: &[&str]) -> bool {
    let expr = unwrap_parens_casts(expr);
    match expr.kind() {
        "null_literal" => true,
        "ternary_expression" => {
            let cond = field(expr, "condition");
            let then_is_param_null = cond
                .is_some_and(|c| condition_tests_param_null(c, src, params, true))
                && field(expr, "consequence")
                    .map(unwrap_parens_casts)
                    .is_some_and(|e| e.kind() == "null_literal");
            let else_is_param_null = cond
                .is_some_and(|c| condition_tests_param_null(c, src, params, false))
                && field(expr, "alternative")
                    .map(unwrap_parens_casts)
                    .is_some_and(|e| e.kind() == "null_literal");
            let check_then = !then_is_param_null
                && field(expr, "consequence")
                    .is_some_and(|e| expr_can_be_null(e, body, src, params));
            let check_else = !else_is_param_null
                && field(expr, "alternative")
                    .is_some_and(|e| expr_can_be_null(e, body, src, params));
            check_then || check_else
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
