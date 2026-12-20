//! Select one call hierarchy root before collecting the caller/callee
//! neighborhood. Only its declaration remains in the traversal scope.
mod ancestors;
mod compact;
mod compiled;
mod labels;
use super::{Catalog, Libraries, Location, MAX_BYTES, MAX_SYMBOLS};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{CallPattern, CallQuery, Snapshot, Source, SymbolId};
use std::{cell::OnceCell, collections::HashSet, sync::Arc};

// Scope expansion keeps just one selected declaration. The temporary
// candidate window can span more small files than the hierarchy itself,
// subject to the same total byte and symbol budgets.
const MAX_CANDIDATE_FILES: usize = CallPattern::LIMIT * 2;

#[derive(Default)]
struct Candidates {
    seen: HashSet<Location>,
    files: Vec<Source>,
    bytes: u64,
    attachments: u64,
    symbols: usize,
    limited: bool,
}

impl Catalog {
    fn bind_mirror(
        &self,
        project: &Project,
        name: &str,
        file: &mut Source,
        read: &mut u64,
        budget: &Budget,
    ) -> Result<()> {
        let Some(primary) = file.unit.binary_source.as_deref() else {
            return Ok(());
        };
        if !self
            .get(primary)
            .is_some_and(|loc| !self.archives.roots[loc.root].sdk())
        {
            return Ok(());
        }
        if let Some(mirror) = crate::source_signature::Mirror::lookup(
            project,
            self,
            Some(primary),
            file.unit.binary_version,
            name,
            budget,
        )? {
            *read += mirror.file.bytes;
            ensure!(
                *read <= MAX_READ,
                "Call hierarchy attachment read limit exceeded"
            );
            mirror.bind(self, file, budget)?;
        }
        Ok(())
    }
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
        let loc = if query.is_some() && !catalog.archives.roots[loc.root].sdk() {
            catalog.indexed_binary(name, &loc).unwrap_or(loc)
        } else if query.is_some() {
            catalog.attached_location(name, loc, budget)?
        } else {
            loc
        };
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
        if let Some(mut source) = source {
            if query.is_some() {
                catalog.bind_mirror(project, name, &mut source, &mut self.attachments, budget)?;
            }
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

    fn append(
        &mut self,
        db: &Arc<Snapshot>,
        catalog: &Catalog,
        budget: &Budget,
    ) -> Result<Arc<Snapshot>> {
        if self.files.is_empty() {
            return Ok(db.clone());
        }
        Ok(Arc::new(db.with_declarations_at(
            std::mem::take(&mut self.files),
            catalog.sdk_release,
            budget,
        )?))
    }
}

fn selected(
    catalog: &Catalog,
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
    let db = project.with_declarations_at(vec![source], catalog.sdk_release, budget)?;
    Ok((
        Arc::new(db),
        SymbolId {
            file: base as u32,
            ..id
        },
    ))
}

const MAX_READ: u64 = 48 << 20;

struct Lookup<'a> {
    catalog: &'a Catalog,
    project: &'a Project,
    query: &'a CallQuery<'a>,
    budget: &'a Budget,
}

