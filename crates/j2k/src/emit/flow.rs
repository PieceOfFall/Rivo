//! A nullable parameter must not become a Kotlin entry check just because
//! a later path dereferences it. Look only at the first observable expression.
//! Within a method, rely on Kotlin smart casts for stable parameters guarded
//! by an explicit Java null check.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Parameter {
    Required,
    Stable,
    Reassigned,
}

fn literal(n: Node<'_>) -> bool {
    n.kind().ends_with("_literal") || matches!(n.kind(), "false" | "true")
}

fn unwrapped(mut n: Node<'_>) -> Node<'_> {
    while n.kind() == "parenthesized_expression" && n.named_child_count() == 1 {
        n = n.named_child(0).unwrap();
    }
    n
}
fn exits(mut n: Node<'_>) -> bool {
    if n.kind() == "block"
        && let Some(last) = n.named_child(n.named_child_count().saturating_sub(1) as u32)
    {
        n = last;
    }
    matches!(n.kind(), "return_statement" | "throw_statement")
}

impl Writer<'_> {
    pub(super) fn required_at_entry(&self, body: Node<'_>, name: &str, ty: &str) -> bool {
        let array = ty.ends_with("[]");
        if !array
            && !matches!(
                ty,
                "String" | "java.lang.String" | "CharSequence" | "java.lang.CharSequence"
            )
        {
            return false;
        }
        let is_param = |n: Node<'_>| n.kind() == "identifier" && self.text(n) == name;
        for statement in named(body) {
            let mut e = match statement.kind() {
                _ if comment(statement) => continue,
                "local_variable_declaration"
                    if statement
                        .children_by_field_name("declarator", &mut statement.walk())
                        .all(|v| v.child_by_field_name("value").is_none_or(literal)) =>
                {
                    continue;
                }
                "return_statement" | "expression_statement" => statement.named_child(0),
                "enhanced_for_statement" => {
                    return array && statement.child_by_field_name("value").is_some_and(is_param);
                }
                "if_statement" => statement.child_by_field_name("condition"),
                _ => return false,
            };
            while let Some(expr) = e {
                let expr = unwrapped(expr);
                e = match expr.kind() {
                    "ternary_expression" => expr.child_by_field_name("condition"),
                    "binary_expression" => {
                        let left = expr.child_by_field_name("left");
                        if left.is_some_and(literal)
                            && !expr
                                .child_by_field_name("operator")
                                .is_some_and(|op| matches!(op.kind(), "&&" | "||"))
                        {
                            expr.child_by_field_name("right")
                        } else {
                            left
                        }
                    }
                    "method_invocation" if !array => {
                        return expr.child_by_field_name("object").is_some_and(is_param)
                            && self.name(expr).is_ok_and(|s| {
                                matches!(
                                    s,
                                    "trim"
                                        | "length"
                                        | "isEmpty"
                                        | "charAt"
                                        | "substring"
                                        | "toString"
                                )
                            })
                            && expr
                                .child_by_field_name("arguments")
                                .is_some_and(|args| named(args).into_iter().all(literal));
                    }
                    "array_access" if array => {
                        return expr.child_by_field_name("array").is_some_and(is_param)
                            && expr.child_by_field_name("index").is_some_and(literal);
                    }
                    "field_access" if array => {
                        return expr.child_by_field_name("object").is_some_and(is_param)
                            && expr
                                .child_by_field_name("field")
                                .is_some_and(|f| self.text(f) == "length");
                    }
                    _ => return false,
                };
            }
            return false;
        }
        false
    }

    /// Does the condition guarantee the name is non-null on this edge?
    fn nonnull_edge(&self, condition: Node<'_>, name: &str, taken: bool) -> bool {
        let c = unwrapped(condition);
        if c.kind() != "binary_expression" {
            return false;
        }
        let (Some(a), Some(op), Some(b)) = (
            c.child_by_field_name("left"),
            c.child_by_field_name("operator"),
            c.child_by_field_name("right"),
        ) else {
            return false;
        };
        let is_arg = |n: Node<'_>| n.kind() == "identifier" && self.text(n) == name;
        let matches =
            (is_arg(a) && b.kind() == "null_literal") || (is_arg(b) && a.kind() == "null_literal");
        matches && op.kind() == if taken { "!=" } else { "==" }
    }

    pub(super) fn known_nonnull(&self, use_site: Node<'_>, decl: Node<'_>) -> bool {
        match self.parameters.get(&decl.start_byte()) {
            Some(Parameter::Required) => return true,
            Some(Parameter::Stable) => {}
            _ => return false,
        }
        let name = self.text(use_site);
        let mut node = use_site;
        while let Some(parent) = node.parent() {
            match parent.kind() {
                "method_declaration"
                | "constructor_declaration"
                | "lambda_expression"
                | "class_body" => break,
                "if_statement" | "ternary_expression" => {
                    let yes = parent.child_by_field_name("consequence") == Some(node);
                    if (yes || parent.child_by_field_name("alternative") == Some(node))
                        && parent
                            .child_by_field_name("condition")
                            .is_some_and(|c| self.nonnull_edge(c, name, yes))
                    {
                        return true;
                    }
                }
                "binary_expression" if parent.child_by_field_name("right") == Some(node) => {
                    if let (Some(op), Some(left)) = (
                        parent.child_by_field_name("operator"),
                        parent.child_by_field_name("left"),
                    ) && matches!(op.kind(), "&&" | "||")
                        && self.nonnull_edge(left, name, op.kind() == "&&")
                    {
                        return true;
                    }
                }
                "block" | "constructor_body" => {
                    for stmt in parent
                        .named_children(&mut parent.walk())
                        .take_while(|s| s.start_byte() < node.start_byte())
                    {
                        if stmt.kind() == "if_statement"
                            && stmt.child_by_field_name("alternative").is_none()
                            && stmt.child_by_field_name("consequence").is_some_and(exits)
                            && stmt
                                .child_by_field_name("condition")
                                .is_some_and(|c| self.nonnull_edge(c, name, false))
                        {
                            return true;
                        }
                    }
                }
                _ => {}
            }
            node = parent;
        }
        false
    }
}
