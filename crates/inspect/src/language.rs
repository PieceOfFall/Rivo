//! Language levels are checked on parsed nodes. A keyword inside documentation,
//! a string literal or an identifier is never treated as a feature by itself.
use crate::{Collector, Severity};
use anyhow::Result;
use rivo_java::Snapshot;
use tree_sitter::Node;

/// Highest introduction level in the table below. Later projects
/// cannot violate any of these minimum language requirements.
pub(super) const LATEST_FEATURE: u16 = 22;

impl Collector<'_> {
    pub(super) fn feature(
        &mut self,
        db: &Snapshot,
        node: Node<'_>,
        kind: &str,
        text: &str,
        level: u16,
    ) -> Result<()> {
        let parent = || node.parent().map_or("", |p| p.kind());
        let raw = || &text[node.byte_range()];
        let mut at = node.start_byte();
        let (feature, minimum) = match kind {
            "module_declaration" => ("Module declarations", 9),
            "method_declaration"
                if parent() == "interface_body"
                    && node.named_child(0).is_some_and(|m| {
                        m.kind() == "modifiers"
                            && m.children(&mut m.walk()).any(|n| n.kind() == "private")
                    }) =>
            {
                ("Private interface methods", 9)
            }
            "local_variable_declaration" | "enhanced_for_statement"
                if node.child_by_field_name("type").is_some_and(|n| {
                    at = n.start_byte();
                    &text[n.byte_range()] == "var"
                        && db
                            .named("var")
                            .iter()
                            .all(|id| !db.symbol(*id).kind.is_type())
                }) =>
            {
                ("Local variable type inference", 10)
            }
            "formal_parameter"
                if node
                    .child_by_field_name("type")
                    .is_some_and(|n| &text[n.byte_range()] == "var")
                    && node
                        .parent()
                        .and_then(|p| p.parent())
                        .is_some_and(|p| p.kind() == "lambda_expression") =>
            {
                ("Implicitly typed lambda parameters using var", 11)
            }
            "switch_expression"
                if node.child_by_field_name("body").is_some_and(|n| {
                    n.named_children(&mut n.walk())
                        .any(|c| c.kind() == "switch_rule")
                }) || matches!(
                    parent(),
                    "return_statement"
                        | "assignment_expression"
                        | "variable_declarator"
                        | "argument_list"
                        | "yield_statement"
                        | "binary_expression"
                        | "parenthesized_expression"
                ) =>
            {
                ("Switch expressions and arrow rules", 14)
            }
            "string_literal" if raw().starts_with("\"\"\"") => ("Text blocks", 15),
            "record_declaration" => ("Record declarations", 16),
            "instanceof_expression" if node.child_by_field_name("name").is_some() => {
                ("Pattern matching for instanceof", 16)
            }
            "modifiers"
                if node
                    .children(&mut node.walk())
                    .any(|n| matches!(n.kind(), "sealed" | "non-sealed")) =>
            {
                ("Sealed types", 17)
            }
            "type_pattern" if parent() == "pattern" => ("Switch patterns", 21),
            "record_pattern" if parent() != "record_pattern_body" => ("Record patterns", 21),
            "underscore_pattern" => ("Unnamed patterns", 22),
            _ => return Ok(()),
        };
        if level < minimum {
            self.add(
                self.lines.position(at)?,
                Severity::Error,
                None,
                format!("{feature} require Java {minimum} or later (language level {level})"),
            );
        }
        Ok(())
    }
}
