//! A finally block runs on both normal completion and pending jumps. Isolate
//! earlier jumps so a non-completing finally only cancels transfers from its try.
use super::{Assigned, Flow, Node, Path, children};
use anyhow::Result;

impl Path {
    fn through_finally(&mut self, before: &Path, after: &Path) {
        if !after.open {
            *self = Path::default();
        } else if self.open {
            self.field_writes |= after.field_writes & !before.field_writes;
            self.facts.through_finally(&before.facts, &after.facts);
            self.reaching
                .through_finally(&before.reaching, &after.reaching);
            for (i, state) in self.values.iter_mut().enumerate() {
                if before.state(i) != after.state(i) && *state != Assigned::Yes {
                    *state = after.state(i);
                }
            }
        }
    }
}

impl Flow<'_> {
    fn resources(&mut self, resources: Node<'_>, depth: usize) -> Result<()> {
        for resource in children(resources).filter(|n| n.kind() == "resource") {
            if let Some(name) = resource.child_by_field_name("name") {
                self.operand(resource, "value", depth)?;
                self.declare(name, resource, true, true);
            } else {
                self.expression(resource, depth + 1)?;
            }
        }
        Ok(())
    }

    pub(super) fn attempt(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        let keep = self.locals.len();
        let mut entry = self.path.clone();
        let first = self.definition_count();
        let final_block = children(node)
            .find(|c| c.kind() == "finally_clause")
            .and_then(|clause| children(clause).find(|c| c.kind() == "block"));
        let outer = final_block.map(|_| {
            self.targets
                .iter_mut()
                .map(|t| {
                    (
                        std::mem::take(&mut t.breaks),
                        std::mem::take(&mut t.continues),
                    )
                })
                .collect::<Vec<_>>()
        });
        if let Some(resources) = node.child_by_field_name("resources") {
            self.resources(resources, depth)?;
        }
        self.child(node, "body", depth)?;
        self.leave(keep);
        entry.may_have_written(&self.path);
        entry.facts.join(&self.path.facts);
        self.exceptional_values(&mut entry.reaching, first, keep);
        let catches = self.definition_count();
        for clause in children(node).filter(|c| c.kind() == "catch_clause") {
            let normal = std::mem::replace(&mut self.path, entry.clone());
            if let Some(param) = children(clause).find(|c| c.kind() == "catch_formal_parameter")
                && let Some(name) = param.child_by_field_name("name")
            {
                self.declare(name, param, true, true);
            }
            self.child(clause, "body", depth)?;
            self.leave(keep);
            self.path.merge(&normal);
        }
        if let (Some(block), Some(outer)) = (final_block, outer) {
            entry.may_have_written(&self.path);
            entry.facts.join(&self.path.facts);
            self.exceptional_values(&mut entry.reaching, catches, keep);
            let mut normal = std::mem::replace(&mut self.path, entry.clone());
            let pending = self
                .targets
                .iter_mut()
                .zip(outer)
                .map(|(t, (breaks, continues))| {
                    (
                        std::mem::replace(&mut t.breaks, breaks),
                        std::mem::replace(&mut t.continues, continues),
                    )
                })
                .collect::<Vec<_>>();
            self.statement(block, depth + 1)?;
            for (t, (mut breaks, mut continues)) in self.targets.iter_mut().zip(pending) {
                breaks.through_finally(&entry, &self.path);
                continues.through_finally(&entry, &self.path);
                t.breaks.merge(&breaks);
                t.continues.merge(&continues);
            }
            if !self.path.open && !self.incomplete {
                self.abrupt_finally.push(block.start_byte());
            }
            normal.through_finally(&entry, &self.path);
            self.path = normal;
        }
        Ok(())
    }
}
