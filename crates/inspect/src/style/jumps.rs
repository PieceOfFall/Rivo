//! Follow actual Java statement targets. A switch consumes a plain break,
//! but a continue inside it still targets the enclosing loop.
use super::warn;
use crate::{Collector, flow::children};
use anyhow::Result;
use tree_sitter::Node;

const BREAK_LABEL: &str = "UnnecessaryLabelOnBreakStatement";
const NEXT_LABEL: &str = "UnnecessaryLabelOnContinueStatement";
const BREAK: &str = "UnnecessaryBreak";
const NEXT: &str = "UnnecessaryContinue";
const RETURN: &str = "UnnecessaryReturn";
const FINALLY: &str = "ReturnFromFinallyBlock";
pub(super) const RULES: [&str; 6] = [BREAK_LABEL, NEXT_LABEL, BREAK, NEXT, RETURN, FINALLY];

fn ends_block(node: Node<'_>) -> bool {
    let mut cursor = node.next_sibling();
    while let Some(next) = cursor {
        if !matches!(next.kind(), "}" | "line_comment" | "block_comment") {
            return false;
        }
        cursor = next.next_sibling();
    }
    true
}

/// A bare return is redundant only when normal completion would also
/// exit the same method. In particular, don't cross a loop or finally.
pub(super) fn terminal_return(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let mut tail = !children(node).any(|n| n.is_named());
    let mut child = node;
    for parent in std::iter::successors(node.parent(), |p| p.parent()).take(128) {
        let target = match parent.kind() {
            "block" | "constructor_body" | "switch_block_statement_group" | "switch_block" => {
                tail &= ends_block(child);
                None
            }
            "if_statement"
            | "labeled_statement"
            | "synchronized_statement"
            | "try_statement"
            | "try_with_resources_statement"
            | "catch_clause"
            | "switch_rule" => None,
            "switch_expression" if crate::source::switch_statement(parent) => None,
            "finally_clause" => {
                return warn(
                    report,
                    node,
                    text,
                    node.start_byte(),
                    FINALLY,
                    "'return' inside 'finally' block".into(),
                );
            }
            "lambda_expression" => Some("a 'void' method"),
            "method_declaration"
                if parent
                    .child_by_field_name("type")
                    .is_some_and(|t| t.kind() == "void_type") =>
            {
                Some("a 'void' method")
            }
            "constructor_declaration" => Some("a constructor"),
            "class_body" | "method_declaration" | "compact_constructor_declaration" => break,
            _ => {
                tail = false;
                None
            }
        };
        if let Some(target) = target {
            if tail {
                return warn(
                    report,
                    node,
                    text,
                    node.start_byte(),
                    RETURN,
                    format!("'return' is unnecessary as the last statement in {target}"),
                );
            }
            break;
        }
        child = parent;
    }
    Ok(())
}

fn label_of(target: Node<'_>) -> Option<Node<'_>> {
    let owner = target
        .parent()
        .filter(|p| p.kind() == "labeled_statement")?;
    children(owner).next().filter(|n| n.kind() == "identifier")
}

pub(super) fn check(report: &mut Collector<'_>, node: Node<'_>, text: &str) -> Result<()> {
    let continuing = node.kind() == "continue_statement";
    let label = children(node).find(|n| n.kind() == "identifier");
    if !continuing && label.is_none() {
        return Ok(());
    }
    let mut tail = true;
    let mut child = node;
    for parent in std::iter::successors(node.parent(), |p| p.parent()).take(128) {
        match parent.kind() {
            "block" | "constructor_body" => tail &= ends_block(child),
            "switch_expression" if continuing => tail = false,
            "switch_expression"
            | "for_statement"
            | "enhanced_for_statement"
            | "while_statement"
            | "do_statement" => {
                if let Some(name) = label {
                    let Some(target) = label_of(parent) else {
                        break;
                    };
                    let raw = &text[name.byte_range()];
                    if raw != &text[target.byte_range()] {
                        break;
                    }
                    let (id, keyword) = if continuing {
                        (NEXT_LABEL, "continue")
                    } else {
                        (BREAK_LABEL, "break")
                    };
                    warn(
                        report,
                        name,
                        text,
                        name.start_byte(),
                        id,
                        format!("Unnecessary label '{raw}' on {keyword} statement"),
                    )?;
                }
                if continuing && tail {
                    warn(
                        report,
                        node,
                        text,
                        node.start_byte(),
                        NEXT,
                        "'continue' is unnecessary as the last statement in a loop".into(),
                    )?;
                }
                break;
            }
            "labeled_statement" if !continuing => {
                if let Some(name) = label
                    && let Some(target) = children(parent).next()
                    && text[name.byte_range()] == text[target.byte_range()]
                {
                    if tail {
                        warn(
                            report,
                            node,
                            text,
                            node.start_byte(),
                            BREAK,
                            "'break' statement is unnecessary".into(),
                        )?;
                    }
                    break;
                }
            }
            "lambda_expression" | "method_declaration" | "class_body" | "finally_clause" => break,
            _ => {}
        }
        child = parent;
    }
    Ok(())
}
