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
pub(crate) struct Table {
    raw: String,
    folded: String,
    rows: Vec<Row>,
    unicode: Vec<u32>,
}

impl Table {
    fn load(root: &Root, owner: Option<&dyn Fn(&str) -> bool>, budget: &Budget) -> Result<Self> {
        let raw = names(root, owner, budget)?;
        let mut rows = Vec::new();
        let mut unicode = Vec::new();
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
                if !members.is_ascii() {
                    unicode.push(rows.len() as u32);
                }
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
        Ok(Self {
            raw,
            folded,
            rows,
            unicode,
        })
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
            + self.unicode.capacity() * std::mem::size_of::<u32>()
    }

    fn visit(&self, row: &Row, hit: &mut impl FnMut(&str, &str)) {
        let line = &self.raw[row.start as usize..row.end as usize];
        if let Some((class, members)) = line.trim_end_matches(['\n', '\r']).split_once('\t') {
            hit(class, members);
        }
    }

    // A folded substring can rule out ordinary ASCII rows, but a Han
    // declaration can also match pinyin. Conversely, keyboard layout and
    // simple case conversion can map non-ASCII input to ASCII declarations.
    pub(super) fn navigation(
        &self,
        anchor: Option<u8>,
        budget: &Budget,
        mut hit: impl FnMut(&str, &str),
    ) -> Result<()> {
        if let Some(ch) = anchor {
            let letter = char::from(ch).to_ascii_lowercase();
            let mut bytes = [0; 4];
            let lower = letter.encode_utf8(&mut bytes);
            self.search(lower, budget, &mut hit)?;
            for (i, &index) in self.unicode.iter().enumerate() {
                if i % 128 == 0 {
                    budget.check()?;
                }
                let index = index as usize;
                let start = self.rows[index].folded as usize;
                let end = self
                    .rows
                    .get(index + 1)
                    .map_or(self.folded.len(), |r| r.folded as usize);
                if !self.folded[start..end].contains(letter) {
                    self.visit(&self.rows[index], &mut hit);
                }
            }
        } else {
            for index in 0..self.rows.len() {
                if index % 128 == 0 {
                    budget.check()?;
                }
                self.visit(&self.rows[index], &mut hit);
            }
        }
        budget.check()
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
            self.visit(&self.rows[next - 1], &mut hit);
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
    pub(crate) fn get(
        &self,
        id: usize,
        root: &Root,
        owner: Option<&dyn Fn(&str) -> bool>,
        budget: &Budget,
    ) -> Result<Arc<Table>> {
        let mut state = loop {
            budget.check()?;
            if let Some(slot) = self.0.try_lock_for(Duration::from_millis(20)) {
                break slot;
            }
        };
        if let Some(table) = state.by_root.get(&id) {
            return Ok(table.clone());
        }
        if owner.is_some() {
            drop(state);
            return Ok(Arc::new(Table::load(root, owner, budget)?));
        }
        let table = Arc::new(Table::load(root, None, budget)?);
        let bytes = table.bytes();
        if state.bytes + bytes <= MAX_RESIDENT {
            state.by_root.insert(id, table.clone());
            state.bytes += bytes;
        }
        Ok(table)
    }
}
