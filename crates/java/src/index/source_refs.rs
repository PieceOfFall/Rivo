//! Candidate uses with no executable expression. Store source-local indices,
//! never a resolved target, so edits to other declarations take effect too.
//! These sites are not callers or editable expression references.
use super::{Snapshot, postings::Postings};
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Lang, Unit};
use std::collections::HashMap;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct SourceRef {
    pub file: u32,
    pub kind: SourceRefKind,
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum SourceRefKind {
    Import(u32),
    Javadoc(u32),
    SuperType(u32),
}

#[derive(Default)]
pub(super) struct Sites(HashMap<String, Vec<SourceRef>>);

impl Sites {
    pub(super) fn collect(
        &mut self,
        file: u32,
        unit: &Unit,
        remove: bool,
        budget: &Budget,
    ) -> Result<()> {
        if unit.lang != Lang::Java {
            return Ok(());
        }
        for (index, import) in unit.imports.iter().enumerate() {
            if index.is_multiple_of(256) {
                budget.check()?;
            }
            let site = SourceRef {
                file,
                kind: SourceRefKind::Import(index as u32),
            };
            for name in import.path.split('.') {
                self.record(name, site, remove);
            }
        }
        for (index, link) in unit.doc_references.iter().enumerate() {
            if index.is_multiple_of(256) {
                budget.check()?;
            }
            let site = SourceRef {
                file,
                kind: SourceRefKind::Javadoc(index as u32),
            };
            for name in link
                .text
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            {
                self.record(name, site, remove);
            }
        }
        for (index, symbol) in unit.symbols.iter().enumerate() {
            if index.is_multiple_of(512) {
                budget.check()?;
            }
            for parent in &symbol.parents {
                let erased = crate::resolve::erase_arguments(parent);
                if let Some(name) = erased.rsplit('.').next() {
                    self.record(
                        name.trim(),
                        SourceRef {
                            file,
                            kind: SourceRefKind::SuperType(index as u32),
                        },
                        remove,
                    );
                }
            }
        }
        Ok(())
    }

    fn record(&mut self, name: &str, site: SourceRef, remove: bool) {
        if name.is_empty() || name == "*" {
            return;
        }
        let entries = if let Some(entries) = self.0.get_mut(name) {
            entries
        } else {
            self.0.entry(name.to_owned()).or_default()
        };
        if !remove && entries.last() != Some(&site) {
            entries.push(site);
        }
    }

    pub(super) fn finish(self) -> Postings<SourceRef> {
        self.0.into()
    }
}

impl Snapshot {
    pub(crate) fn source_refs_named(&self, name: &str) -> &[SourceRef] {
        self.source_refs.get(name)
    }

    pub(super) fn replace_source_refs(
        &mut self,
        file: u32,
        old: &Unit,
        budget: &Budget,
    ) -> Result<()> {
        let mut sites = Sites::default();
        sites.collect(file, old, true, budget)?;
        sites.collect(file, self.unit(file), false, budget)?;
        self.source_refs
            .apply(file, |site| site.file, sites.0, budget)
    }
}
