//! Merge indexed binary declarations, source mirrors and project symbols.
//! Never rank using an archive path. An entry becomes a file location
//! only after its owner, member signature and navigation target are known.
mod candidates;
mod overrides;
use crate::source_signature::Mirror;
use crate::{Libraries, archive::Location, catalog::Catalog, classfile, declarations::relative};
use anyhow::{Result, ensure};
use candidates::{Candidate, Window};
use overrides::Hierarchy;
use rivo_core::{Budget, Project, Scope, Search};
use rivo_java::{Resolver, Snapshot, SymbolPage, SymbolRank, SymbolSearch};
use rivo_syntax::Kind;
use serde_json::Value;

struct Lookup<'a> {
    catalog: &'a Catalog,
    project: &'a Project,
    query: &'a SymbolSearch<'a>,
    budget: &'a Budget,
    scope: Scope,
    strict: bool,
    parents: overrides::Parents,
}

impl Lookup<'_> {
    fn visible(&self, loc: &Location) -> bool {
        self.scope.unrestricted()
            || self
                .scope
                .matches_archive(&self.catalog.archives.path(loc), &loc.entry)
    }

    fn path(&self, loc: &Location) -> String {
        let origin = &self.catalog.archives.roots[loc.root];
        if self.strict {
            format!(
                "{}!/{}",
                relative(self.project.root(), &origin.path),
                loc.entry
            )
        } else {
            self.catalog.archives.path(loc)
        }
    }

    fn emit(
        &self,
        page: &mut SymbolPage,
        rank: SymbolRank,
        class: &Location,
        mirror: Option<&Mirror>,
        member: Option<&classfile::Member<'_>>,
    ) {
        if let Some(src) = mirror
            && let Some(span) = src.span(self.catalog, member)
        {
            if self.visible(&src.location) {
                page.insert(rank, self.path(&src.location), Some(span));
            }
        } else if self.visible(class) {
            page.insert(rank.binary(), self.path(class), None);
        }
    }

    fn map(&mut self, hit: Candidate, page: &mut SymbolPage) -> Result<()> {
        let db = self.catalog;
        let bytes = db.archives.content(&hit.location, self.budget)?;
        let (header, members, info) = classfile::view::for_navigation(&bytes)?;
        ensure!(header.name == hit.stem, "Class and archive entry disagree");
        let jvm = header.name.rsplit('/').next().unwrap_or(header.name);
        let nested = info.enclosing.is_some();
        let local = nested
            && jvm
                .rsplit_once('$')
                .is_some_and(|(_, s)| s.starts_with(|c: char| c.is_ascii_digit()));
        let mut target = hit.location.clone();
        if nested && let Some((outer, _)) = target.entry.split_once('$') {
            target.entry = format!("{outer}.class");
        }
        // The provider removes overrides before navigation. Most matches
        // of a common virtual method never need to open a source file.
        let mirror = || {
            if local {
                Ok(None)
            } else {
                Mirror::lookup(
                    self.project,
                    db,
                    header.source_class().as_deref(),
                    Some(header.version),
                    &header.name.replace(['/', '$'], "."),
                    self.budget,
                )
            }
        };
        if let Some(name) = hit.member {
            let hierarchy = Hierarchy {
                header: &header,
                members: &members,
                info: &info,
                location: &hit.location,
            };
            let mut visible = Vec::new();
            for item in members
                .iter()
                .filter(|s| s.name == name && s.flags & 0x1000 == 0)
            {
                if hierarchy.inherited(db, item, &mut self.parents, self.query, self.budget)? {
                    continue;
                }
                visible.push(item);
            }
            if !visible.is_empty() {
                let source = mirror()?;
                for item in visible {
                    self.emit(page, hit.rank.clone(), &target, source.as_ref(), Some(item));
                }
            }
        } else {
            let fqn = if nested {
                header.name.replace(['/', '$'], ".")
            } else {
                header.name.replace('/', ".")
            };
            let (name, qualified) = if local {
                let Some((_, name)) = info.local else {
                    return Ok(());
                };
                (name, name)
            } else if nested {
                (fqn.rsplit('.').next().unwrap_or(&fqn), fqn.as_str())
            } else {
                (jvm, fqn.as_str())
            };
            if let Some(rank) = self.query.type_match(
                name,
                qualified,
                nested.then_some(jvm),
                header.flags & 0x2000 != 0,
            ) {
                self.emit(page, rank, &target, mirror()?.as_ref(), None);
            }
        }
        Ok(())
    }

    // A source-only dependency has no binary declaration to verify.
    // Entries paired with a class file are handled exclusively by map().
    fn standalone(&self, page: &mut SymbolPage, name: &str) -> Result<()> {
        let Some(loc) = self
            .catalog
            .get(name)
            .filter(|l| !l.binary() && self.visible(l))
        else {
            return Ok(());
        };
        let Some(source) =
            self.catalog
                .archives
                .declaration(self.project, name, loc.clone(), self.budget)?
        else {
            return Ok(());
        };
        let unit = source.unit;
        for (id, s) in unit.symbols.iter().enumerate() {
            if id % 256 == 0 {
                self.budget.check()?;
            }
            let rank = if s.kind.is_type() {
                self.query
                    .type_match(&s.name, &unit.fqn(id), None, s.kind == Kind::Annotation)
            } else if !matches!(s.kind, Kind::Local | Kind::Constructor) {
                self.query
                    .member_name(&s.name)
                    .and_then(|local| self.query.member_match(&s.name, local, unit.fqn(id)))
            } else {
                None
            };
            if let Some(rank) = rank {
                page.insert(rank, self.path(loc), Some(s.declaration));
            }
        }
        Ok(())
    }
}

