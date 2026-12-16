//! An archive member index contains declarations, not inherited names.
//! Reconnect an override through classes which declare no matching member.
//! Restrict this work to non-static methods with a competing declaration.
use super::{Budget, CallPattern, Candidates, Catalog, Project, Result, Snapshot};
use crate::documentation::qualify;
use rivo_syntax::{Kind, Symbol};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

fn virtual_method(method: &Symbol) -> bool {
    method.kind == Kind::Method && !method.has_flag("private") && !method.has_flag("static")
}

type Owner = (usize, u32);

impl Candidates {
    fn competing_owners(
        &self,
        db: &Snapshot,
        pattern: &CallPattern<'_>,
        budget: &Budget,
    ) -> Result<BTreeSet<Owner>> {
        let mut groups = BTreeMap::<&str, Vec<(Owner, usize)>>::new();
        for (i, src) in self.files.iter().enumerate() {
            for (local, method) in src.unit.symbols.iter().enumerate() {
                if local % 256 == 0 {
                    budget.check()?;
                }
                if virtual_method(method)
                    && let Some(owner) = method.owner
                    && pattern.rank_member(&method.name).is_some()
                {
                    groups
                        .entry(&method.name)
                        .or_default()
                        .push(((db.files.len() + i, owner), method.params.len()));
                }
            }
        }
        let mut result = BTreeSet::new();
        for (name, mut owners) in groups {
            for (i, &id) in db.named(name).iter().enumerate() {
                if i % 256 == 0 {
                    budget.check()?;
                }
                let method = db.symbol(id);
                if virtual_method(method)
                    && let Some(owner) = method.owner
                {
                    owners.push(((id.file as usize, owner), method.params.len()));
                }
            }
            if owners.len() > 1 {
                owners.sort_unstable_by_key(|&(_, arity)| arity);
                for group in owners.chunk_by(|a, b| a.1 == b.1).filter(|g| g.len() > 1) {
                    result.extend(group.iter().map(|&(owner, _)| owner));
                }
            }
        }
        Ok(result)
    }

    // A source attachment may also declare package-private neighbors.
    // Their independent class files otherwise create two definitions for
    // the same type and break the override chain. Only collapse verified
    // SDK pairs. Duplicate types in user libraries must remain ambiguous.
    fn prefer_sdk_sources(&mut self, catalog: &Catalog, budget: &Budget) -> Result<()> {
        let mut secondary = HashSet::new();
        for src in &self.files {
            if !src.path.ends_with(".java") {
                continue;
            }
            budget.check()?;
            let mut primary_sdk = false;
            let mut siblings = Vec::new();
            for (n, s) in src.unit.symbols.iter().enumerate() {
                if s.owner.is_some() || !s.kind.is_type() {
                    continue;
                }
                let name = src.unit.fqn(n);
                let Some(loc) = catalog.get(&name) else {
                    continue;
                };
                if !catalog.archives.roots[loc.root].sdk() {
                    continue;
                }
                if loc.binary() {
                    siblings.push(name);
                } else {
                    primary_sdk = true;
                }
            }
            if primary_sdk {
                secondary.extend(siblings);
            }
        }
        if !secondary.is_empty() {
            self.files.retain(|src| {
                !src.path.ends_with(".class") || !secondary.contains(&src.unit.fqn(0))
            });
        }
        Ok(())
    }

    pub(super) fn connect_parents(
        &mut self,
        catalog: &Catalog,
        p: &Project,
        db: &Snapshot,
        pattern: &CallPattern<'_>,
        budget: &Budget,
    ) -> Result<()> {
        let mut pending = self.competing_owners(db, pattern, budget)?;
        let mut visited = BTreeSet::new();
        let mut known = HashMap::new();
        let mut indexed = 0;
        let base = db.files.len();
        while let Some((file, local)) = pending.pop_first() {
            budget.check()?;
            if !visited.insert((file, local)) {
                continue;
            }
            let src = if file < base {
                &db.files[file]
            } else {
                &self.files[file - base]
            };
            let parents = src.unit.symbols[local as usize]
                .parents
                .iter()
                .flat_map(|s| qualify(catalog, &src.unit, s))
                .filter(|name| name != "java.lang.Object" && db.types_named(name).is_empty())
                .collect::<BTreeSet<_>>();
            for name in parents {
                self.add(catalog, p, &name, None, budget)?;
                // Several nested classes can share the same attachment.
                for (i, src) in self.files.iter().enumerate().skip(indexed) {
                    budget.check()?;
                    for (id, symbol) in src.unit.symbols.iter().enumerate() {
                        if symbol.kind.is_type() && !symbol.parents.is_empty() {
                            known.insert(src.unit.fqn(id), (base + i, id as u32));
                        }
                    }
                }
                indexed = self.files.len();
                if let Some(&owner) = known.get(&name) {
                    pending.insert(owner);
                }
            }
        }
        self.prefer_sdk_sources(catalog, budget)
    }
}
