//! Each provider consumes its own slots before call targets are resolved.
//! Keep the best names in bounded buffers. The same class can appear in
//! both providers, but can yield at most one implicit constructor.
use super::{MAX_HITS, SymbolId, SymbolRank};

#[derive(Ord, PartialOrd, Eq, PartialEq)]
pub(super) struct Entry {
    pub rank: SymbolRank,
    pub target: Option<SymbolId>,
}

#[derive(Default)]
pub(super) struct Window {
    entries: Vec<Entry>,
}

impl Window {
    pub fn insert(&mut self, entry: Entry) {
        self.entries.push(entry);
        if self.entries.len() >= 2 * MAX_HITS {
            self.entries.select_nth_unstable(MAX_HITS);
            self.entries.truncate(MAX_HITS);
        }
    }

    pub fn size(&self) -> usize {
        self.entries.len().min(MAX_HITS)
    }

    pub fn select(mut self, limit: usize) -> impl Iterator<Item = (SymbolRank, SymbolId)> {
        self.entries.sort_unstable();
        self.entries
            .into_iter()
            .take(limit)
            .filter_map(|item| item.target.map(|id| (item.rank, id)))
    }
}
