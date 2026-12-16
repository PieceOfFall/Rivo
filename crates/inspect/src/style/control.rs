//! Count only the labels of the current switch, never the statements inside
//! its case groups. Value-producing expressions have different rules.
use super::{DEFAULT, EMPTY, FEW, warn};
use crate::{Collector, flow::children, source::switch_statement};
use anyhow::Result;
use tree_sitter::Node;

pub(super) fn switch(report: &mut Collector<'_>, node: Node<'_>, text: &str) -> Result<()> {
    let Some(body) = node.child_by_field_name("body") else {
        return Ok(());
    };
    let mut count = 0;
    let mut default = None;
    for (n, label) in children(body)
        .filter(|group| matches!(group.kind(), "switch_block_statement_group" | "switch_rule"))
        .flat_map(children)
        .filter(|label| label.kind() == "switch_label")
        .enumerate()
    {
        if n.is_multiple_of(256) {
            report.budget.check()?;
        }
        if label
            .child(0)
            .is_some_and(|first| first.kind() == "default")
        {
            default = Some(label);
        } else {
            // Multiple comma-separated case values share a label on newer JDKs.
            count += children(label)
                .filter(|n| n.kind() != "guard")
                .take(2)
                .count()
                .max(1);
            if let Some(earlier) = default.take() {
                warn(
                    report,
                    earlier,
                    text,
                    earlier.start_byte(),
                    DEFAULT,
                    "'default' branch not last case in 'switch' statement".into(),
                )?;
            }
        }
    }
    if !switch_statement(node) {
        return Ok(());
    }
    let (rule, message) = match count {
        0 if default.is_some() => (FEW, "'switch' statement has only 'default' case"),
        0 => (EMPTY, "'switch' statement has empty body"),
        1 => (
            FEW,
            "'switch' statement has too few case labels (1), and should probably be replaced with an 'if' statement",
        ),
        _ => return Ok(()),
    };
    warn(report, node, text, node.start_byte(), rule, message.into())
}

fn empty(node: Node<'_>, field: &str) -> bool {
    node.child_by_field_name(field).is_some_and(|b| {
        b.kind() == ";" || (b.kind() == "block" && children(b).all(|n| n.kind() == ";"))
    })
}

pub(super) fn empty_body(report: &mut Collector<'_>, node: Node<'_>, text: &str) -> Result<()> {
    let (field, keyword) = match node.kind() {
        "if_statement" => ("consequence", "if"),
        "while_statement" => ("body", "while"),
        "do_statement" => ("body", "do"),
        _ => ("body", "for"),
    };
    if empty(node, field) {
        warn(
            report,
            node,
            text,
            node.start_byte(),
            EMPTY,
            format!("'{keyword}' statement has empty body"),
        )?;
    } else if keyword == "if"
        && empty(node, "alternative")
        && let Some(otherwise) = node.children(&mut node.walk()).find(|n| n.kind() == "else")
    {
        warn(
            report,
            node,
            text,
            otherwise.start_byte(),
            EMPTY,
            "'else' statement has empty body".into(),
        )?;
    }
    Ok(())
}

// Semicolons that terminate declarations and expressions are children of
// those statements. Only direct block children are standalone empty statements.
pub(super) fn extra_semicolons(
    report: &mut Collector<'_>,
    block: Node<'_>,
    text: &str,
) -> Result<()> {
    for semi in children(block).filter(|n| n.kind() == ";") {
        warn(
            report,
            semi,
            text,
            semi.start_byte(),
            "UnnecessarySemicolon",
            "Unnecessary semicolon ';'".into(),
        )?;
        if report.problems.len() >= 1000 {
            break;
        }
    }
    Ok(())
}
