//! The disk cache stores IDs and display rows only. Rebuild location tables
//! from the active SDK before accepting a hit, then rebase paths per project.
use super::super::disk;
use super::{Index, MAX_RESULT_BYTES, Origin, Row, Session, conditional, scope};
use crate::declarations::MAX_SYMBOLS;
use anyhow::Result;
use rivo_core::Budget;
use std::{collections::HashMap, sync::Arc};

// An override search can admit different SDK callers for the same root
// declaration. Cache only the selected JVM IDs and counts, never project
// symbols or paths. Reuse requires the same initializer inputs.
#[derive(PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(super) struct Search {
    pub key: u32,
    pub contract: bool,
    pub initializers: Arc<[(u32, usize)]>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Memo {
    pub scan: super::Scan,
    pub by_name: HashMap<u32, Vec<usize>>,
    pub matches: HashMap<Search, Arc<[Row]>>,
    pub qualifiers: super::contracts::Facts,
    #[serde(skip)]
    pub bytes: usize,
}

pub(super) fn size(query: &Search, rows: &[Row]) -> usize {
    std::mem::size_of_val(query.initializers.as_ref())
        + rows
            .iter()
            .map(|r| size_of::<Row>() + r.signature.len())
            .sum::<usize>()
}

impl Memo {
    fn checked(mut self, session: &Session, compiled: usize, detached: usize) -> Option<Self> {
        let graph = &session.data.graph;
        self.qualifiers.check(graph)?;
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
        for (query, rows) in &self.matches {
            let key = query.key;
            self.bytes += size(query, rows);
            if self.bytes > MAX_RESULT_BYTES
                || query.initializers.iter().any(|&(id, count)| {
                    !(1..=3_000_000).contains(&count)
                        || super::initializers::owner(graph, id).is_none()
                })
                || (!valid_method(key) && source_file(key).is_none_or(|f| f >= detached))
                || rows.iter().any(|r| {
                    !(1..=3_000_000).contains(&r.usages)
                        || r.signature.is_empty()
                        || match r.location {
                            Origin::Detached(f) => f >= detached || source_file(r.key) != Some(f),
                            Origin::Initializer(field) => {
                                field.is_some_and(|v| v as usize >= MAX_SYMBOLS)
                                    || super::initializers::owner(graph, r.key).is_none()
                            }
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
        let locations = conditional::guards::entries(&session.catalog);
        let file = disk::File::sources(&session.data.roots, &session.catalog.archives.roots);
        let cached = file
            .as_ref()
            .and_then(disk::File::read::<Memo>)
            .filter(|m| m.scan.valid(locations.len()));
        budget.check()?;
        let files = |ids: &[usize]| {
            let extra = ids
                .iter()
                .map(|&i| locations[i])
                .filter(|loc| !documents.iter().any(|d| &d.location == *loc));
            conditional::files(session, extra, budget)
        };
        let loaded = if let Some(memo) = cached {
            let compiled = files(&memo.scan.guards)?;
            memo.checked(session, compiled.len(), documents.len())
                .map(|m| (compiled, m))
        } else {
            None
        };
        let (conditional, memo) = if let Some(pair) = loaded {
            pair
        } else {
            let scan = match &session.initial_guards {
                Some(hits) => hits.clone(),
                None => conditional::guards::scan(&session.catalog, &locations, budget)?,
            };
            let compiled = files(&scan.guards)?;
            let by_name = conditional::select(session, &compiled, budget)?;
            (
                compiled,
                Memo {
                    scan,
                    by_name,
                    ..Default::default()
                },
            )
        };
        Ok(Self {
            catalog: Arc::downgrade(&session.catalog),
            parsed: Default::default(),
            documents,
            source_entries: memo
                .scan
                .examples
                .values()
                .flatten()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .map(|i| (i, locations[i].clone()))
                .collect(),
            conditional,
            memo,
            file,
        })
    }
}
