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
pub(crate) use calls::{CallMatches, CallNames};
use disk::names;
use rivo_core::Budget;
use std::{collections::BTreeSet, time::Duration};
pub(crate) use table::Tables;
pub(crate) use window::{ArchiveWindow, MemberWindow};

impl Catalog {
    /// The class and symbol providers share the archive scan. A class
    /// without fields or methods still has a key in the class index.
    pub(super) fn scan_symbols(
        &self,
        anchor: Option<u8>,
        budget: &Budget,
        mut hit: impl FnMut(usize, &str, &str, Option<&str>),
    ) -> Result<bool> {
        self.visit_tables(budget, None, |root, table, scan| {
            let kind = &self.archives.roots[root].kind;
            for (i, entry) in table.entries().enumerate() {
                if i % 512 == 0 {
                    scan.check()?;
                }
                if let Some(class) = disk::class_path(entry, kind) {
                    hit(root, entry, class, None);
                }
            }
            table.navigation(anchor, scan, |entry, members| {
                if let Some(class) = disk::class_path(entry, kind) {
                    hit(root, entry, class, Some(members));
                }
            })
        })
    }

    fn class_name(&self, root: usize, entry: &str) -> Option<String> {
        let stem = disk::class_path(entry, &self.archives.roots[root].kind)?;
        (!disk::numbered(stem)).then(|| stem.replace(['/', '$'], "."))
    }

    fn visit_tables(
        &self,
        budget: &Budget,
        sdk_owner: Option<&dyn Fn(&str) -> bool>,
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
                .get(id, root, sdk_owner.filter(|_| root.sdk()), &scan)
                .and_then(|table| accept(id, &table, &scan));
            if result.is_err() {
                budget.check()?;
                incomplete = true;
            }
        }
        Ok(incomplete)
    }
}
