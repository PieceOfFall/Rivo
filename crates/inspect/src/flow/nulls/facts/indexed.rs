//! Facts about individual array cells. A variable subscript is valid only
//! until the variable is rebound. Track at most sixteen cells per path.
use super::{Facts, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::flow::nulls) enum Subscript {
    Constant(u32),
    Local(usize),
}

impl Subscript {
    fn disjoint(self, other: Self) -> bool {
        matches!((self, other), (Self::Constant(x),Self::Constant(y)) if x!=y)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Cell {
    array: usize,
    key: Subscript,
    value: Value,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Indexes(Vec<Cell>);

impl Indexes {
    pub(super) fn redirect(&mut self, from: usize, to: usize) {
        for cell in &mut self.0 {
            if cell.array == from {
                cell.array = to;
            }
        }
    }

    pub(super) fn remove_slot(&mut self, i: usize) {
        self.0
            .retain(|c| c.array != i && c.key != Subscript::Local(i));
    }

    pub(super) fn truncate(&mut self, keep: usize) {
        self.0
            .retain(|c| c.array < keep && !matches!(c.key,Subscript::Local(i) if i>=keep));
    }

    pub(super) fn intersect(&mut self, other: &Self) {
        self.0.retain(|c| other.0.contains(c));
    }
}

impl Facts {
    pub(in crate::flow::nulls) fn has_cells(&self) -> bool {
        !self.indexes.0.is_empty()
    }
    pub(in crate::flow) fn clear_writes(&mut self) {
        self.indexes.0.clear();
    }

    pub(in crate::flow::nulls) fn cell(&self, index: usize, key: Subscript) -> Option<Value> {
        let root = self.root(index);
        self.indexes
            .0
            .iter()
            .find(|c| c.array == root && c.key == key)
            .map(|c| c.value)
    }

    pub(in crate::flow::nulls) fn assume_index(
        &mut self,
        index: usize,
        key: Subscript,
        value: Value,
    ) {
        if let Some(old) = self.cell(index, key)
            && old != value
            && old != Value::Nullable
        {
            self.impossible = true;
        }
        self.remember(index, key, value);
    }

    pub(in crate::flow::nulls) fn write_index(
        &mut self,
        index: usize,
        key: Option<Subscript>,
        value: Value,
    ) {
        // Separate parameters (and variables with conditional assignments)
        // can reference the same array even without a proven alias.
        self.indexes
            .0
            .retain(|c| key.is_some_and(|k| k.disjoint(c.key)));
        if let Some(key) = key
            && value != Value::Unknown
        {
            self.remember(index, key, value);
        }
    }

    fn remember(&mut self, index: usize, key: Subscript, value: Value) {
        self.reserve(index);
        if let Subscript::Local(i) = key {
            self.reserve(i);
        }
        let array = self.root(index);
        if let Some(cell) = self
            .indexes
            .0
            .iter_mut()
            .find(|c| c.array == array && c.key == key)
        {
            cell.value = value;
        } else if self.indexes.0.len() < 16 {
            self.indexes.0.push(Cell { array, key, value });
        }
    }
}
