//! Memoize the names and archive locations returned by a complete archive scan.
//! Project symbols, overloads and access rules are reconsidered by the
//! caller. A changed archive or an idle project drops the entire catalog.
use super::{CallMatches, CallOwner};
use parking_lot::Mutex;
use std::{collections::VecDeque, sync::Arc};

const ENTRIES: usize = 64;
const ENTRY_BYTES: usize = 8192;

struct Entry {
    pattern: String,
    short: Option<String>,
    hits: Arc<CallMatches>,
}

impl Entry {
    fn matches(&self, pattern: &str, short: Option<&str>) -> bool {
        self.pattern == pattern && self.short.as_deref() == short
    }
}

#[derive(Default)]
pub(crate) struct CallNames(Mutex<VecDeque<Entry>>);

impl CallNames {
    pub(super) fn get(&self, pattern: &str, short: Option<&str>) -> Option<Arc<CallMatches>> {
        let mut entries = self.0.lock();
        let index = entries
            .iter()
            .position(|entry| entry.matches(pattern, short))?;
        let entry = entries.remove(index)?;
        let hits = entry.hits.clone();
        entries.push_back(entry);
        Some(hits)
    }

    pub(super) fn insert(&self, pattern: &str, short: Option<&str>, hits: &Arc<CallMatches>) {
        let bytes = pattern.len()
            + short.map_or(0, str::len)
            + hits.owners.capacity() * size_of::<CallOwner>()
            + hits
                .owners
                .iter()
                .map(|o| o.name.capacity() + o.binary.as_ref().map_or(0, |b| b.entry.capacity()))
                .sum::<usize>();
        if hits.incomplete || bytes > ENTRY_BYTES {
            return;
        }
        let mut entries = self.0.lock();
        if entries.iter().any(|entry| entry.matches(pattern, short)) {
            return;
        }
        if entries.len() >= ENTRIES {
            entries.pop_front();
        }
        entries.push_back(Entry {
            pattern: pattern.to_owned(),
            short: short.map(str::to_owned),
            hits: hits.clone(),
        });
    }
}
