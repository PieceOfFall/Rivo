//! Updates require identical file numbering. Adding, deleting or renaming
//! a path goes through the full builder. A batch never mutates its input.
use super::{IndexStats, RefId, Snapshot, Source, SymbolId};
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::Kind;
use std::{collections::HashMap, sync::Arc};

impl Snapshot {
    /// A transient read-only scope reuses project postings and numbering.
    /// Library method bodies never contribute callers to source references.
    pub fn with_declarations(&self, extra: Vec<Source>, budget: &Budget) -> Result<Self> {
        self.with_declarations_at(extra, None, budget)
    }

    /// A library lookup uses the API level of the SDK supplying the
    /// declarations. Project files keep their own module release settings.
    pub fn with_declarations_at(
        &self,
        extra: Vec<Source>,
        release: Option<u16>,
        budget: &Budget,
    ) -> Result<Self> {
        let mut next = Self {
            files: self.files.clone(),
            stats: self.stats.clone(),
            resolution: Default::default(),
            fragments: Default::default(),
            releases: self.releases.clone(),
            containers: self.containers.clone(),
            paths: self.paths.clone(),
            by_name: self.by_name.clone(),
            refs: self.refs.clone(),
            source_refs: self.source_refs.clone(),
            types: self.types.clone(),
        };
        for source in extra {
            budget.check()?;
            anyhow::ensure!(
                source.unit.refs.is_empty(),
                "Expected a declarations-only source"
            );
            let file = u32::try_from(next.files.len())?;
            let paths = Arc::make_mut(&mut next.paths);
            if paths.contains_key(&source.path) {
                continue;
            }
            paths.insert(source.path.clone(), file);
            next.files.push(source);
            next.patch_file(file, None, budget)?;
        }
        if release.is_some() && next.files.len() > self.files.len() {
            let mut levels = self.releases.to_vec();
            levels.resize(self.files.len(), None);
            levels.resize(next.files.len(), release);
            next.releases = levels.into();
        }
        next.stats.files = next.files.len();
        Ok(next)
    }

    /// A code fragment can resolve references in the host scope. It has a
    /// distinct file id and no reverse postings, path or editable symbols.
    pub(crate) fn with_injection(
        &self,
        host: u32,
        unit: rivo_syntax::Unit,
        budget: &Budget,
    ) -> Result<(Self, u32)> {
        budget.check()?;
        let mut view = self.with_declarations(Vec::new(), budget)?;
        let file = u32::try_from(view.files.len())?;
        view.files.push(Source {
            path: self.path(host).to_owned(),
            unit: Arc::new(unit),
            bytes: 0,
        });
        if let Some(release) = self.release(host) {
            let mut releases = view.releases.to_vec();
            releases.resize(file as usize, None);
            releases.push(Some(release));
            view.releases = releases.into();
        }
        Ok((view, file))
    }

    pub(super) fn reconcile(
        &self,
        files: Vec<Source>,
        mut stats: IndexStats,
        budget: &Budget,
    ) -> Result<Self> {
        if self.files.len() != files.len()
            || self.files.iter().zip(&files).any(|(a, b)| a.path != b.path)
        {
            return Self::build(files, stats, budget);
        }
        let changed = files
            .iter()
            .enumerate()
            .filter_map(|(file, s)| {
                (self.files[file].unit.hash != s.unit.hash).then_some(file as u32)
            })
            .collect::<Vec<_>>();
        stats.changed_files = changed.len();
        if changed.len() > 64
            || self.by_name.needs_rebuild()
            || self.refs.needs_rebuild()
            || self.source_refs.needs_rebuild()
            || self.types.needs_rebuild()
        {
            let mut next = Self::build(files, stats, budget)?;
            next.releases = self.releases.clone();
            next.containers = self.containers.clone();
            return Ok(next);
        }
        stats.incremental = true;
        stats.files = files.len();
        stats.source_bytes = self.stats.source_bytes;
        stats.symbols = self.stats.symbols;
        stats.syntax_errors = self.stats.syntax_errors;
        stats.references = self.stats.references;
        let mut next = Self {
            files,
            stats,
            fragments: if changed.is_empty() {
                self.fragments.clone()
            } else {
                Default::default()
            },
            resolution: if changed.is_empty() {
                self.resolution.clone()
            } else {
                Default::default()
            },
            releases: self.releases.clone(),
            containers: self.containers.clone(),
            paths: self.paths.clone(),
            by_name: self.by_name.clone(),
            refs: self.refs.clone(),
            source_refs: self.source_refs.clone(),
            types: self.types.clone(),
        };
        for file in changed {
            budget.check()?;
            next.patch_file(file, Some(&self.files[file as usize]), budget)?;
        }
        Ok(next)
    }

    fn patch_file(&mut self, file: u32, old: Option<&Source>, budget: &Budget) -> Result<()> {
        let new = &self.files[file as usize];
        let mut declarations = HashMap::<String, Vec<SymbolId>>::new();
        let mut types = HashMap::<String, Vec<SymbolId>>::new();
        let mut references = HashMap::<String, Vec<RefId>>::new();
        if let Some(old) = old {
            self.stats.source_bytes -= old.bytes;
            self.stats.syntax_errors -= old.unit.diagnostics.len();
            self.stats.references -= old.unit.refs.len();
            for (n, s) in old.unit.symbols.iter().enumerate() {
                if s.kind == Kind::Local {
                    continue;
                }
                if !s.is_anonymous() {
                    declarations.entry(s.name.clone()).or_default();
                }
                if s.kind.is_type() {
                    types.entry(old.unit.fqn(n)).or_default();
                }
                self.stats.symbols -= 1;
            }
            for r in &old.unit.refs {
                references.entry(r.name.to_string()).or_default();
            }
        }
        for (n, s) in new.unit.symbols.iter().enumerate() {
            if s.kind == Kind::Local {
                continue;
            }
            self.stats.symbols += 1;
            let id = SymbolId {
                file,
                local: n as u32,
            };
            if !s.is_anonymous() {
                declarations.entry(s.name.clone()).or_default().push(id);
            }
            if s.kind.is_type() {
                types.entry(new.unit.fqn(n)).or_default().push(id);
            }
        }
        for (n, r) in new.unit.refs.iter().enumerate() {
            references
                .entry(r.name.to_string())
                .or_default()
                .push(RefId {
                    file,
                    local: n as u32,
                });
        }
        self.stats.source_bytes += new.bytes;
        self.stats.syntax_errors += new.unit.diagnostics.len();
        self.stats.references += new.unit.refs.len();
        self.by_name
            .apply(file, |id| id.file, declarations, budget)?;
        self.types.apply(file, |id| id.file, types, budget)?;
        self.refs.apply(file, |id| id.file, references, budget)?;
        // Appended library declarations do not contribute project usages.
        if let Some(old) = old {
            self.replace_source_refs(file, &old.unit, budget)?;
        }
        Ok(())
    }
}
