//! Per-archive member names only filter candidates. The caller checks
//! every emitted match against the original source or class file.
mod calls;
mod disk;
mod table;
mod window;
use crate::{
    archive::Location,
    catalog::Catalog,
    roots::{Kind, Root},
};
use anyhow::Result;
pub(crate) use calls::CallNames;
use disk::names;
use rivo_core::{Budget, Scope};
use std::{collections::BTreeSet, time::Duration};
pub(crate) use table::Tables;

pub(super) struct Matches<'a> {
    pub hits: Vec<(&'a String, &'a Location)>,
    pub incomplete: bool,
}

impl Catalog {
    pub fn find_members<'a>(
        &'a self,
        query: &str,
        scope: &Scope,
        budget: &Budget,
    ) -> Result<Matches<'a>> {
        let in_scope = |loc: &Location| {
            scope.unrestricted() || scope.matches_archive(&self.archives.path(loc), &loc.entry)
        };
        // For a narrow scope it costs less to read the declarations directly.
        if !scope.unrestricted() || self.classes.len() <= 80 {
            let mut selected = Vec::new();
            for (i, (name, loc)) in self.classes.iter().enumerate() {
                if i % 512 == 0 {
                    budget.check()?;
                }
                if in_scope(loc) {
                    selected.push((name, loc));
                }
                if selected.len() > 80 {
                    break;
                }
            }
            if selected.len() <= 80 {
                return Ok(Matches {
                    hits: selected,
                    incomplete: false,
                });
            }
        }
        let lower = query.to_lowercase();
        let mut hits = BTreeSet::new();
        let cutoff = Duration::from_millis(1600);
        let mut incomplete = self.visit_tables(budget, |root, table, scan| {
            table.search(&lower, scan, |entry, members| {
                let Some(class) = self.class_name(root, entry) else {
                    return;
                };
                let score = u8::from(!members.split('\t').any(|m| m == query));
                if let Some((name, loc)) = self.classes.get_key_value(&class)
                    && in_scope(loc)
                {
                    hits.insert((score, name));
                }
            })
        })?;
        // There may be sources without a corresponding binary archive.
        for name in &self.standalone {
            budget.check()?;
            let Some(loc) = self.classes.get(name) else {
                continue;
            };
            if !in_scope(loc) {
                continue;
            }
            if hits.len() > 4096 || budget.remaining() <= cutoff {
                incomplete = true;
                break;
            }
            match self.archives.content(loc, budget) {
                Ok(data)
                    if String::from_utf8_lossy(&data)
                        .to_lowercase()
                        .contains(&lower) =>
                {
                    hits.insert((2, name));
                }
                Err(_) => {
                    budget.check()?;
                    incomplete = true;
                }
                _ => {}
            }
        }
        Ok(Matches {
            hits: hits
                .into_iter()
                .filter_map(|(_, name)| self.classes.get(name).map(|loc| (name, loc)))
                .collect(),
            incomplete,
        })
    }

    fn class_name(&self, root: usize, entry: &str) -> Option<String> {
        let stem = disk::class_path(entry, &self.archives.roots[root].kind)?;
        Some(stem.replace(['/', '$'], "."))
    }

    fn visit_tables(
        &self,
        budget: &Budget,
        mut accept: impl FnMut(usize, &table::Table, &Budget) -> Result<()>,
    ) -> Result<bool> {
        let mut incomplete = false;
        let cutoff = Duration::from_millis(1600);
        for (id, root) in self.archives.roots.iter().enumerate() {
            if matches!(root.kind, Kind::SdkSources)
                || root
                    .path
                    .file_name()
                    .is_some_and(|s| s.to_string_lossy().ends_with("-sources.jar"))
            {
                continue;
            }
            if budget.remaining() <= cutoff {
                incomplete = true;
                break;
            }
            let scan = Budget::new(
                budget.cancel.clone(),
                budget.remaining().saturating_sub(cutoff),
            );
            let result = self
                .members
                .get(id, root, &scan)
                .and_then(|table| accept(id, &table, &scan));
            if result.is_err() {
                budget.check()?;
                incomplete = true;
            }
        }
        Ok(incomplete)
    }
}