impl Lookup<'_> {
    fn finish(
        &self,
        project: Arc<Snapshot>,
        scope: &Snapshot,
        id: SymbolId,
        labels: &mut labels::Labels,
    ) -> Result<(Arc<Snapshot>, SymbolId)> {
        let project_file_count = project.files.len() as u32;
        if id.file >= project_file_count
            && let Some((file, method)) = labels.declaration(self, scope, id)?
        {
            let populated = project.with_declarations_at(
                vec![file.files[0].clone()],
                self.catalog.sdk_release,
                self.budget,
            )?;
            return Ok((
                Arc::new(populated),
                SymbolId {
                    file: project_file_count,
                    local: method.local,
                },
            ));
        }
        selected(self.catalog, project, scope, id, self.budget)
    }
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
        let mut query = CallQuery::new(raw)?;
        let member = query.member();
        let short = query.short_owner();
        let short_window = OnceCell::new();
        let remaining = || -> Result<&crate::members::MemberWindow> {
            if let Some(value) = short_window.get() {
                return Ok(value);
            }
            let result =
                self.index(p, budget)?
                    .member_slots(&project, member, short.is_some(), budget)?;
            Ok(short_window.get_or_init(|| result))
        };
        let short_window = || {
            let window = remaining()?;
            Ok((window.remaining, window.types.as_ref()))
        };
        if !strict && let Ok(root) = project.enhanced_call_target(raw, budget) {
            return Ok((project, root));
        }
        let catalog = self.index(p, budget)?;
        let mut names = Candidates::default();
        let walk = if strict {
            compiled::lookup(&catalog, &project, &query, budget)?
        } else {
            None
        };
        if let Some(walk) = &walk {
            walk.load_candidates(&mut names, &catalog, p, &query, budget)?;
        }
        for name in [Some(query.name()), query.owner()].into_iter().flatten() {
            // QualifiedNameProvider may find a field rather than a
            // callable, or find no member on the project class. The
            // independent symbol model still visits same-FQN library
            // declarations. Leave identity merging to the call query.
            if (project.types_named(name).is_empty() || (strict && query.owner() == Some(name)))
                && (catalog.get(name).is_some() || query.owner() == Some(name))
            {
                names.add(&catalog, p, name, strict.then_some(&query), budget)?;
            }
        }
        if !strict {
            let db = names.append(&project, &catalog, budget)?;
            let root = db.enhanced_call_target(raw, budget)?;
            return selected(&catalog, project, &db, root, budget);
        }

        // Use the folded class-name index first. Exact hits typically
        // need no member table or additional method bodies.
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
        let pattern = CallPattern::new(query.spelling())?;
        if short.is_some() {
            names.connect_parents(&catalog, p, &project, &query, &pattern, budget)?;
        }
        let narrow = names.append(&project, &catalog, budget)?;
        if let Some(walk) = &walk {
            walk.bind(&catalog, &narrow, &mut query, budget)?;
        }
        if !wide && !names.limited {
            let known = |name: &str| catalog.get(name).is_some();
            let resolver = rivo_java::Resolver::new(&narrow).with_type_catalog(&known);
            if let Some(id) = query.exact_in(&resolver, &pattern, budget, short_window)? {
                return Lookup {
                    catalog: &catalog,
                    project: p,
                    query: &query,
                    budget,
                }
                .finish(project, &narrow, id, &mut labels::Labels::default());
            }
        }
        let needle = pattern.member().trim_matches('*');
        let (member_slots, types) = if short.is_none() && !needle.is_empty() {
            let w = remaining()?;
            (w.remaining, w.types.as_ref())
        } else {
            (CallPattern::LIMIT, &[][..])
        };
        if member_slots == 0 {
            let id = query.select_unqualified(
                &rivo_java::Resolver::new(&project),
                &pattern,
                budget,
                0,
                &[],
                |_| Ok(None),
            )?;
            return Ok((project, id));
        }
        if !needle.is_empty() {
            let matches = catalog.call_members(&pattern, short.filter(|_| wide), budget)?;
            if short.is_none() && names.seen.is_empty() && matches.owners.len() > member_slots {
                return Lookup {
                    catalog: &catalog,
                    project: p,
                    query: &query,
                    budget,
                }
                .select(project.clone(), &pattern, &matches, remaining()?);
            }
            names.limited |= matches.incomplete;
            for owner in &matches.owners {
                let name = &owner.name;
                if project.types_named(name).is_empty() {
                    names.add(&catalog, p, name, Some(&query), budget)?;
                }
            }
        }
        if short.is_none() || !names.files.is_empty() {
            names.connect_parents(&catalog, p, &narrow, &query, &pattern, budget)?;
        }
        let db = names.append(&narrow, &catalog, budget)?;
        let known = |name: &str| catalog.get(name).is_some();
        let resolver = rivo_java::Resolver::new(&db).with_type_catalog(&known);
        if !Arc::ptr_eq(&db, &narrow)
            && let Some(walk) = &walk
        {
            walk.bind(&catalog, &db, &mut query, budget)?;
        }
        let id = if short.is_some() {
            query.select_qualified(&resolver, &pattern, budget, short_window)?
        } else {
            query.select_unqualified(&resolver, &pattern, budget, member_slots, types, |_| {
                Ok(None)
            })?
        };
        ensure!(
            !names.limited,
            "Call target search was incomplete. Pass one exact signature as symbolFqn or increase the timeout."
        );
        Lookup {
            catalog: &catalog,
            project: p,
            query: &query,
            budget,
        }
        .finish(project, &db, id, &mut labels::Labels::default())
    }
}
