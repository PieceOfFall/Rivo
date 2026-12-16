//! Immutable name-to-id lists. Readers share the original map. A small edit
//! replaces only the lists for names present in the old or new source.
use anyhow::Result;
use rivo_core::Budget;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone)]
pub(super) struct Postings<T, V = Vec<T>> {
    base: Arc<HashMap<String, V>>,
    edits: HashMap<String, Arc<[T]>>,
}
impl<T, V> From<HashMap<String, V>> for Postings<T, V> {
    fn from(base: HashMap<String, V>) -> Self {
        Self {
            base: Arc::new(base),
            edits: HashMap::new(),
        }
    }
}
impl<T: Copy + Ord, V: AsRef<[T]>> Postings<T, V> {
    pub(super) fn get(&self, name: &str) -> &[T] {
        if !self.edits.is_empty()
            && let Some(v) = self.edits.get(name)
        {
            return v;
        }
        self.base.get(name).map_or(&[], AsRef::as_ref)
    }
    // Only the immutable base stores optional per-name metadata. An edit
    // replaces the whole list, so it must bypass any cached predicate.
    pub(super) fn iter(&self) -> impl Iterator<Item = (&String, &[T], Option<&V>)> {
        let base = self
            .base
            .iter()
            .filter(|(k, _)| self.edits.is_empty() || !self.edits.contains_key(*k))
            .map(|(k, v)| (k, v.as_ref(), Some(v)));
        base.chain(
            self.edits
                .iter()
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| (k, v.as_ref(), None)),
        )
    }

    pub(super) fn apply(
        &mut self,
        file: u32,
        file_of: impl Fn(T) -> u32,
        replacements: HashMap<String, Vec<T>>,
        budget: &Budget,
    ) -> Result<()> {
        for (key, new) in replacements {
            budget.check()?;
            let ids = self.get(&key);
            let start = ids.partition_point(|&id| file_of(id) < file);
            let end = ids.partition_point(|&id| file_of(id) <= file);
            if ids[start..end] == new {
                continue;
            }
            let mut next = Vec::with_capacity(ids.len() + new.len() - (end - start));
            next.extend_from_slice(&ids[..start]);
            next.extend(new);
            next.extend_from_slice(&ids[end..]);
            if self.base.get(&key).map_or(&[][..], AsRef::as_ref) == next {
                self.edits.remove(&key);
            } else {
                self.edits.insert(key, next.into());
            }
        }
        Ok(())
    }
    pub(super) fn needs_rebuild(&self) -> bool {
        self.edits.len() > 4096 || self.edits.values().map(|v| v.len()).sum::<usize>() > 200_000
    }
}
