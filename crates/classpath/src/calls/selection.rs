//! Select one call hierarchy root before collecting the caller/callee
//! neighborhood. Only its declaration remains in the traversal scope.
mod ancestors;
use super::{Catalog, Libraries, Location, MAX_BYTES, MAX_SYMBOLS};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{CallPattern, CallQuery, Snapshot, Source, SymbolId};
use std::{cell::Cell, collections::HashSet, sync::Arc};

// Scope expansion keeps just one selected declaration. The temporary
// candidate window can span more small files than the hierarchy itself,
// subject to the same total byte and symbol budgets.
const MAX_CANDIDATE_FILES: usize = CallPattern::LIMIT * 2;

#[derive(Default)]
struct Candidates {
    seen: HashSet<Location>,
    files: Vec<Source>,
    bytes: u64,
    symbols: usize,
    limited: bool,
}

impl Candidates {
    fn add(
        &mut self,
        catalog: &Catalog,
        project: &Project,
        name: &str,
        query: Option<&CallQuery<'_>>,
        budget: &Budget,
    ) -> Result<()> {
        budget.check()?;
        let Some(loc) = catalog.location(name) else {
            return Ok(());
        };
        // Legacy SDK attachments without a runtime class contribute
        // references but cannot be selected as roots. Excluding one is
        // a complete lookup and consumes no declaration budget.
        if query.is_some()
            && catalog.archives.roots[loc.root].kind == crate::roots::Kind::SdkSources
            && let Some(stem) = loc.entry.strip_suffix(".java")
            && catalog.sdk_unpaired.contains(&stem.replace('/', "."))
        {
            return Ok(());
        }
        if self.seen.len() >= MAX_CANDIDATE_FILES
            || self.symbols >= MAX_SYMBOLS
            || self.bytes >= MAX_BYTES
        {
            self.limited |= !self.seen.contains(&loc);
            return Ok(());
        }
        if !self.seen.insert(loc.clone()) {
            return Ok(());
        }
        let source = match query {
            Some(q) => catalog.call_declaration(project, name, loc, Some(q), budget)?,
            None => catalog.archives.declaration(project, name, loc, budget)?,
        };
        if let Some(source) = source {
            self.bytes += source.bytes;
            self.symbols += source.unit.symbols.len();
            if self.bytes <= MAX_BYTES && self.symbols <= MAX_SYMBOLS {
                self.files.push(source);
                return Ok(());
            }
        }
        self.limited = true;
        Ok(())
    }

    fn append(&mut self, db: &Arc<Snapshot>, budget: &Budget) -> Result<Arc<Snapshot>> {
        if self.files.is_empty() {
            return Ok(db.clone());
        }
        Ok(Arc::new(db.with_declarations(
            std::mem::take(&mut self.files),
            budget,
        )?))
    }
}

fn selected(
    project: Arc<Snapshot>,
    scope: &Snapshot,
    id: SymbolId,
    budget: &Budget,
) -> Result<(Arc<Snapshot>, SymbolId)> {
    let base = project.files.len();
    if (id.file as usize) < base {
        return Ok((project, id));
    }
    let source = scope.files[id.file as usize].clone();
    let db = project.with_declarations(vec![source], budget)?;
    Ok((
        Arc::new(db),
        SymbolId {
            file: base as u32,
            ..id
        },
    ))
}

impl Libraries {
    pub(super) fn target(
        &self,
        p: &Project,
        project: Arc<Snapshot>,
        raw: &str,
        strict: bool,
        budget: &Budget,
    ) -> Result<(Arc<Snapshot>, SymbolId)> {
        let query = CallQuery::new(raw)?;
        let short_window = Cell::new(None);
        let remaining = || -> Result<usize> {
            if let Some(value) = short_window.get() {
                return Ok(value);
            }
            let result = self.index(p, budget)?.member_slots(
                &project,
                query.member(),
                query.owner().is_some(),
                budget,
            )?;
            short_window.set(Some(result));
            Ok(result)
        };
        let short_search = || Ok(remaining()? > 0);
        if !strict {
            if let Ok(root) = project.call_target(raw, false) {
                return Ok((project, root));
            }
        } else if (!project.types_named(query.name()).is_empty()
            || query
                .owner()
                .is_some_and(|owner| !project.types_named(owner).is_empty()))
            // An implicit java.lang owner can compete with a qualified
            // project owner. Let both enter the normal candidate window.
            && !query.short_owner().is_some_and(|name| {
                rivo_java_se::is_platform_type(&format!("java.lang.{name}"))
            })
            && let Some(root) = query.direct(&project, budget, short_search)?
        {
            return Ok((project, root));
        }
        let catalog = self.index(p, budget)?;
        let mut names = Candidates::default();
        for name in [Some(query.name()), query.owner()].into_iter().flatten() {
            if project.types_named(name).is_empty()
                && (catalog.get(name).is_some() || query.owner() == Some(name))
            {
                names.add(&catalog, p, name, strict.then_some(&query), budget)?;
            }
        }
        if !strict {
            let db = names.append(&project, budget)?;
            let root = db.call_target(raw, false)?;
            return selected(project, &db, root, budget);
        }

        // Use the folded class-name index first. Exact hits typically
        // need no member table or additional method bodies.
        let short = query.short_owner();
        let mut owners = Vec::new();
        if let Some(simple) = short.filter(|s| !s.is_empty()) {
            catalog
                .classes
                .candidates(&simple.to_lowercase(), budget, |name, _| {
                    if owners.len() < 2
                        && name.rsplit('.').next() == Some(simple)
                        && project.types_named(name).is_empty()
                    {
                        owners.push(name);
                    }
                })?;
        }
        let wide = short.is_none()
            || owners.len() > 1
            || query.owner().is_some_and(|owner| {
                catalog.get(owner).is_none() && catalog.location(owner).is_some()
            });
        if !wide {
            for name in owners {
                names.add(&catalog, p, name, strict.then_some(&query), budget)?;
            }
        }
        let narrow = names.append(&project, budget)?;
        if !wide && let Some(id) = query.direct(&narrow, budget, short_search)? {
            return selected(project, &narrow, id, budget);
        }
        let pattern_text = query.name().replace('$', ".");
        let pattern = CallPattern::new(&pattern_text)?;
        let needle = pattern.member().trim_matches('*');
        let member_slots = if short.is_none() && !needle.is_empty() {
            remaining()?
        } else {
            CallPattern::LIMIT
        };
        if member_slots == 0 {
            return query
                .fallback_with_limit(&rivo_java::Resolver::new(&project), budget, 0)
                .map(|id| (project, id));
        }
        if !needle.is_empty() {
            let matches = catalog.call_members(&pattern, short.filter(|_| wide), budget)?;
            names.limited |= matches.incomplete;
            for name in &matches.names {
                if project.types_named(name).is_empty() {
                    names.add(&catalog, p, name, Some(&query), budget)?;
                }
            }
        }
        if short.is_none() {
            names.connect_parents(&catalog, p, &narrow, &pattern, budget)?;
        }
        let db = names.append(&narrow, budget)?;
        let known = |name: &str| catalog.get(name).is_some();
        let resolver = rivo_java::Resolver::new(&db).with_type_catalog(&known);
        let id = if let Some(id) = query.direct_in(&resolver, budget, short_search)? {
            id
        } else {
            query.fallback_with_limit(&resolver, budget, member_slots)?
        };
        ensure!(
            !names.limited,
            "Call target search was incomplete. Pass one exact signature as symbolFqn or increase the timeout."
        );
        selected(project, &db, id, budget)
    }
}
