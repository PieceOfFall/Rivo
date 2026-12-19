//! Reconstruct the declaration path of the selected method. A library
//! source file contributes only its own lexical declarations. Other
//! classes, including its own bases, are resolved against class files.
use super::{Catalog, MAX_BYTES, MAX_SYMBOLS, Signatures};
use crate::declarations::{MAX_CLASSES, View};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot, Source, SymbolId};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

pub(super) struct Declarations<'a> {
    db: &'a Snapshot,
    root: SymbolId,
    owner: String,
    files: Vec<Source>,
}

impl<'a> Declarations<'a> {
    pub fn new(db: &'a Snapshot, root: SymbolId, budget: &Budget) -> Result<Self> {
        let owner = db.owner_type(root).unwrap_or(root);
        let mut pending = vec![owner];
        let resolver = Resolver::new(db);
        // Include implicit method ancestors (also on interfaces), then
        // follow explicit edges even past the signature traversal bound.
        pending.extend(resolver.call_ancestors(owner).into_iter().map(|(id, _)| id));
        let mut seen = HashSet::new();
        let mut added = HashSet::new();
        let mut files = Vec::new();
        let (mut bytes, mut symbols) = (0, 0);
        while let Some(id) = pending.pop() {
            budget.check()?;
            if !seen.insert(id) {
                continue;
            }
            ensure!(seen.len() <= MAX_CLASSES, "Too many dependency parents");
            pending.extend(
                resolver
                    .direct_super_types(id)
                    .into_iter()
                    .filter_map(|(_, id)| id),
            );
            if !added.insert(id.file) {
                continue;
            }
            let mut file = db.files[id.file as usize].clone();
            bytes += file.bytes;
            symbols += file.unit.symbols.len();
            ensure!(
                bytes <= MAX_BYTES && symbols <= MAX_SYMBOLS,
                "Dependency hierarchy exceeds limits"
            );
            if !file.unit.refs.is_empty() {
                Arc::make_mut(&mut file.unit).discard_references();
            }
            files.push(file);
        }
        Ok(Self {
            db,
            root,
            owner: db.fqn(owner),
            files,
        })
    }

    fn local_target(
        &self,
        catalog: &Catalog,
        view: &Snapshot,
        owner: SymbolId,
    ) -> Option<SymbolId> {
        let binary = self.db.unit(self.root.file);
        let method = binary.binary_method(self.root.local)?;
        let target = self.db.symbol(self.root);
        let signatures = Signatures::new(catalog, view.unit(0)).with_version(binary.binary_version);
        view.named(&target.name).iter().copied().find(|&id| {
            let sym = view.symbol(id);
            sym.kind == target.kind
                && sym.owner == Some(owner.local)
                && signatures.matches(sym, &method.descriptor)
        })
    }

    pub fn bind(
        &self,
        catalog: &Catalog,
        project: &Project,
        doc: Source,
        budget: &Budget,
    ) -> Result<Option<(Snapshot, SymbolId)>> {
        let mut view = Snapshot::for_navigation(vec![doc], budget)?;
        let local = match view.types_named(&self.owner) {
            [] => None,
            [owner] => {
                let Some(id) = self.local_target(catalog, &view, *owner) else {
                    return Ok(None);
                };
                Some(id)
            }
            _ => return Ok(None),
        };
        let declarations = self
            .files
            .iter()
            .filter(|source| {
                !source.path.ends_with(".class") || view.types_named(&source.unit.fqn(0)).is_empty()
            })
            .cloned()
            .collect();
        view = view.with_declarations_at(declarations, catalog.sdk_release, budget)?;
        let id = match local {
            Some(id) => id,
            None => SymbolId {
                file: view.file(self.db.path(self.root.file))?,
                local: self.root.local,
            },
        };
        let name = &self.db.symbol(self.root).name;
        Ok(Some((expand(catalog, project, view, name, budget)?, id)))
    }
}

/// A source attachment can name an intermediate or derived type which
/// the project never imports. Bind those qualifiers and superclasses first.
fn expand(
    catalog: &Catalog,
    project: &Project,
    mut view: Snapshot,
    name: &str,
    budget: &Budget,
) -> Result<Snapshot> {
    let mut seen = HashSet::new();
    let mut from = 0usize;
    let known = |ty: &str| catalog.get(ty).is_some();
    let (mut bytes, mut symbols) = (0, 0);
    for _ in 0..MAX_CLASSES {
        let mut pending = BTreeSet::new();
        let mut resolver = Resolver::new(&view).with_type_catalog(&known);
        for file in from..view.files.len() {
            budget.check()?;
            for (local, s) in view.unit(file as u32).symbols.iter().enumerate() {
                if !s.kind.is_type() || s.parents.is_empty() {
                    continue;
                }
                let id = SymbolId {
                    file: file as u32,
                    local: local as u32,
                };
                for (ty, known) in resolver.direct_super_types(id) {
                    if known.is_none() {
                        pending.insert(ty);
                    }
                }
            }
        }
        for &site in view.references_named(name) {
            budget.check()?;
            if let Some(ty) = resolver.receiver_type(site) {
                pending.insert(ty.split(['<', '[']).next().unwrap_or(&ty).to_owned());
            }
        }
        let mut extra = Vec::new();
        for ty in pending {
            if !view.types_named(&ty).is_empty() || !seen.insert(ty.clone()) {
                continue;
            }
            let Some(loc) = catalog
                .get(&ty)
                .filter(|loc| !catalog.archives.roots[loc.root].sdk())
                .and_then(|loc| catalog.indexed_binary(&ty, loc))
            else {
                continue;
            };
            let Some(decl) =
                catalog
                    .archives
                    .declaration_in(project, &ty, loc, View::CallBinding, budget)?
            else {
                continue;
            };
            bytes += decl.bytes;
            symbols += decl.unit.symbols.len();
            ensure!(
                bytes <= MAX_BYTES
                    && symbols <= MAX_SYMBOLS
                    && view.files.len() + extra.len() <= MAX_CLASSES,
                "Dependency receiver lookup exceeds limits"
            );
            extra.push(decl);
        }
        if extra.is_empty() {
            break;
        }
        from = view.files.len();
        view = view.with_declarations_at(extra, catalog.sdk_release, budget)?;
    }
    Ok(view)
}
