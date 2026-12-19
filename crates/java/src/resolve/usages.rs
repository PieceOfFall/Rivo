use super::{Bindings, Definition, Resolver};
use crate::{RefId, SymbolId};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_syntax::{Kind, UseKind};
use std::collections::BTreeMap;

/// The exact matches are separate from references for which type inference
/// cannot choose among multiple declarations. The latter must not be edited.
#[derive(Default)]
pub struct Usages {
    pub references: Vec<RefId>,
    pub ambiguous: Vec<RefId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Incoming,
    Outgoing,
}

impl Resolver<'_> {
    pub fn usages(&mut self, def: Definition, budget: &Budget) -> Result<Usages> {
        let db = self.db;
        let name = db.definition_name(def);
        let symbol = db.symbol(def.symbol);
        let is_type = def.parameter.is_none() && symbol.kind.is_type();
        let mut names = vec![name.to_owned()];
        if symbol.kind == Kind::Field && def.parameter.is_none() {
            names.extend(db.lombok_members(def.symbol).into_iter().map(|m| m.name));
            names.sort_unstable();
            names.dedup();
        }
        let mut result = Usages::default();
        let local_only = symbol.kind == Kind::Local
            || (def.parameter.is_some() && !is_type && symbol.kind != Kind::Record);
        for input in names {
            let shared = if local_only {
                None
            } else {
                self.common_bindings(&input, budget)?
            };
            for (n, &id) in db.references_named(&input).iter().enumerate() {
                if n % 128 == 0 {
                    budget.check()?;
                }
                if local_only && id.file != def.symbol.file {
                    continue;
                }
                let fresh;
                let (binding, ambiguous) = if let Some(rows) = &shared {
                    (rows[n].definition, rows[n].ambiguous.as_ref())
                } else {
                    fresh = self.resolve(id);
                    (fresh.def, fresh.ambiguous.as_slice())
                };
                let found = binding.is_some_and(|d| {
                    d == def
                        || (is_type
                            && db.symbol(d.symbol).kind == Kind::Constructor
                            && db.owner_type(d.symbol) == Some(def.symbol))
                });
                if found {
                    result.references.push(id);
                } else if ambiguous.contains(&def.symbol) {
                    result.ambiguous.push(id);
                }
            }
        }
        result.references.sort_unstable();
        Ok(result)
    }

    /// Checks override compatibility after projecting inherited type variables
    /// along the actual class path (e.g. Comparable<String>).
    pub fn overrides(&self, implementation: SymbolId, declaration: SymbolId) -> bool {
        !self.db.symbol(implementation).has_flag("static")
            && self.matches_super_method(implementation, declaration)
    }

    // A hierarchical signature can also represent a hidden static method.
    // Ordinary usages and navigation only include true overrides.
    fn matches_super_method(&self, implementation: SymbolId, declaration: SymbolId) -> bool {
        let db = self.db;
        let a = db.symbol(implementation);
        let b = db.symbol(declaration);
        if a.name != b.name
            || a.kind != Kind::Method
            || b.kind != Kind::Method
            || a.params.len() != b.params.len()
            || a.has_flag("private")
            || b.has_flag("private")
            || a.has_flag("static") != b.has_flag("static")
            || b.has_flag("final")
        {
            return false;
        }
        let (Some(sub), Some(base)) = (db.owner_type(implementation), db.owner_type(declaration))
        else {
            return false;
        };
        if sub == base || (b.has_flag("static") && db.symbol(base).kind == Kind::Interface) {
            return false;
        }
        if db.symbol(base).kind != Kind::Interface
            && !b.has_flag("public")
            && !b.has_flag("protected")
            && db.unit(implementation.file).package != db.unit(declaration.file).package
            && db.unit(declaration.file).lang == rivo_syntax::Lang::Java
        {
            return false;
        }
        let child_ty = self.declaration_type(sub);
        let Some((_, parent_ty, _)) = self
            .lineage(&child_ty)
            .into_iter()
            .find(|(id, _, _)| *id == base)
        else {
            return false;
        };
        self.matching_parameters(
            implementation,
            &Bindings::new(),
            declaration,
            &self.class_params(base, &parent_ty),
        )
    }

    pub(super) fn matching_parameters(
        &self,
        implementation: SymbolId,
        actual_params: &Bindings,
        declaration: SymbolId,
        base_params: &Bindings,
    ) -> bool {
        let a = self.db.symbol(implementation);
        let b = self.db.symbol(declaration);
        a.params.len() == b.params.len()
            && a.params.iter().zip(&b.params).all(|(left, right)| {
                let actual = self.ty(implementation.file, a.owner, &left.ty, actual_params);
                let expected = self.ty(declaration.file, b.owner, &right.ty, base_params);
                (actual.name == expected.name && actual.dims == expected.dims)
                    || (a
                        .type_params
                        .iter()
                        .position(|v| *v == actual.name)
                        .is_some_and(|i| b.type_params.get(i) == Some(&expected.name))
                        && actual.dims == expected.dims)
            })
    }

    /// Walk the declaring type's ancestry instead of comparing every
    /// project method named get, run, etc. to every other candidate.
    pub(crate) fn has_matching_override_base(
        &self,
        method: SymbolId,
        matches: impl FnMut(SymbolId) -> bool,
    ) -> bool {
        !self.db.symbol(method).has_flag("static") && self.has_matching_super_base(method, matches)
    }

    pub(super) fn has_matching_super_base(
        &self,
        method: SymbolId,
        mut matches: impl FnMut(SymbolId) -> bool,
    ) -> bool {
        let symbol = self.db.symbol(method);
        if symbol.kind != Kind::Method || symbol.has_flag("private") {
            return false;
        }
        let Some(owner) = self.db.owner_type(method) else {
            return false;
        };
        if self.db.symbol(owner).parents.is_empty() {
            return false;
        }
        for (base, _, _) in self
            .lineage(&self.declaration_type(owner))
            .into_iter()
            .skip(1)
        {
            for (local, candidate) in self.db.unit(base.file).symbols.iter().enumerate() {
                if candidate.owner != Some(base.local)
                    || candidate.kind != Kind::Method
                    || candidate.name != symbol.name
                {
                    continue;
                }
                let target = SymbolId {
                    file: base.file,
                    local: local as u32,
                };
                if matches(target) && self.matches_super_method(method, target) {
                    return true;
                }
            }
        }
        false
    }

    pub fn implementations(&self, target: SymbolId, budget: &Budget) -> Result<Vec<SymbolId>> {
        let decl = self.db.symbol(target);
        let mut found = vec![];
        if decl.kind.is_type() {
            for (i, candidate) in self.db.symbols().enumerate() {
                if i % 512 == 0 {
                    budget.check()?;
                }
                let sym = self.db.symbol(candidate);
                if candidate == target || !sym.kind.is_type() || sym.parents.is_empty() {
                    continue;
                }
                let t = self.declaration_type(candidate);
                if self.lineage(&t).iter().any(|(base, _, _)| *base == target) {
                    found.push(candidate);
                }
            }
        } else {
            ensure!(
                decl.kind == Kind::Method,
                "Expected a class, interface or method"
            );
            for (i, &candidate) in self.db.named(&decl.name).iter().enumerate() {
                if i % 64 == 0 {
                    budget.check()?;
                }
                if self.overrides(candidate, target) {
                    found.push(candidate);
                }
            }
        }
        Ok(found)
    }

    pub fn calls(
        &mut self,
        target: SymbolId,
        direction: Direction,
        budget: &Budget,
    ) -> Result<BTreeMap<SymbolId, Vec<RefId>>> {
        self.call_sites(target, direction, false, budget)
    }

    pub(super) fn call_sites(
        &mut self,
        target: SymbolId,
        direction: Direction,
        idea_compat: bool,
        budget: &Budget,
    ) -> Result<BTreeMap<SymbolId, Vec<RefId>>> {
        let db = self.db;
        let mut calls = BTreeMap::<SymbolId, Vec<RefId>>::new();
        let kind = db.symbol(target).kind;
        let field = idea_compat
            && direction == Direction::Incoming
            && matches!(kind, Kind::Field | Kind::Constant);
        ensure!(
            kind.callable() || kind.is_type() || field,
            "Expected a callable or type"
        );
        if direction == Direction::Incoming {
            let mut incoming = self.usages(target.into(), budget)?.references;
            if kind == Kind::Method && idea_compat {
                // IDEA's name-only matches must never escape the read-only hierarchy.
                incoming.retain(|&id| db.reference(id).kind != UseKind::MethodLookup);
                for (i, &id) in db
                    .references_named(&db.symbol(target).name)
                    .iter()
                    .enumerate()
                {
                    if i % 256 == 0 {
                        budget.check()?;
                    }
                    if db.reference(id).kind == UseKind::MethodLookup
                        && self
                            .lookup_method(id, true)
                            .def
                            .is_some_and(|d| d.symbol == target)
                    {
                        incoming.push(id);
                    }
                }
            }
            for reference in incoming {
                let r = db.reference(reference);
                let eligible = if field {
                    r.kind == UseKind::Value
                } else {
                    matches!(
                        r.kind,
                        UseKind::Call | UseKind::New | UseKind::MethodRef | UseKind::MethodLookup
                    )
                };
                if !eligible {
                    continue;
                }
                let Some(local) = r.owner() else { continue };
                let owner = SymbolId {
                    file: reference.file,
                    local,
                };
                let kind = db.symbol(owner).kind;
                if kind.callable()
                    || kind.is_type()
                    || (idea_compat && matches!(kind, Kind::Field | Kind::Constant))
                {
                    calls.entry(owner).or_default().push(reference);
                } else if let Some(class) = db.owner_type(owner) {
                    calls.entry(class).or_default().push(reference);
                }
            }
        } else {
            for (n, r) in db.unit(target.file).refs.iter().enumerate() {
                if n % 128 == 0 {
                    budget.check()?;
                }
                if !matches!(r.kind, UseKind::Call | UseKind::New | UseKind::MethodRef) {
                    continue;
                }
                let Some(local) = r.owner() else { continue };
                let owner = SymbolId {
                    file: target.file,
                    local,
                };
                if owner != target {
                    // An implicit constructor runs instance initializers. Methods
                    // on the same class have independent call graphs.
                    let member = db.symbol(owner);
                    let included = if idea_compat {
                        kind.callable() && db.is_callback_in(owner, target)
                    } else {
                        kind.is_type()
                            && db.owner_type(owner) == Some(target)
                            && member.kind == Kind::Field
                            && !member.has_flag("static")
                    };
                    if !included {
                        continue;
                    }
                }
                let reference = RefId {
                    file: target.file,
                    local: n as u32,
                };
                if let Some(Definition {
                    symbol,
                    parameter: None,
                }) = self.definition(reference)
                {
                    let k = db.symbol(symbol).kind;
                    // Annotation attribute assignments (`@Ann(attr = ...)`) are incoming
                    // references to the annotation element, never outgoing method calls.
                    if matches!(r.receiver, rivo_syntax::Expr::Typed(_))
                        && db
                            .owner_type(symbol)
                            .is_some_and(|o| db.symbol(o).kind == Kind::Annotation)
                    {
                        continue;
                    }
                    if idea_compat
                        && r.kind == UseKind::New
                        && k == Kind::Interface
                        && db.unit(target.file).anonymous_at(r.at.start).is_some()
                    {
                        continue;
                    }
                    if k.callable() || k.is_type() {
                        calls.entry(symbol).or_default().push(reference);
                    }
                }
            }
        }
        Ok(calls)
    }
}

impl Resolver<'_> {
    /// Include declarations connected by overriding in either direction.
    /// Overloads remain separate even if their names and arities coincide.
    pub fn method_family(&self, target: SymbolId, budget: &Budget) -> Result<Vec<SymbolId>> {
        if self.db.symbol(target).kind != Kind::Method {
            return Ok(vec![target]);
        }
        let candidates = self.db.named(&self.db.symbol(target).name);
        let mut found = std::collections::BTreeSet::from([target]);
        let mut stack = vec![target];
        while let Some(current) = stack.pop() {
            for (n, &candidate) in candidates.iter().enumerate() {
                if n % 64 == 0 {
                    budget.check()?;
                }
                if !found.contains(&candidate)
                    && (self.overrides(current, candidate) || self.overrides(candidate, current))
                {
                    found.insert(candidate);
                    stack.push(candidate);
                }
            }
        }
        Ok(found.into_iter().collect())
    }
}
