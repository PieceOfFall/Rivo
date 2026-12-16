//! The disk cache stores IDs and display rows only. Rebuild location tables
//! from the active SDK before accepting a hit, then rebase paths per project.
use super::super::disk;
use super::{Index, MAX_RESULT_BYTES, Origin, Row, Session, conditional, scope};
use crate::declarations::MAX_SYMBOLS;
use anyhow::Result;
use rivo_core::Budget;
use std::{collections::HashMap, sync::Arc};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Memo {
    pub by_name: HashMap<u32, Vec<usize>>,
    pub matches: HashMap<(u32, bool), Arc<[Row]>>,
    #[serde(skip)]
    pub bytes: usize,
}

pub(super) fn size(rows: &[Row]) -> usize {
    rows.iter()
        .map(|r| size_of::<Row>() + r.signature.len())
        .sum()
}

impl Memo {
    fn checked(mut self, session: &Session, compiled: usize, detached: usize) -> Option<Self> {
        let graph = &session.data.graph;
        let valid_method = |k: u32| (k as usize) < graph.methods.len();
        let source_file = |k: u32| {
            k.checked_sub(scope::SOURCE)
                .map(|x| x as usize / MAX_SYMBOLS)
        };
        if self.matches.len() > 2048
            || self.by_name.values().map(Vec::len).sum::<usize>() > conditional::MAX_NAMES
            || self.by_name.iter().any(|(&name, ids)| {
                !graph.has_name(name)
                    || ids.is_empty()
                    || ids.last().is_some_and(|id| *id >= compiled)
                    || ids.windows(2).any(|pair| pair[0] >= pair[1])
            })
        {
            return None;
        }
        for (&(key, _), rows) in &self.matches {
            self.bytes += size(rows);
            if self.bytes > MAX_RESULT_BYTES
                || (!valid_method(key) && source_file(key).is_none_or(|f| f >= detached))
                || rows.iter().any(|r| {
                    !(1..=3_000_000).contains(&r.usages)
                        || r.signature.is_empty()
                        || match r.location {
                            Origin::Detached(f) => f >= detached || source_file(r.key) != Some(f),
                            Origin::Compiled => !valid_method(r.key),
                        }
                })
            {
                return None;
            }
        }
        Some(self)
    }
}

impl Index {
    pub(super) fn load(session: &Session, budget: &Budget) -> Result<Self> {
        let documents = session.documents(budget)?;
        let conditional = conditional::files(session, budget)?;
        let file = disk::File::sources(&session.data.roots, &session.catalog.archives.roots);
        let cached = file
            .as_ref()
            .and_then(disk::File::read::<Memo>)
            .and_then(|m| m.checked(session, conditional.len(), documents.len()));
        budget.check()?;
        let memo = match cached {
            Some(memo) => memo,
            None => Memo {
                by_name: conditional::select(session, &conditional, budget)?,
                ..Default::default()
            },
        };
        Ok(Self {
            catalog: Arc::downgrade(&session.catalog),
            documents,
            conditional,
            memo,
            file,
        })
    }
}
