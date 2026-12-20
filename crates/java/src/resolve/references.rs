//! Bind common names only on demand. No symbol identifiers cross revisions,
//! even if the edit was in a different file from the cached call site.
use super::{Definition, Resolver};
use crate::{Snapshot, SymbolId};
use anyhow::Result;
use parking_lot::Mutex;
use rivo_core::Budget;
use std::{collections::HashMap, sync::Arc};

const MAX_REFS: usize = 65_536;
const MAX_AMBIGUOUS: usize = 32_768;
const MAX_NAMES: usize = 128;

#[derive(Default)]
pub(super) struct BindingCache(Mutex<Entries>);
#[derive(Default)]
struct Entries {
    names: HashMap<String, Arc<[Binding]>>,
    count: usize,
    ambiguous: usize,
}
pub(super) struct Binding {
    pub definition: Option<Definition>,
    pub recovered: Option<SymbolId>,
    pub ambiguous: Box<[SymbolId]>,
}

impl Snapshot {
    /// Current number of reusable call-site resolutions in this revision.
    pub fn cached_reference_count(&self) -> usize {
        self.resolution.bindings.0.lock().count
    }
}

impl Resolver<'_> {
    pub(super) fn common_bindings(
        &mut self,
        name: &str,
        budget: &Budget,
    ) -> Result<Option<Arc<[Binding]>>> {
        let refs = self.db.references_named(name);
        if !(32..=16_384).contains(&refs.len()) {
            return Ok(None);
        }
        budget.check()?;
        let cache = &self.db.resolution.bindings;
        if let Some(entries) = cache.0.lock().names.get(name).cloned() {
            return Ok(Some(entries));
        }
        let mut bindings = Vec::with_capacity(refs.len());
        let mut ambiguous = 0;
        for (n, &id) in refs.iter().enumerate() {
            if n % 64 == 0 {
                budget.check()?;
            }
            let r = self.resolve(id);
            ambiguous += r.ambiguous.len();
            if ambiguous > MAX_AMBIGUOUS {
                return Ok(None);
            }
            bindings.push(Binding {
                definition: r.def,
                recovered: r.recovered,
                ambiguous: r.ambiguous.into_boxed_slice(),
            });
        }
        let result: Arc<[Binding]> = bindings.into();
        let mut store = cache.0.lock();
        if !store.names.contains_key(name) {
            if store.names.len() >= MAX_NAMES
                || store.count + result.len() > MAX_REFS
                || store.ambiguous + ambiguous > MAX_AMBIGUOUS
            {
                *store = Entries::default();
            }
            store.count += result.len();
            store.ambiguous += ambiguous;
            store.names.insert(name.to_owned(), result.clone());
        }
        Ok(Some(result))
    }
}
