//! A path carries the definitions that can still be read. New definitions
//! have increasing IDs. The same lexical slots can be reused after a block.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Live {
    id: u16,
    slot: u16,
}

#[derive(Clone, Default)]
pub(in crate::flow) struct Reaching(Vec<Live>);

impl Reaching {
    pub(super) fn define(&mut self, slot: usize, id: usize) {
        self.0.retain(|v| v.slot as usize != slot);
        self.include(slot, id);
    }

    pub(super) fn include(&mut self, slot: usize, id: usize) {
        self.0.push(Live {
            slot: slot as u16,
            id: id as u16,
        });
    }

    pub(super) fn at(&self, slot: usize) -> impl Iterator<Item = usize> + '_ {
        self.0
            .iter()
            .filter(move |v| v.slot as usize == slot)
            .map(|v| v.id as usize)
    }

    pub(in crate::flow) fn truncate(&mut self, keep: usize) {
        self.0.retain(|v| (v.slot as usize) < keep);
    }

    pub(in crate::flow) fn merge(&mut self, other: &Self) {
        if other.0.is_empty() || self.0 == other.0 {
            return;
        }
        if self.0.is_empty() {
            self.0.clone_from(&other.0);
            return;
        }
        self.0.extend_from_slice(&other.0);
        self.0.sort_unstable();
        self.0.dedup();
    }

    /// A finally block can replace a definition on normal and abrupt exits
    /// alike. Retain the original path for slots the block leaves untouched.
    pub(in crate::flow) fn through_finally(&mut self, before: &Self, after: &Self) {
        if before.0 == after.0 {
            return;
        }
        self.0
            .retain(|v| before.0.binary_search(v).is_err() || after.0.binary_search(v).is_ok());
        for &v in &after.0 {
            if before.0.binary_search(&v).is_err() {
                self.0.push(v);
            }
        }
        self.0.sort_unstable();
        self.0.dedup();
    }
}
