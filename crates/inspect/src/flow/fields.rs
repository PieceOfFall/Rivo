//! Bound field accesses in a single executable. The regular flow walker
//! evaluates the RHS before the assignment and joins only normal exits.
use super::{Flow, Node, Path, Returns};
use anyhow::Result;
use rivo_core::Budget;
use std::collections::HashMap;

pub(crate) const BATCH: usize = u64::BITS as usize;

#[derive(Clone, Copy)]
pub(crate) enum Access {
    Read(usize),
    Assign(usize),
}

#[derive(Default)]
pub(super) struct Effects {
    sites: HashMap<usize, (u64, bool, bool)>,
    read_before_write: u64,
}

impl Effects {
    pub(super) fn apply(&mut self, node: Node<'_>, path: &mut Path) {
        if let Some((mask, write, seen)) = self.sites.get_mut(&node.id()) {
            *seen = true;
            if *write {
                path.field_writes |= *mask;
            } else {
                self.read_before_write |= *mask & !path.field_writes;
            }
        }
    }
}

/// One bit per field, returned only when every use was visited and no
/// read can observe a value left over from an earlier execution.
pub(crate) fn overwritten<'a>(
    body: Node<'_>,
    text: &str,
    budget: &Budget,
    groups: impl Iterator<Item = &'a [Access]>,
) -> Result<u64> {
    let mut effects = Box::<Effects>::default();
    let mut possible = 0;
    for (slot, group) in groups.take(BATCH).enumerate() {
        let mask = 1 << slot;
        possible |= mask;
        for &access in group {
            let (node, write) = match access {
                Access::Read(id) => (id, false),
                Access::Assign(id) => (id, true),
            };
            effects.sites.insert(node, (mask, write, false));
        }
    }
    let mut flow = Flow::new(body, text, budget, Returns::Void);
    flow.fields = Some(effects);
    flow.statement(body, 0)?;
    if flow.incomplete {
        return Ok(0);
    }
    let effects = flow.fields.unwrap();
    possible &= !effects.read_before_write;
    for &(mask, _, seen) in effects.sites.values() {
        if !seen {
            possible &= !mask;
        }
    }
    Ok(possible)
}