impl Libraries {
    pub fn search(
        &self,
        project: &Project,
        request: &Search,
        db: &Snapshot,
        budget: &Budget,
    ) -> Result<Value> {
        let query = SymbolSearch::new(request)?;
        let scope = request.scope()?;
        // Jar virtual files cannot be mapped to project NIO paths by
        // the second scope check. Enhanced search also supports entries.
        if request.idea_compat && !scope.unrestricted() {
            return Ok(query.project(&Resolver::new(db), budget)?.finish(None));
        }
        let catalog = self.index(project, budget)?;
        let known = |name: &str| catalog.get(name).is_some();
        let resolver = Resolver::new(db).with_type_catalog(&known);
        let mut page = query.project(&resolver, budget)?;
        let mut failed = catalog.skipped;
        let mut lookup = Lookup {
            project,
            catalog: &catalog,
            query: &query,
            budget,
            scope,
            strict: request.idea_compat,
            parents: Default::default(),
        };
        let window = Window::collect(&catalog, &query, page.capacity(), budget)?;
        let mut partial = window.incomplete;
        for name in &catalog.standalone {
            budget.check()?;
            if budget.remaining().as_millis() < 150 {
                partial = true;
                break;
            }
            if lookup.standalone(&mut page, name).is_err() {
                budget.check()?;
                failed += 1;
            }
        }
        for (i, hit) in window.hits.into_iter().enumerate() {
            budget.check()?;
            if i % 16 == 0 && !page.may_enter(&hit.rank) {
                break;
            }
            if budget.remaining().as_millis() < 150 {
                partial = true;
                break;
            }
            if lookup.map(hit, &mut page).is_err() {
                budget.check()?;
                failed += 1;
            }
        }
        partial |= window.omitted.is_some_and(|rank| page.may_enter(&rank));
        let reason = if partial {
            Some("Library member search was incomplete. Qualify the name or retry as indexes warm up."
                .to_string())
        } else if failed > 0 {
            Some(format!(
                "Could not read {failed} library archives or entries"
            ))
        } else {
            None
        };
        Ok(page.finish(reason.as_deref()))
    }
}
