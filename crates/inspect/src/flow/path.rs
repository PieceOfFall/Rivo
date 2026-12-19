//! A statement can complete normally, transfer to a control target or
//! terminate the current execution. Only normal paths join the next line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Assigned {
    #[default]
    No,
    Yes,
    Maybe,
}

#[derive(Clone, Default)]
pub(super) struct Path {
    pub open: bool,
    /// Fields definitely written on every path reaching this statement.
    pub field_writes: u64,
    pub values: Vec<Assigned>,
    pub facts: super::nulls::Facts,
    pub reaching: super::usage::Reaching,
}

impl Path {
    pub fn state(&self, index: usize) -> Assigned {
        self.values.get(index).copied().unwrap_or_default()
    }

    pub fn set(&mut self, index: usize, value: Assigned) {
        if index >= self.values.len() {
            self.values.resize(index + 1, Assigned::No);
        }
        self.values[index] = value;
    }

    pub fn merge(&mut self, other: &Path) {
        if !other.open {
            return;
        }
        if !self.open {
            self.clone_from(other);
            return;
        }
        self.facts.join(&other.facts);
        self.field_writes &= other.field_writes;
        self.reaching.merge(&other.reaching);
        // A switch can enter a case below a local's declaration. A missing
        // entry on that edge means "not yet assigned".
        for index in 0..self.values.len().max(other.values.len()) {
            let a = self.state(index);
            let b = other.state(index);
            if a != b {
                self.set(index, Assigned::Maybe);
            }
        }
    }

    pub fn may_have_written(&mut self, other: &Path) {
        self.reaching.merge(&other.reaching);
        for (i, state) in self.values.iter_mut().enumerate() {
            if *state == Assigned::No && other.state(i) != Assigned::No {
                *state = Assigned::Maybe;
            }
        }
    }

    pub fn discard_locals(&mut self, keep: usize) {
        self.values.truncate(keep);
        self.facts.truncate(keep);
        self.reaching.truncate(keep);
    }
}
