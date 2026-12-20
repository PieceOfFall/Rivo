//! PointlessBitwiseExpressionInspection visits the outer polyadic expression
//! and chooses a single replacement, scanning operands from left to right.
use super::{
    Context,
    equiv::{Relation, complement},
    numbers::{literal, number},
    operands::Group,
    same_operation,
};
use crate::{Collector, Severity, source::unparen, style::highlighted};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_java::Resolver;
use rivo_syntax::{Operator, Promotion};
use tree_sitter::{Node, Tree};

pub(in crate::style) const BITWISE: &str = "PointlessBitwiseExpression";

fn report_change(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
    replacement: &str,
) -> Result<()> {
    let original = highlighted(&text[node.byte_range()]);
    report.add_through(
        report.lines.position(node.start_byte())?,
        report.lines.position(node.end_byte())?,
        Severity::Warning,
        Some(BITWISE),
        format!("'{original}' can be replaced with '{replacement}'"),
    );
    Ok(())
}

fn decremented<'t>(node: Node<'t>, text: &str) -> Option<Node<'t>> {
    let node = unparen(node);
    if Operator::for_node(node) != Some(Operator::Minus) {
        return None;
    }
    let left = node.child_by_field_name("left")?;
    if left.kind() == "binary_expression" && same_operation(left, node) {
        return None;
    }
    (number(node.child_by_field_name("right")?, text)? == 1).then_some(left)
}

fn with_prefix(sign: char, node: Node<'_>, text: &str) -> String {
    let value = &text[node.byte_range()];
    if matches!(
        node.kind(),
        "binary_expression"
            | "cast_expression"
            | "ternary_expression"
            | "assignment_expression"
            | "instanceof_expression"
            | "lambda_expression"
    ) {
        format!("{sign}({value})")
    } else {
        format!("{sign}{value}")
    }
}

pub(in crate::style) fn prefix(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(inner) = complement(node) else {
        return Ok(());
    };
    if let Some(base) = decremented(inner, text) {
        report_change(report, node, text, &with_prefix('-', base, text))?;
    } else if let Some(twice) = complement(inner)
        && complement(twice).is_none()
    {
        // In a longer sequence report only the innermost pair.
        report_change(report, node, text, &text[twice.byte_range()])?;
    }
    Ok(())
}

enum Action {
    Zero,
    Remove(usize),
    Keep(usize),
    Invert(usize, usize),
    Pair(usize, Relation),
}

impl Action {
    fn replacement(self, group: &Group<'_>, wide: bool, text: &str) -> Option<String> {
        let zero = if wide { "0L" } else { "0" };
        let ones = if wide { "-1L" } else { "-1" };
        Some(match self {
            Self::Zero => group.splice(text, 0, group.len() - 1, zero),
            Self::Remove(i) => group.without(text, i)?,
            Self::Keep(i) => text[group.at(i).byte_range()].to_owned(),
            Self::Invert(from, other) => {
                let node = group.at(other);
                let value = match decremented(node, text) {
                    Some(base) => with_prefix('-', base, text),
                    None => with_prefix('~', node, text),
                };
                group.splice(text, from, from + 1, &value)
            }
            Self::Pair(i, relation) => {
                let value = match (relation, group.op) {
                    (Relation::Complement, Operator::And) | (Relation::Equal, Operator::Xor) => {
                        zero
                    }
                    (Relation::Complement, _) => ones,
                    _ => &text[group.at(i).byte_range()],
                };
                group.splice(text, i - 1, i, value)
            }
        })
    }
}

impl Context<'_, '_> {
    fn bit_value(
        &mut self,
        node: Node<'_>,
        report: &Collector<'_>,
        tree: &Tree,
        classpath: &CheckClasspath,
    ) -> Result<Option<i64>> {
        if let Some(raw) = literal(node, self.text) {
            return Ok(Some(raw.value()));
        }
        if !report.profile.evaluate_bitwise_constants {
            // isZero requires a direct literal by default. isAllOnes
            // additionally recognizes parentheses and unary minus.
            return Ok(number(node, self.text).filter(|&n| n == -1));
        }
        self.r.integral_expression(
            node,
            (self.file, self.text, tree),
            report.project,
            report.budget,
            |owner, name| classpath.constant_literal(owner, name, report.budget),
        )
    }

    fn simplify(
        &mut self,
        group: &Group<'_>,
        report: &Collector<'_>,
        tree: &Tree,
        classpath: &CheckClasspath,
    ) -> Result<Option<String>> {
        let shift = group.op.promotion() == Promotion::Shift;
        let mut wide = false;
        let mut action = None;
        for i in 0..group.len() {
            if i % 128 == 0 {
                report.budget.check()?;
            }
            let operand = group.at(i);
            // Even after finding a simplification, later operands can
            // invalidate the operation or promote its result to long.
            match self.promoted(operand, None).as_deref() {
                Some("int") => {}
                Some("long") => wide |= !shift || i == 0,
                _ => return Ok(None),
            }
            if action.is_some() {
                continue;
            }
            let value = self.bit_value(operand, report, tree, classpath)?;
            action = match (value, group.op) {
                (Some(0), Operator::And) => Some(Action::Zero),
                (Some(0), _) if shift && i == 0 => Some(Action::Zero),
                (Some(0), _) | (Some(-1), Operator::And) => Some(Action::Remove(i)),
                (Some(-1), Operator::Or) => Some(Action::Keep(i)),
                (Some(-1), Operator::Xor) if i == 0 => Some(Action::Invert(0, 1)),
                (Some(-1), Operator::Xor) => Some(Action::Invert(i - 1, i - 1)),
                _ if i != 0 && !shift => self
                    .relation(group.at(i - 1), operand)
                    .map(|relation| Action::Pair(i, relation)),
                _ => None,
            };
        }
        Ok(action.and_then(|change| change.replacement(group, wide, self.text)))
    }
}

pub(in crate::style) fn bitwise(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    classpath: &CheckClasspath,
    file: u32,
    (node, op): (Node<'_>, Operator),
    text: &str,
    tree: &Tree,
) -> Result<()> {
    let Some(group) = Group::from_root(node, op, report.budget)? else {
        return Ok(());
    };
    let mut cx = Context { r, file, text };
    if let Some(replacement) = cx.simplify(&group, report, tree, classpath)? {
        report_change(report, node, text, &replacement)?;
    }
    Ok(())
}
