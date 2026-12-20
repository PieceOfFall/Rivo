//! Bind SDK source references against the selected runtime. Read actual
//! receiver types and field owners, not every class imported by a caller.
use super::super::{Session, graph::Method};
use crate::{
    archive::Location,
    declarations::{MAX_BYTES, MAX_CLASSES, MAX_SYMBOLS, View},
    documentation::qualify,
};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot, Source};
use rivo_syntax::{Expr, UseKind};
use std::collections::{BTreeSet, HashSet};

struct Declarations<'a> {
    session: &'a Session,
    project: &'a Project,
    budget: &'a Budget,
    owners: HashSet<u32>,
    entries: HashSet<&'a Location>,
    bytes: u64,
    symbols: usize,
}

/// Load declarations only for the inputs of unresolved qualifier
/// expressions. A source file already in the snapshot must not also
/// appear as a declaration overlay.
pub(super) fn qualifier_inputs(
    session: &Session,
    project: &Project,
    location: &Location,
    mut db: Snapshot,
    sites: &[RefId],
    budget: &Budget,
) -> Result<Snapshot> {
    let mut scope = Declarations {
        session,
        project,
        budget,
        owners: HashSet::new(),
        entries: HashSet::from([location]),
        bytes: 0,
        symbols: 0,
    };
    for _ in 0..3 {
        let pending = scope.receivers(&db, sites, None)?;
        let extra = scope.expand(pending, false)?;
        if extra.is_empty() {
            break;
        }
        db = db.with_declarations_at(extra, session.catalog.sdk_release, budget)?;
    }
    Ok(db)
}

pub(super) fn resolve(
    session: &Session,
    mut db: Snapshot,
    method: Method,
    receivers: &[u32],
    project: &Project,
    budget: &Budget,
) -> Result<Snapshot> {
    let mut scope = Declarations {
        session,
        project,
        budget,
        owners: HashSet::new(),
        entries: HashSet::new(),
        bytes: 0,
        symbols: 0,
    };
    let graph = &session.data.graph;
    let mut types = graph.subtypes(method, budget)?;
    types.extend(receivers);
    let mut pending = vec![method.owner];
    for pass in 0..=3 {
        let extra = scope.expand(pending, pass == 0)?;
        if extra.is_empty() {
            break;
        }
        db = db.with_declarations_at(extra, session.catalog.sdk_release, budget)?;
        if pass == 3 || scope.entries.len() == MAX_CLASSES {
            break;
        }
        pending = scope.receivers(
            &db,
            db.references_named(graph.text(method.name)),
            Some(&types),
        )?;
        if pending.is_empty() {
            break;
        }
    }
    Ok(db)
}

impl Declarations<'_> {
    fn expand(&mut self, mut pending: Vec<u32>, required: bool) -> Result<Vec<Source>> {
        let mut extra = Vec::new();
        let graph = &self.session.data.graph;
        while let Some(owner) = pending.pop() {
            self.budget.check()?;
            if !self.owners.insert(owner) {
                continue;
            }
            let Some(class) = graph.class(owner) else {
                continue;
            };
            // tools.jar provides searchable bodies on JDK 8, but its
            // classes do not join the runtime classpath of another file.
            if !required
                && self.session.data.roots[class.root as usize].kind == crate::roots::Kind::Standard
            {
                continue;
            }
            pending.extend(class.parents.iter().copied());
            let name = graph.text(owner).replace(['/', '$'], ".");
            let catalog = &self.session.catalog;
            let Some(loc) = self.session.source(owner).or_else(|| catalog.get(&name)) else {
                continue;
            };
            if !catalog.archives.roots[loc.root].sdk() || self.entries.contains(loc) {
                continue;
            }
            if self.entries.len() == MAX_CLASSES {
                ensure!(!required, "Too many SDK source dependencies");
                break;
            }
            let Some(source) = catalog.archives.declaration_in(
                self.project,
                &name,
                loc.clone(),
                View::CallTarget,
                self.budget,
            )?
            else {
                continue;
            };
            if self.bytes + source.bytes > MAX_BYTES
                || self.symbols + source.unit.symbols.len() > MAX_SYMBOLS
            {
                ensure!(!required, "SDK declarations exceed limits");
                break;
            }
            self.bytes += source.bytes;
            self.symbols += source.unit.symbols.len();
            self.entries.insert(loc);
            extra.push(source);
        }
        Ok(extra)
    }

    fn receivers(
        &self,
        db: &Snapshot,
        sites: &[RefId],
        types: Option<&HashSet<u32>>,
    ) -> Result<Vec<u32>> {
        let catalog = &self.session.catalog;
        let graph = &self.session.data.graph;
        let known =
            |name: &str| graph.owner_id(name.to_owned()).is_some() || catalog.get(name).is_some();
        let mut resolver = Resolver::new(db).with_type_catalog(&known);
        let mut pending = BTreeSet::new();
        for &id in sites.iter().take(8192) {
            self.budget.check()?;
            if !matches!(db.reference(id).kind, UseKind::Call | UseKind::MethodRef) {
                continue;
            }
            // A bare invocation may be inherited. Bring in the current
            // class's ancestors before checking the target's override chain.
            let mut at = id;
            for _ in 0..5 {
                let filter = if at == id { types } else { None };
                if db.reference(at).receiver == Expr::Unqualified
                    && let Some(class) = db.unit(at.file).enclosing_type(db.reference(at).owner())
                {
                    let owner = rivo_java::SymbolId {
                        file: at.file,
                        local: class as u32,
                    };
                    if let Some(ty) = self.session.data.graph.owner_id(db.fqn(owner))
                        && filter.is_none_or(|types| types.contains(&ty))
                    {
                        pending.insert(ty);
                    }
                }
                if let Some(ty) = resolver.receiver_type(at) {
                    if at != id || types.is_some() {
                        self.collect(db, at.file, &ty, filter, &mut pending);
                    }
                    break;
                }
                let (Expr::Ref(start) | Expr::ArrayItem(start, _)) = db.reference(at).receiver
                else {
                    break;
                };
                let Some(input) = db.reference_at(at.file, start) else {
                    break;
                };
                // System.out.println needs System's field declaration
                // before the PrintStream receiver can be resolved.
                if resolver.definition(input).is_none()
                    && let Some(prefix) = db.dotted_value(input)
                {
                    self.collect(db, at.file, &prefix, filter, &mut pending);
                }
                at = input;
            }
            if pending.len() >= MAX_CLASSES {
                break;
            }
        }
        Ok(pending.into_iter().collect())
    }

    fn collect(
        &self,
        db: &Snapshot,
        file: u32,
        name: &str,
        types: Option<&HashSet<u32>>,
        pending: &mut BTreeSet<u32>,
    ) {
        // An expression can already have the canonical name of a nested
        // class. src.zip indexes its source file under the top-level owner
        // only. Resolve the full name against the runtime before looking
        // for additional, unqualified declarations in the source catalog.
        let raw = name.split(['<', '[', '?']).next().unwrap_or(name).trim();
        let graph = &self.session.data.graph;
        if let Some(owner) = graph.owner_id(raw.to_owned()) {
            if !self.owners.contains(&owner) && types.is_none_or(|types| types.contains(&owner)) {
                pending.insert(owner);
            }
            return;
        }
        for name in qualify(&self.session.catalog, db.unit(file), name) {
            if let Some(owner) = self.session.data.graph.owner_id(name)
                && !self.owners.contains(&owner)
                && types.is_none_or(|types| types.contains(&owner))
            {
                pending.insert(owner);
            }
        }
    }
}
