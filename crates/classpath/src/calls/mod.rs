//! Select bounded, read-only library signatures around a call tree. Scope
//! lifetime is one query. The archive catalog caches only declaration units.

mod attachment;
mod dependencies;
mod library_overrides;
mod platform;
mod scope;
mod selection;
pub(crate) use platform::Cache as CallCache;
mod visibility;

use crate::declarations::{MAX_BYTES, MAX_CLASSES, MAX_SYMBOLS};
use crate::{Libraries, archive::Location, catalog::Catalog};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{CallNode, CallOptions, Direction, Resolver, Snapshot, Source};
use std::{collections::BTreeSet, sync::Arc};
use visibility::Visibility;

impl Catalog {
    fn location(&self, name: &str) -> Option<Location> {
        // Nested classes attached as Java source share the enclosing file.
        let direct = self.get(name);
        if direct.is_some_and(|loc| !loc.binary()) {
            return direct.cloned();
        }
        let mut enclosing = name;
        while let Some((outer, _)) = enclosing.rsplit_once('.') {
            if let Some(source) = self.get(outer).filter(|loc| !loc.binary()) {
                return Some(source.clone());
            }
            enclosing = outer;
        }
        direct.cloned()
    }

    fn declaration(
        &self,
        project: &Project,
        name: &str,
        budget: &Budget,
    ) -> Result<Option<Source>> {
        let Some(loc) = self.location(name) else {
            return Ok(None);
        };
        let loc = if self.archives.roots[loc.root].sdk() {
            loc
        } else {
            self.indexed_binary(name, &loc).unwrap_or(loc)
        };
        self.call_declaration(project, name, loc, None, budget)
    }
}

impl Libraries {
    pub fn call_tree(
        &self,
        p: &Project,
        project: Arc<Snapshot>,
        query: &str,
        direction: Direction,
        options: &CallOptions,
        budget: &Budget,
    ) -> Result<CallNode> {
        let mut visible = Visibility::new(self, p, &project, budget);
        let files = project.files.len();
        let (base, symbol) = self.target(p, project, query, options.idea_compat, budget)?;
        let seed = scope::Seed::from_target(&base, symbol, files, direction, options, budget)?;
        let db = self.call_scope(p, base, seed, &mut visible, budget)?;
        Resolver::new(&db).hierarchy_with(symbol, direction, options, budget, &mut visible)
    }

    fn call_scope(
        &self,
        p: &Project,
        project: Arc<Snapshot>,
        seed: scope::Seed,
        visible: &mut Visibility<'_>,
        budget: &Budget,
    ) -> Result<Arc<Snapshot>> {
        if seed.is_empty() {
            return Ok(project);
        }
        let catalog = visible.catalog()?;
        let mut seen = BTreeSet::new();
        let project_files = project.files.len();
        let mut db = project;
        let mut bytes = 0;
        let mut symbols = 0;
        let mut callers = seed.callers().peekable();
        if callers.peek().is_some() {
            let classpath = visible.compiler()?;
            for (file, parents_only) in callers {
                budget.check()?;
                let next = classpath.for_calls(
                    p,
                    &db,
                    file,
                    parents_only,
                    seed.outgoing_sites(),
                    budget,
                )?;
                let extra = &next.files[db.files.len()..];
                let size = extra.iter().map(|s| s.bytes).sum::<u64>();
                let count = extra.iter().map(|s| s.unit.symbols.len()).sum::<usize>();
                if bytes + size > MAX_BYTES
                    || symbols + count > MAX_SYMBOLS
                    || next.files.len() - project_files > MAX_CLASSES
                {
                    break;
                }
                bytes += size;
                symbols += count;
                db = next;
            }
        }
        let remaining = MAX_CLASSES - (db.files.len() - project_files);
        // Chained receiver types become visible one level at a time. A
        // single layer suffices for most imports, two for System.out.
        for _ in 0..5 {
            budget.check()?;
            let mut additions = Vec::new();
            for class in seed.classes(&db, &catalog, budget)? {
                if seen.len() >= remaining {
                    break;
                }
                if !db.types_named(&class).is_empty() || !seen.insert(class.clone()) {
                    continue;
                }
                let Some(source) = catalog.declaration(p, &class, budget)? else {
                    continue;
                };
                bytes += source.bytes;
                symbols += source.unit.symbols.len();
                if bytes > MAX_BYTES || symbols > MAX_SYMBOLS {
                    break;
                }
                additions.push(source);
            }
            if additions.is_empty() {
                break;
            }
            db = Arc::new(db.with_declarations_at(additions, catalog.sdk_release, budget)?);
        }
        Ok(db)
    }
}
