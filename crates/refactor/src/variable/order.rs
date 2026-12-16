//! Check every edge from the selection to its enclosing statement. Extraction
//! must keep both the number of evaluations and their order (JLS 15.7).
use super::{Selection, invalid};
use crate::Stop;
use anyhow::Result;
use rivo_java::Resolver;
use rivo_syntax::Kind;
use tree_sitter::Node;

fn order() -> Stop {
    Stop::new(
        "evaluation_order",
        "Moving this expression ahead of its statement could change the order or number of evaluations. Select the whole expression or introduce a block first.",
    )
}

impl Selection<'_, '_> {
    // A literal or a primitive local has no class initialization, unboxing,
    // user conversion, volatile read, dereference or other observable effect.
    fn inert(&self, node: Node<'_>, resolver: &mut Resolver<'_>) -> bool {
        match node.kind() {
            "true"
            | "false"
            | "null_literal"
            | "character_literal"
            | "string_literal"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal" => true,
            "identifier" => {
                let Some(id) = self
                    .db
                    .reference_at(self.method.file, node.start_byte() as u32)
                else {
                    return false;
                };
                let Some(def) = resolver.definition(id) else {
                    return false;
                };
                (def.parameter.is_some() || self.db.symbol(def.symbol).kind == Kind::Local)
                    && matches!(
                        resolver.inferred_type(id).as_deref(),
                        Some(
                            "int"
                                | "long"
                                | "short"
                                | "char"
                                | "byte"
                                | "float"
                                | "double"
                                | "boolean"
                        )
                    )
            }
            _ => false,
        }
    }

    fn simple_receiver(&self, object: Node<'_>, resolver: &mut Resolver<'_>) -> bool {
        if matches!(object.kind(), "this" | "super") {
            return true;
        }
        if object.kind() != "identifier" {
            return false;
        }
        let Some(id) = self
            .db
            .reference_at(self.method.file, object.start_byte() as u32)
        else {
            return false;
        };
        resolver.definition(id).is_some_and(|d| {
            let kind = self.db.symbol(d.symbol).kind;
            d.parameter.is_some() || kind == Kind::Local || kind.is_type()
        })
    }

    pub(super) fn anchor(&self, resolver: &mut Resolver<'_>) -> Result<usize> {
        self.inspect_expression()?;
        let mut n = self.expr;
        for _ in 0..96 {
            let p = n.parent().ok_or_else(invalid)?;
            let field = |name: &str| p.child_by_field_name(name);
            let at = |name: &str| field(name) == Some(n);
            let operator = || field("operator").map(|token| &self.text[token.byte_range()]);
            match p.kind() {
                "block"
                    if matches!(
                        n.kind(),
                        "return_statement"
                            | "expression_statement"
                            | "local_variable_declaration"
                            | "throw_statement"
                            | "if_statement"
                            | "synchronized_statement"
                    ) =>
                {
                    return Ok(n.start_byte());
                }
                "return_statement"
                | "throw_statement"
                | "parenthesized_expression"
                | "unary_expression" => {}
                "if_statement" if at("condition") => {}
                "synchronized_statement" if n.kind() == "parenthesized_expression" => {}
                "expression_statement"
                    if n != self.expr
                        && matches!(n.kind(), "assignment_expression" | "method_invocation") => {}
                "cast_expression" if at("value") => {}
                "variable_declarator" if at("value") => {}
                "local_variable_declaration"
                    if n.kind() == "variable_declarator"
                        && p.named_children(&mut p.walk())
                            .filter(|n| n.kind() == "variable_declarator")
                            .count()
                            == 1 => {}
                "ternary_expression" if at("condition") => {}
                "instanceof_expression" if at("left") => {}
                "binary_expression" if at("left") => {}
                "binary_expression"
                    if at("right")
                        && !matches!(operator(), Some("&&" | "||"))
                        && field("left").is_some_and(|l| self.inert(l, resolver)) => {}
                "assignment_expression"
                    if at("right")
                        && operator() == Some("=")
                        && field("left").is_some_and(|l| l.kind() == "identifier") => {}
                "method_invocation" | "field_access" if at("object") => {}
                "array_access" if at("array") => {}
                "argument_list"
                    if p.parent()
                        .is_some_and(|call| call.kind() == "method_invocation") =>
                {
                    for prev in p.named_children(&mut p.walk()).take_while(|arg| *arg != n) {
                        if !prev.is_extra() && !self.inert(prev, resolver) {
                            return Err(order().into());
                        }
                    }
                }
                "method_invocation"
                    if at("arguments")
                        && field("object")
                            .is_none_or(|obj| self.simple_receiver(obj, resolver)) => {}
                _ if at("name") || at("field") || at("type") => return Err(invalid().into()),
                _ => return Err(order().into()),
            }
            n = p;
        }
        Err(order().into())
    }

    fn inspect_expression(&self) -> Result<()> {
        let mut cursor = self.expr.walk();
        for step in 0..65_536 {
            if step % 128 == 0 {
                self.budget.check()?;
            }
            let node = cursor.node();
            match node.kind() {
                "assignment_expression"
                | "update_expression"
                | "type_pattern"
                | "record_pattern"
                | "switch_expression"
                | "lambda_expression"
                | "class_body" => return Err(order().into()),
                "instanceof_expression" if node.child_by_field_name("name").is_some() => {
                    return Err(order().into());
                }
                "string_literal" if self.text[node.byte_range()].starts_with("\"\"\"") => {
                    return Err(order().into());
                }
                _ => {}
            }
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return Ok(());
                }
            }
        }
        Err(order().into())
    }
}
