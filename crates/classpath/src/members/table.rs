//! Fold once per archive and locate candidate rows by byte offset. There
//! is no copy of a query result here. Scope, case priority and declaration
//! verification are applied anew for each request.
use super::{Root, names};
use anyhow::{Result, ensure};
use parking_lot::Mutex;
use rivo_core::Budget;
use std::{collections::BTreeMap, sync::Arc, time::Duration};

const MAX_RESIDENT: usize = 32 << 20;
struct Row {
    start: u32,
    end: u32,
    folded: u32,
}
pub(super) struct Table {
    raw: String,
    folded: String,
    rows: Vec<Row>,
}

impl Table {
    fn load(root: &Root, budget: &Budget) -> Result<Self> {
        let raw = names(root, budget)?;
        let mut rows = Vec::new();
        let mut folded = String::with_capacity(raw.len());
        let mut start = 0;
        for (i, line) in raw.split_inclusive('\n').enumerate() {
            if i % 1024 == 0 {
                budget.check()?;
            }
            let end = start + line.len();
            if let Some((_, members)) = line.split_once('\t') {
                ensure!(
                    rows.len() < 500_000,
                    "Too many class entries in member table"
                );
                rows.push(Row {
                    start: start as u32,
                    end: end as u32,
                    folded: folded.len() as u32,
                });
                folded.push_str(&members.to_lowercase());
            }
            start = end;
        }
        folded.shrink_to_fit();
        rows.shrink_to_fit();
        Ok(Self { raw, folded, rows })
    }

    pub(super) fn entries(&self) -> impl Iterator<Item = &str> {
        self.raw
            .lines()
            .map(|row| row.split_once('\t').map_or(row, |(name, _)| name))
            .filter(|entry| entry.ends_with(".class"))
    }

    fn bytes(&self) -> usize {
        self.raw.capacity()
            + self.folded.capacity()
            + self.rows.capacity() * std::mem::size_of::<Row>()
    }

    pub fn search(
        &self,
        lower: &str,
        budget: &Budget,
        mut hit: impl FnMut(&str, &str),
    ) -> Result<()> {
        if lower.is_empty() || lower.contains(['\n', '\r', '\t']) {
            return Ok(());
        }
        let finder = memchr::memmem::Finder::new(lower.as_bytes());
        let mut cursor = 0;
        let mut n = 0;
        while let Some(offset) = finder.find(&self.folded.as_bytes()[cursor..]) {
            n += 1;
            if n % 128 == 0 {
                budget.check()?;
            }
            let next = self
                .rows
                .partition_point(|r| r.folded as usize <= cursor + offset);
            let row = &self.rows[next - 1];
            let raw = self.raw[row.start as usize..row.end as usize].trim_end_matches(['\n', '\r']);
            if let Some((class, members)) = raw.split_once('\t') {
                hit(class, members);
            }
            let Some(after) = self.rows.get(next) else {
                break;
            };
            cursor = after.folded as usize;
        }
        budget.check()
    }
}

#[derive(Default)]
struct State {
    by_root: BTreeMap<usize, Arc<Table>>,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct Tables(Mutex<State>);
impl Tables {
    pub(super) fn get(&self, id: usize, root: &Root, budget: &Budget) -> Result<Arc<Table>> {
        let mut state = loop {
            budget.check()?;
            if let Some(slot) = self.0.try_lock_for(Duration::from_millis(20)) {
                break slot;
            }
        };
        if let Some(table) = state.by_root.get(&id) {
            return Ok(table.clone());
        }
        let table = Arc::new(Table::load(root, budget)?);
        let bytes = table.bytes();
        if state.bytes + bytes <= MAX_RESIDENT {
            state.by_root.insert(id, table.clone());
            state.bytes += bytes;
        }
        Ok(table)
    }
}
