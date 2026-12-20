//! Full SDK source parses can serve several different call targets. Keep a
//! small serialized working set in the current SDK catalog. This does not
//! cache bindings or change the contents or ordering of a resolution batch.
use anyhow::Result;
use parking_lot::Mutex;
use rivo_core::Budget;
use rivo_syntax::{Unit, parse_call_source};
use std::{collections::VecDeque, sync::Arc};

const MAX_BYTES: usize = 8 << 20;
const MAX_ENTRIES: usize = 256;
type Key = [u8; 32];

#[derive(Default)]
struct Entries {
    items: VecDeque<(Key, Arc<[u8]>)>,
    bytes: usize,
}

impl Entries {
    fn lookup(&mut self, key: &Key) -> Option<Arc<[u8]>> {
        let i = self.items.iter().position(|(k, _)| k == key)?;
        let row = self.items.remove(i)?;
        let bytes = row.1.clone();
        self.items.push_back(row);
        Some(bytes)
    }

    fn insert(&mut self, key: Key, bytes: Arc<[u8]>) {
        if bytes.len() > MAX_BYTES || self.items.iter().any(|(k, _)| *k == key) {
            return;
        }
        while self.items.len() >= MAX_ENTRIES || self.bytes + bytes.len() > MAX_BYTES {
            let Some((_, old)) = self.items.pop_front() else {
                break;
            };
            self.bytes -= old.len();
        }
        self.bytes += bytes.len();
        self.items.push_back((key, bytes));
    }
}

#[derive(Default)]
pub(super) struct Parsed(Mutex<Entries>);

impl Parsed {
    pub(super) fn full(&self, text: &str, budget: &Budget) -> Result<Unit> {
        budget.check()?;
        let key = *blake3::hash(text.as_bytes()).as_bytes();
        let cached = self.0.lock().lookup(&key);
        if let Some(bytes) = cached
            && let Ok(unit) = postcard::from_bytes(&bytes)
        {
            budget.check()?;
            return Ok(unit);
        }
        let unit = parse_call_source(text, budget)?;
        if let Ok(bytes) = postcard::to_allocvec(&unit)
            && bytes.len() <= MAX_BYTES
        {
            budget.check()?;
            let encoded = Arc::from(bytes);
            self.0.lock().insert(key, encoded);
        }
        Ok(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reuse_preserves_ids_and_doc_sites_and_never_shares_mutations() -> Result<()> {
        let p = Parsed::default();
        let text = "class C { /** {@snippet : C.run(); } */ static void run() { Object x=new Object(); x.toString(); } }";
        let budget = Budget::seconds(5);
        let mut first = p.full(text, &budget)?;
        let original = postcard::to_allocvec(&first)?;
        assert!(!first.doc_references.is_empty());
        first.discard_references();
        let second = p.full(text, &budget)?;
        assert_eq!(postcard::to_allocvec(&second)?, original);
        let changed = p.full(&text.replace("run", "go"), &budget)?;
        assert_ne!(second.hash, changed.hash);
        assert_eq!(p.0.lock().items.len(), 2);
        budget.cancel.cancel();
        assert!(p.full(text, &budget).is_err());
        Ok(())
    }
    #[test]
    fn bounded_by_bytes_and_count_with_recency() {
        let mut entries = Entries::default();
        for n in 0..MAX_ENTRIES {
            entries.insert([n as u8; 32], Arc::from([1u8; 16]));
        }
        assert!(entries.lookup(&[0; 32]).is_some());
        let mut key = [0; 32];
        key[3] = 1;
        entries.insert(key, Arc::from([2u8; 8]));
        assert!(entries.lookup(&[1; 32]).is_none());
        assert!(entries.lookup(&[0; 32]).is_some());
        key[3] = 2;
        entries.insert(key, vec![1; MAX_BYTES].into());
        assert_eq!(entries.items.len(), 1);
        assert_eq!(entries.bytes, MAX_BYTES);
    }
}
