//! SideEffectFilter operates on *pre*-contracts. Record a suffix per
//! declaration, ending at the close of its block, so a later rejection
//! cannot retroactively erase an earlier branch or trigger fallback.
use super::{Contract, Doc, Inference, Mutation, RetVal, named_children_vec, parse_contracts_str};
use crate::SymbolId;
use anyhow::Result;
use std::ops::Range;
use tree_sitter::{Node, Tree};

#[derive(Default)]
pub(super) struct Pending<'t> {
    pub clauses: Vec<Contract>,
    pub filters: Vec<(Range<usize>, Node<'t>)>,
}

impl Doc<'_> {
    pub(super) fn filter_contracts(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        pending: Pending<'_>,
        visited: &mut Inference,
    ) -> Result<Vec<Contract>> {
        let Pending {
            mut clauses,
            filters,
        } = pending;
        if filters.is_empty() {
            return Ok(clauses);
        }
        let mut keep = vec![true; clauses.len()];
        for (range, initializer) in filters {
            self.budget.check()?;
            if keep[range.clone()].contains(&true)
                && self.may_have_effects(id, text, tree, initializer, visited)?
            {
                keep[range].fill(false);
            }
        }
        let mut mask = keep.into_iter();
        clauses.retain(|_| mask.next().unwrap_or(false));
        Ok(clauses)
    }

    fn may_have_effects(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        init: Node<'_>,
        visited: &mut Inference,
    ) -> Result<bool> {
        let mut work = vec![init];
        let mut steps = 0;
        while let Some(node) = work.pop() {
            steps += 1;
            if steps % 64 == 0 {
                self.budget.check()?;
            }
            match node.kind() {
                "class_body" | "lambda_expression" => continue,
                "update_expression" | "assignment_expression" => return Ok(true),
                "method_invocation" | "object_creation_expression" => {
                    let call = self.call_info(id, text, tree, node, visited)?;
                    if call.mutation != Mutation::Pure {
                        return Ok(true);
                    }
                    if node.kind() == "method_invocation" {
                        let name = node
                            .child_by_field_name("name")
                            .map_or("", |n| &text[n.byte_range()]);
                        if ["assert", "check", "require"]
                            .iter()
                            .any(|prefix| name.starts_with(prefix))
                            || call.contract.as_deref().is_some_and(|c| {
                                parse_contracts_str(c)
                                    .iter()
                                    .any(|clause| clause.ret == RetVal::Fail)
                            })
                        {
                            return Ok(true);
                        }
                    }
                }
                _ => {}
            }
            work.extend(named_children_vec(node));
        }
        Ok(false)
    }
}
