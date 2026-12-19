//! Java pattern variables (JLS 6.3). The containing declaration alone
//! cannot distinguish a pattern variable from a field with the same name.
//! Walk the enclosing expressions only once, while the syntax tree lives.
mod completion;

use super::{Extractor, Kind, Node, child, field, type_annotations};
use crate::Unit;
use anyhow::Result;
use completion::Jumps;
use rivo_core::Budget;
use std::ops::Range;

#[derive(Default)]
pub(crate) struct Flow<'t> {
    bindings: Vec<Binding<'t>>,
    jumps: Jumps,
}

struct Binding<'t> {
    local: u32,
    regions: Vec<Range<u32>>,
    after: Option<After<'t>>,
}

struct After<'t> {
    statement: Node<'t>,
    when_true: bool,
    region: Range<u32>,
}

fn range(node: Node<'_>) -> Range<u32> {
    node.start_byte() as u32..node.end_byte() as u32
}

impl<'t> Flow<'t> {
    pub(crate) fn visit(
        &mut self,
        x: &mut Extractor<'_>,
        node: Node<'t>,
        owner: Option<u32>,
        ancestors: impl Iterator<Item = Node<'t>>,
    ) {
        if node.kind() != "instanceof_expression" {
            if !self.bindings.is_empty() {
                self.jumps.record(x, node, ancestors);
            }
            return;
        }
        let (Some(name), Some(ty)) = (field(node, "name"), field(node, "right")) else {
            return;
        };
        if name.is_missing() || x.text(name) == "_" {
            return;
        }
        let mut symbol = x.symbol(Kind::Local, node, name, owner);
        symbol.ty = type_annotations::spelling(x, ty);
        let mut binding = Binding {
            local: x.add(symbol),
            regions: Vec::new(),
            after: None,
        };
        binding.propagate(node, ancestors);
        self.bindings.push(binding);
    }

    pub(crate) fn finish(self, unit: &mut Unit, budget: &Budget) -> Result<()> {
        // A break in the body can invalidate a would-be binding after a
        // loop. All jump targets are known only after visiting the body.
        for (i, mut binding) in self.bindings.into_iter().enumerate() {
            if i % 128 == 0 {
                budget.check()?;
            }
            if let Some(after) = binding.after
                && self
                    .jumps
                    .visible_after(after.statement, after.when_true, budget)?
            {
                binding.regions.push(after.region);
            }
            let symbol = &mut unit.symbols[binding.local as usize];
            if let Some(last) = binding.regions.last() {
                symbol.extent.end = last.end;
            }
            unit.pattern_scopes
                .insert(binding.local, binding.regions.into_boxed_slice());
        }
        Ok(())
    }
}

impl<'t> Binding<'t> {
    fn propagate(
        &mut self,
        mut expression: Node<'t>,
        mut ancestors: impl Iterator<Item = Node<'t>>,
    ) {
        let mut when_true = true;
        while let Some(parent) = ancestors.next() {
            let operator = || field(parent, "operator").map(|op| op.kind());
            match parent.kind() {
                "parenthesized_expression" => {}
                "unary_expression" if operator() == Some("!") => when_true = !when_true,
                "binary_expression" if operator() == Some(if when_true { "&&" } else { "||" }) => {
                    if field(parent, "left") == Some(expression) {
                        self.regions.extend(field(parent, "right").map(range));
                    }
                }
                "if_statement" | "ternary_expression"
                    if field(parent, "condition") == Some(expression) =>
                {
                    let branch = if when_true {
                        "consequence"
                    } else {
                        "alternative"
                    };
                    self.regions.extend(field(parent, branch).map(range));
                    if parent.kind() == "if_statement" {
                        self.following(parent, when_true, ancestors);
                    }
                    return;
                }
                "while_statement" | "do_statement" | "for_statement"
                    if field(parent, "condition") == Some(expression) =>
                {
                    if !when_true {
                        self.following(parent, false, ancestors);
                    } else if parent.kind() != "do_statement" {
                        if parent.kind() == "for_statement" {
                            self.regions.extend(
                                parent
                                    .children_by_field_name("update", &mut parent.walk())
                                    .map(range),
                            );
                        }
                        self.regions.extend(field(parent, "body").map(range));
                    }
                    return;
                }
                _ => return,
            }
            expression = parent;
        }
    }

    fn following(
        &mut self,
        statement: Node<'t>,
        when_true: bool,
        mut ancestors: impl Iterator<Item = Node<'t>>,
    ) {
        // A nested statement without braces does not introduce a binding
        // into its parent's other branches. Labels do not create a scope.
        if let Some(parent) = ancestors.find(|n| n.kind() != "labeled_statement")
            && matches!(
                parent.kind(),
                "block" | "constructor_body" | "switch_block_statement_group"
            )
        {
            self.after = Some(After {
                statement,
                when_true,
                region: statement.end_byte() as u32..parent.end_byte() as u32,
            });
        }
    }
}
