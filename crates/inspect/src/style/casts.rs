use super::{Checks, Collector, children, warn};
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use tree_sitter::Node;

pub(super) const RULE: &str = "RedundantCast";

impl Checks {
    pub(crate) fn cast(
        &self,
        report: &mut Collector<'_>,
        resolver: &mut Resolver<'_>,
        owner: SymbolId,
        node: Node<'_>,
        text: &str,
    ) -> Result<()> {
        if !self.casts || report.problems.len() >= 1000 || node.byte_range().len() > 4096 {
            return Ok(());
        }
        if let Some(ty) = node.child_by_field_name("type")
            && let Some(value) = node.child_by_field_name("value")
            && resolver.redundant_cast(owner, text, node)
        {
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
        }
        Ok(())
    }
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
