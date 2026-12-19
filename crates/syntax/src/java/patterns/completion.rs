//! Normal exits of an if fragment, for pattern scope only. The syntactic
//! target of a jump matters even when a nested switch or loop intervenes.
use super::{Extractor, Node, child, field};
use anyhow::Result;
use rivo_core::Budget;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Jumps {
    breaks: HashSet<usize>,
    continues: HashSet<usize>,
}

impl Jumps {
    pub(super) fn record<'t>(
        &mut self,
        x: &Extractor<'_>,
        node: Node<'t>,
        ancestors: impl Iterator<Item = Node<'t>>,
    ) {
        let label = child(node, "identifier").map(|name| x.text(name));
        let is_break = node.kind() == "break_statement";
        let mut inner = node;
        for parent in ancestors {
            let target = match parent.kind() {
                "lambda_expression" | "class_body" => return,
                "labeled_statement" => {
                    label.is_some() && child(parent, "identifier").map(|name| x.text(name)) == label
                }
                "while_statement" | "do_statement" | "for_statement" | "enhanced_for_statement" => {
                    label.is_none()
                }
                "switch_expression" => is_break && label.is_none(),
                _ => false,
            };
            if target {
                let id = if label.is_some() {
                    inner.id()
                } else {
                    parent.id()
                };
                if is_break {
                    self.breaks.insert(id);
                } else {
                    self.continues.insert(id);
                }
                return;
            }
            inner = parent;
        }
    }

    pub(super) fn visible_after(
        &self,
        statement: Node<'_>,
        positive: bool,
        budget: &Budget,
    ) -> Result<bool> {
        if statement.kind() != "if_statement" {
            return Ok(!positive && !self.breaks.contains(&statement.id()));
        }
        let then_exit = self.normal(field(statement, "consequence"), budget, 0)?;
        let else_exit = self.normal(field(statement, "alternative"), budget, 0)?;
        Ok(then_exit == Some(positive) && else_exit == Some(!positive))
    }

    /// Unknown results, including malformed and excessively nested paths,
    /// cannot prove that exactly one branch reaches the next statement.
    fn normal(
        &self,
        node: Option<Node<'_>>,
        budget: &Budget,
        depth: usize,
    ) -> Result<Option<bool>> {
        let Some(n) = node else { return Ok(Some(true)) };
        if depth >= 64 || n.is_error() || n.is_missing() {
            return Ok(None);
        }
        if depth.is_multiple_of(16) {
            budget.check()?;
        }
        if self.breaks.contains(&n.id()) {
            return Ok(Some(true));
        }
        let normal = |node| self.normal(node, budget, depth + 1);
        let body = || normal(field(n, "body"));
        let tail = || {
            n.named_children(&mut n.walk())
                .filter(|c| !c.is_extra())
                .last()
        };
        match n.kind() {
            "return_statement" | "throw_statement" | "break_statement" | "continue_statement"
            | "yield_statement" => Ok(Some(false)),
            "block" | "labeled_statement" | "switch_block_statement_group" | "switch_rule" => {
                normal(tail())
            }
            "if_statement" => {
                let a = normal(field(n, "consequence"))?;
                let b = normal(field(n, "alternative"))?;
                Ok(if a == Some(true) || b == Some(true) {
                    Some(true)
                } else {
                    a.and(b)
                })
            }
            "while_statement" | "for_statement" | "do_statement" => {
                if field(n, "condition").is_none_or(is_true) {
                    Ok(Some(false))
                } else if n.kind() == "do_statement" && !self.continues.contains(&n.id()) {
                    body()
                } else {
                    Ok(Some(true))
                }
            }
            "synchronized_statement" => body(),
            "try_statement" | "try_with_resources_statement" => {
                if let Some(finally) = child(n, "finally_clause") {
                    let exits = normal(child(finally, "block"))?;
                    if exits != Some(true) {
                        return Ok(exits);
                    }
                }
                // In IDEA's if-only control flow the catch parameter is
                // outside the selected fragment. The handler entry minus
                // one then leads to the jump to normal completion/finally.
                if child(n, "catch_clause").is_some() {
                    Ok(Some(true))
                } else {
                    body()
                }
            }
            "switch_expression" => {
                let Some(block) = field(n, "body") else {
                    return Ok(None);
                };
                let mut fallback = false;
                let mut last_group = None;
                for (i, arm) in block.named_children(&mut block.walk()).enumerate() {
                    if i % 128 == 0 {
                        budget.check()?;
                    }
                    if let Some(label) = child(arm, "switch_label") {
                        fallback |= label.child(0).is_some_and(|n| n.kind() == "default");
                    }
                    if arm.kind() == "switch_rule" {
                        let exits = normal(Some(arm))?;
                        if exits != Some(false) {
                            return Ok(exits);
                        }
                    } else if arm.kind() == "switch_block_statement_group" {
                        last_group = Some(arm);
                    }
                }
                if !fallback {
                    Ok(Some(true))
                } else if last_group.is_some() {
                    normal(last_group)
                } else {
                    Ok(Some(false))
                }
            }
            _ => Ok(Some(true)),
        }
    }
}

fn is_true(mut expression: Node<'_>) -> bool {
    while expression.kind() == "parenthesized_expression" {
        let Some(inner) = expression
            .named_children(&mut expression.walk())
            .find(|n| !n.is_extra())
        else {
            return false;
        };
        expression = inner;
    }
    expression.kind() == "true"
}
