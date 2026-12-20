//! Numeric checks use source spelling and binding separately. In particular,
//! folding a declaration to -1 erases the distinction between decimal, binary,
//! hexadecimal, and a reference to another constant.
mod bitwise;
mod equiv;
mod expected;
mod numbers;
mod operands;
pub(super) use bitwise::{BITWISE, bitwise, prefix};

use crate::{Collector, Severity};
use anyhow::Result;
use rivo_java::Resolver;
use rivo_syntax::{Expr, Integral, Lang, expression};
use tree_sitter::Node;

pub(super) const HEX: &str = "NegativeIntConstantInLongContext";

struct Context<'a, 'db> {
    r: &'a mut Resolver<'db>,
    file: u32,
    text: &'a str,
}

// The Java Pratt parser consumes consecutive identical operator tokens.
// Tree-sitter represents that PSI node as a left spine. Parentheses and
// even a different token at the same precedence end the spine.
fn same_operation(child: Node<'_>, parent: Node<'_>) -> bool {
    parent.kind() == "binary_expression"
        && parent.child_by_field_name("left") == Some(child)
        && parent.child_by_field_name("operator").map(|n| n.kind())
            == child.child_by_field_name("operator").map(|n| n.kind())
}

impl Context<'_, '_> {
    fn ty(&mut self, node: Node<'_>) -> Option<String> {
        self.r.expr_type_name(
            self.file,
            node.start_byte() as u32,
            &expression(Lang::Java, self.text, Some(node)),
        )
    }

    fn promoted(&mut self, left: Node<'_>, right: Option<Node<'_>>) -> Option<String> {
        let rhs = right.map(|n| expression(Lang::Java, self.text, Some(n)));
        self.r.numeric_promotion(
            self.file,
            left.start_byte() as u32,
            &expression(Lang::Java, self.text, Some(left)),
            rhs.as_ref(),
        )
    }

    fn check_hex(&mut self, report: &mut Collector<'_>, node: Node<'_>) -> Result<()> {
        if self.expects_long(node) == Some(true) {
            report.add_through(
                report.lines.position(node.start_byte())?,
                report.lines.position(node.end_byte())?,
                Severity::Warning,
                Some(HEX),
                "Negative int hexadecimal constant in long context".into(),
            );
        }
        Ok(())
    }
}

pub(super) fn literal(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    if !node.has_error()
        && matches!(
            expression(Lang::Java, text, Some(node)),
            Expr::Integral(Integral::Int(n)) if n < 0
        )
    {
        Context { r, file, text }.check_hex(report, node)?;
    }
    Ok(())
}

pub(super) fn references(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    root: Node<'_>,
    text: &str,
) -> Result<()> {
    let mut cx = Context { r, file, text };
    for id in cx.r.negative_hex_references(file, report.budget)? {
        report.budget.check()?;
        let span = cx.r.db.reference(id).at;
        let Some(name) =
            root.named_descendant_for_byte_range(span.start as usize, span.end as usize)
        else {
            continue;
        };
        if name.kind() != "identifier" || name.byte_range() != span.range() {
            continue;
        }
        let target = name
            .parent()
            .filter(|p| p.kind() == "field_access" && p.child_by_field_name("field") == Some(name))
            .unwrap_or(name);
        cx.check_hex(report, target)?;
    }
    Ok(())
}
