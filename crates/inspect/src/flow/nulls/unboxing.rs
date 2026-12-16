//! Only Java conversions to a primitive require unboxing. Equality
//! between references and concatenation with strings are null-safe.
use super::{Flow, Node, Value, bare, operator, primitive};
use crate::flow::Returns;

fn is_wrapper(ty: &str) -> bool {
    matches!(
        ty.strip_prefix("java.lang.").unwrap_or(ty),
        "Boolean" | "Byte" | "Character" | "Short" | "Integer" | "Long" | "Float" | "Double"
    )
}

pub(super) fn primitive_name(ty: &str) -> bool {
    matches!(
        ty,
        "boolean" | "byte" | "char" | "short" | "int" | "long" | "float" | "double"
    )
}

impl Flow<'_> {
    pub(in crate::flow) fn check_unboxing(&mut self, n: Node<'_>) {
        let Some(i) = self.slot(n) else { return };
        if !is_wrapper(self.locals[i].ty) {
            return;
        }
        let mut expr = n;
        while let Some(p) = expr
            .parent()
            .filter(|p| p.kind() == "parenthesized_expression")
        {
            expr = p;
        }
        let Some(p) = expr.parent() else { return };
        let convert = match p.kind() {
            "return_statement" => {
                self.returns == Returns::Value
                    && self.checks.as_ref().is_some_and(|c| c.primitive_return)
            }
            "local_variable_declaration" | "cast_expression" => {
                p.child_by_field_name("type").is_some_and(primitive)
            }
            "variable_declarator" => p
                .parent()
                .and_then(|d| d.child_by_field_name("type"))
                .is_some_and(primitive),
            "assignment_expression" => p
                .child_by_field_name("left")
                .and_then(|v| self.slot(v))
                .is_some_and(|j| primitive_name(self.locals[j].ty)),
            "if_statement" | "do_statement" | "while_statement" | "for_statement"
            | "ternary_expression" => p.child_by_field_name("condition") == Some(expr),
            "unary_expression" | "update_expression" | "dimensions_expr" => true,
            "array_access" => p.child_by_field_name("index") == Some(expr),
            "binary_expression" => {
                let op = operator(p);
                let other = if p.child_by_field_name("left") == Some(expr) {
                    p.child_by_field_name("right")
                } else {
                    p.child_by_field_name("left")
                };
                match op {
                    Some("==" | "!=" | "+") => other.is_some_and(|other| {
                        let other = bare(other);
                        if let Some(j) = self.slot(other) {
                            let ty = self.locals[j].ty;
                            return primitive_name(ty) || (op == Some("+") && is_wrapper(ty));
                        }
                        matches!(
                            other.kind(),
                            "true"
                                | "false"
                                | "decimal_integer_literal"
                                | "character_literal"
                                | "decimal_floating_point_literal"
                                | "hex_integer_literal"
                                | "binary_integer_literal"
                                | "octal_integer_literal"
                        )
                    }),
                    _ => true,
                }
            }
            _ => false,
        };
        if convert {
            if self.path.facts.get(i) == Value::Null
                && !matches!(
                    p.kind(),
                    "ternary_expression"
                        | "if_statement"
                        | "while_statement"
                        | "do_statement"
                        | "for_statement"
                )
            {
                self.known_null(n);
            }
            self.unbox(n);
        } else if self.path.facts.get(i) == Value::Null
            && p.kind() == "binary_expression"
            && matches!(operator(p), Some("+" | "==" | "!="))
            && !["left", "right"].iter().any(|k| {
                p.child_by_field_name(k)
                    .is_some_and(|v| bare(v).kind() == "null_literal")
            })
        {
            self.known_null(n);
        }
    }
}
