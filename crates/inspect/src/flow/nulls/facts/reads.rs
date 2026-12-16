//! A repeated read belongs to one resolved method and receiver. Unlike an
//! ordinary local its value may also change through an alias or a call.
use super::{Facts, Value};
use rivo_java::SymbolId;

const MAX_READS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::flow::nulls) struct Read {
    pub method: SymbolId,
    // None denotes an implicit/explicit this or a static declaration.
    pub receiver: Option<usize>,
    pub immutable: bool,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Reads(Vec<(Read, Value)>);

impl Reads {
    pub(super) fn redirect(&mut self, from: usize, to: usize) {
        for (key, _) in &mut self.0 {
            if key.receiver == Some(from) {
                key.receiver = Some(to);
            }
        }
    }

    pub(super) fn remove_slot(&mut self, i: usize) {
        self.0.retain(|(key, _)| key.receiver != Some(i));
    }

    pub(super) fn truncate(&mut self, keep: usize) {
        self.0
            .retain(|(key, _)| key.receiver.is_none_or(|i| i < keep));
    }

    pub(super) fn intersect(&mut self, other: &Self) {
        self.0.retain(|entry| other.0.contains(entry));
    }
}

impl Facts {
    pub(in crate::flow) fn has_reads(&self) -> bool {
        !self.reads.0.is_empty()
    }

    pub(in crate::flow) fn invalidate_reads(&mut self) {
        self.reads.0.retain(|(key, _)| key.immutable);
    }

    fn canonical(&self, mut key: Read) -> Read {
        key.receiver = key.receiver.map(|i| self.root(i));
        key
    }

    pub(in crate::flow::nulls) fn read(&self, key: Read) -> Option<Value> {
        let key = self.canonical(key);
        self.reads
            .0
            .iter()
            .find_map(|(k, v)| (*k == key).then_some(*v))
    }

    pub(in crate::flow::nulls) fn assume_read(&mut self, key: Read, value: Value) {
        let key = self.canonical(key);
        if let Some(previous) = self.read(key) {
            self.impossible |= previous != value;
        } else if self.reads.0.len() < MAX_READS {
            if let Some(i) = key.receiver {
                self.reserve(i);
            }
            self.reads.0.push((key, value));
        }
    }
}
