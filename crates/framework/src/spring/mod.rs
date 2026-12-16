//! Static Spring model. Every id refers to the same immutable code snapshot.
//! Profile conditions and uncertain injections are exposed to the caller.
pub mod advice;
pub mod autoconfigure;
mod beans;
pub mod config;
pub mod gateway;
mod injection;
mod routes;
pub use beans::Bean;
pub use injection::Dependency;
pub use routes::Route;

use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Snapshot, SymbolId};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub struct Spring {
    pub beans: Vec<Bean>,
    pub routes: Vec<Route>,
    pub clients: BTreeMap<SymbolId, Vec<Route>>,
    by_type: BTreeMap<String, Vec<usize>>,
    declarations: BTreeMap<SymbolId, usize>,
}

impl Spring {
    pub fn declaration(&self, id: SymbolId) -> Option<&Bean> {
        self.declarations.get(&id).map(|p| &self.beans[*p])
    }
    pub fn candidates(&self, ty: &str) -> impl Iterator<Item = &Bean> {
        self.by_type
            .get(ty)
            .into_iter()
            .flatten()
            .map(|n| &self.beans[*n])
    }
}

pub type Cache = crate::cache::RevisionCache<Spring>;
impl Cache {
    pub fn resolve(&self, db: &Arc<Snapshot>, budget: &Budget) -> Result<Arc<Spring>> {
        self.get_or_build(db, budget, Spring::discover)
    }
}
mod dispatch;
mod trace;
pub use trace::Trace;
