//! Nullability is distinct from Java definite assignment. In particular a
//! contradictory guard does not make a statement unreachable under JLS 14.22.
mod indexed;
mod reads;
pub(super) use indexed::Subscript;
pub(super) use reads::Read;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::flow) enum Value {
    #[default]
    Unknown,
    Null,
    NonNull,
    Nullable,
}

impl Value {
    /// Unknown input alone is not evidence that a value can be null.
    pub(super) fn join(self, other: Self) -> Self {
        use Value::*;
        match (self, other) {
            (Null, Null) => Null,
            (NonNull, NonNull) => NonNull,
            (Null | Nullable, _) | (_, Null | Nullable) => Nullable,
            _ => Unknown,
        }
    }
}

// Members of an alias group share the lowest live lexical slot. Block
// exit can therefore truncate the tail without reassigning surviving roots.
#[derive(Clone, Copy)]
struct Slot {
    value: Value,
    root: u16,
    elements: u8,
}

#[derive(Clone, Default)]
pub(in crate::flow) struct Facts {
    values: Vec<Slot>,
    aliases: bool,
    indexes: indexed::Indexes,
    reads: reads::Reads,
    pub(in crate::flow) impossible: bool,
}

impl Facts {
    pub(super) fn is_empty(&self) -> bool {
        self.values.is_empty() && !self.has_reads()
    }
    fn root(&self, i: usize) -> usize {
        self.values.get(i).map(|v| v.root as usize).unwrap_or(i)
    }
    pub(super) fn aliases(&self, i: usize, j: usize) -> bool {
        i != j && self.aliases && self.root(i) == self.root(j)
    }
    pub(super) fn get(&self, i: usize) -> Value {
        self.values.get(i).map(|s| s.value).unwrap_or_default()
    }
    fn reserve(&mut self, i: usize) {
        while self.values.len() <= i {
            self.values.push(Slot {
                root: self.values.len() as u16,
                value: Value::Unknown,
                elements: 0,
            });
        }
    }
    fn redirect(&mut self, root: usize, new: usize) {
        self.indexes.redirect(root, new);
        self.reads.redirect(root, new);
        for slot in &mut self.values[root..] {
            if slot.root as usize == root {
                slot.root = new as u16;
            }
        }
    }
    pub(super) fn set(&mut self, i: usize, value: Value) {
        if value == Value::Unknown && i >= self.values.len() {
            return;
        }
        self.reserve(i);
        if self.aliases
            && self.root(i) == i
            && let Some(next) = (i + 1..self.values.len()).find(|&j| self.root(j) == i)
        {
            self.redirect(i, next);
        }
        self.indexes.remove_slot(i);
        self.reads.remove_slot(i);
        self.values[i] = Slot {
            root: i as u16,
            value,
            elements: 0,
        };
    }
    pub(super) fn copy(&mut self, i: usize, source: usize) {
        if i == source {
            return;
        }
        self.reserve(i.max(source));
        self.set(i, self.get(source));
        self.values[i].elements = self.values[source].elements;
        let root = self.root(source);
        if root < i {
            self.values[i].root = root as u16;
        } else {
            self.redirect(root, i);
        }
        self.aliases = true;
    }
    pub(super) fn elements(&self, i: usize) -> u8 {
        self.values.get(i).map_or(0, |v| v.elements)
    }
    pub(super) fn set_elements(&mut self, i: usize, elements: u8) {
        self.reserve(i);
        self.values[i].elements = elements;
    }
    pub(super) fn assume(&mut self, i: usize, value: Value) {
        if matches!(
            (self.get(i), value),
            (Value::Null, Value::NonNull) | (Value::NonNull, Value::Null)
        ) {
            self.impossible = true;
        }
        self.reserve(i);
        let root = self.root(i);
        self.values[i].value = value;
        if self.aliases {
            for slot in &mut self.values[root..] {
                if slot.root as usize == root {
                    slot.value = value;
                }
            }
        }
    }
    pub(in crate::flow) fn truncate(&mut self, keep: usize) {
        self.values.truncate(keep);
        self.indexes.truncate(keep);
        self.reads.truncate(keep);
    }
    pub(in crate::flow) fn join(&mut self, other: &Self) {
        if other.impossible {
            return;
        }
        if self.impossible {
            self.clone_from(other);
            return;
        }
        self.indexes.intersect(&other.indexes);
        self.reads.intersect(&other.reads);
        // A copy remains equivalent only if every path agrees on the root.
        for i in 0..self.values.len().max(other.values.len()) {
            let value = self.get(i).join(other.get(i));
            let elements = self.elements(i) | other.elements(i);
            if self.root(i) != other.root(i) {
                self.set(i, value);
            } else if let Some(slot) = self.values.get_mut(i) {
                slot.value = value;
            } else {
                self.set(i, value);
            }
            if elements != 0 {
                self.set_elements(i, elements);
            }
        }
    }

    /// The zero-iteration path keeps values from before any loop body
    /// assignment. Preserve stronger facts established by the condition.
    pub(in crate::flow) fn first_exit(&mut self, entry: &Self, widened: &Self) {
        for i in 0..entry.values.len() {
            if entry.get(i) != widened.get(i) && self.get(i) == widened.get(i) {
                self.set(i, entry.get(i));
            }
        }
    }

    pub(in crate::flow) fn through_finally(&mut self, before: &Self, after: &Self) {
        self.impossible |= after.impossible;
        if before.reads != after.reads {
            self.invalidate_reads();
        }
        if before.indexes != after.indexes {
            self.clear_writes();
        }
        for i in 0..before.values.len().max(after.values.len()) {
            if before.get(i) != after.get(i) || before.elements(i) != after.elements(i) {
                self.set(i, after.get(i));
                if after.elements(i) != 0 {
                    self.set_elements(i, after.elements(i));
                }
            }
        }
    }
}
