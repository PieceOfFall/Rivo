//! Each method search visits its own direct and overriding references.
//! Share the walk of the name index, but keep the contributions of the
//! selected method and *each* deepest super declaration independent.
use super::{Resolver, SymbolId};
use crate::RefId;
use crate::resolve::types::{Identity, Ty};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java_se::generics::Variance;
use rivo_syntax::{Expr, UseKind};
use std::collections::{BTreeMap, HashMap};

struct Search {
    target: SymbolId,
    owner: SymbolId,
    ancestors: HashMap<SymbolId, Ty>,
    roots: Vec<SymbolId>,
}

#[derive(Clone, Copy)]
struct Matches {
    selected: bool,
    parents: usize,
}

impl Search {
    fn new(
        resolver: &Resolver<'_>,
        target: SymbolId,
        owner: SymbolId,
        budget: &Budget,
    ) -> Result<Self> {
        let db = resolver.db;
        let mut ancestors = HashMap::new();
        let mut methods = Vec::new();
        let name = &db.symbol(target).name;
        // createType(originalClass) supplies a raw substitutor. A
        // non-generic subclass can still fix an ancestor's arguments.
        let mut original = resolver.declaration_type(owner);
        original.args.clear();
        for (class, view, _) in resolver.lineage(&original) {
            budget.check()?;
            ancestors.insert(class, view);
            if class == owner {
                continue;
            }
            for (i, symbol) in db.unit(class.file).symbols.iter().enumerate() {
                if symbol.owner == Some(class.local) && &symbol.name == name {
                    let id = SymbolId {
                        file: class.file,
                        local: i as u32,
                    };
                    if resolver.overrides(target, id) {
                        methods.push(id);
                    }
                }
            }
        }
        let mut roots = Vec::new();
        for &method in &methods {
            budget.check()?;
            if !methods
                .iter()
                .any(|&base| base != method && resolver.overrides(method, base))
            {
                roots.push(method);
            }
        }
        Ok(Self {
            target,
            owner,
            ancestors,
            roots,
        })
    }

    fn matches(&self, resolver: &Resolver<'_>, resolved: SymbolId) -> Matches {
        let selected = resolved == self.target || resolver.overrides(resolved, self.target);
        let parents = self
            .roots
            .iter()
            .filter(|&&base| resolved == base || resolver.overrides(resolved, base))
            .count();
        Matches { selected, parents }
    }

    fn accepts_original(&self, qualifier: SymbolId, receiver: &Ty) -> bool {
        let Some(view) = self.ancestors.get(&qualifier) else {
            return false;
        };
        // A read of C<?> has type C<capture of ?>. It cannot receive
        // C<String>. An unchecked conversion from or to raw C is allowed.
        receiver.args.is_empty() || view.args.is_empty() || receiver.args == view.args
    }

    fn count(
        &self,
        resolver: &mut Resolver<'_>,
        site: RefId,
        resolved: SymbolId,
        hits: Matches,
    ) -> usize {
        if !hits.selected && hits.parents == 0 {
            return 0;
        }
        let db = resolver.db;
        let reference = db.reference(site);
        let bare =
            reference.receiver == Expr::Unqualified || reference.kind == UseKind::MethodLookup;
        let receiver = if bare {
            None
        } else {
            Some(resolver.expr_ty_at(
                site.file,
                reference.owner(),
                &reference.receiver,
                reference.at.start,
            ))
        };
        // For array, wildcard and other non-class types the reference
        // search falls back to the containing class of the resolved method.
        let variable = receiver.as_ref().is_some_and(|ty| {
            ty.dims == 0
                && ty.variance == Variance::Exact
                && matches!(ty.identity, Identity::Variable(_))
        });
        let qualifier = receiver.as_ref().and_then(|ty| {
            (ty.dims == 0 && ty.variance == Variance::Exact && ty.identity != Identity::Capture)
                .then(|| resolver.class(ty))
                .flatten()
        });
        if reference.receiver.is_super()
            && qualifier
                .is_none_or(|class| class != self.owner && self.ancestors.contains_key(&class))
        {
            return 0;
        }
        let related = qualifier.or_else(|| db.owner_type(resolved));
        if let Some(class) = related
            && !self.ancestors.contains_key(&class)
            && !resolver
                .lineage(&resolver.declaration_type(class))
                .iter()
                .any(|(id, _, _)| *id == self.owner)
        {
            return 0;
        }
        // A type parameter is a class type in PSI. Its bounds allow a
        // member lookup but the original class is not assignable to T.
        let secondary = hits.parents > 0
            && (resolved == self.target
                || self.roots.contains(&resolved)
                || (!variable
                    && qualifier
                        .zip(receiver.as_ref())
                        .is_none_or(|(id, ty)| self.accepts_original(id, ty))));
        usize::from(hits.selected) + if secondary { hits.parents } else { 0 }
    }
}

impl Resolver<'_> {
    pub(super) fn virtual_callers(
        &mut self,
        target: SymbolId,
        owner: SymbolId,
        budget: &Budget,
    ) -> Result<Vec<(SymbolId, usize)>> {
        let search = Search::new(self, target, owner, budget)?;
        let db = self.db;
        let name = &db.symbol(target).name;
        let shared = self.common_bindings(name, budget)?;
        let mut matches = HashMap::new();
        let mut counts = BTreeMap::new();
        for (n, &site) in db.references_named(name).iter().enumerate() {
            if n % 128 == 0 {
                budget.check()?;
            }
            let def = match db.reference(site).kind {
                UseKind::Call | UseKind::MethodRef => match &shared {
                    Some(rows) => rows[n].definition,
                    None => self.definition(site),
                },
                UseKind::MethodLookup => self.lookup_method(site, true).def,
                _ => continue,
            };
            let Some(def) = def.filter(|d| d.parameter.is_none()) else {
                continue;
            };
            let resolved = def.symbol;
            let hits = *matches
                .entry(resolved)
                .or_insert_with(|| search.matches(self, resolved));
            let count = search.count(self, site, resolved, hits);
            if count > 0
                && let Some(caller) = db.call_site_owner(site, true)
            {
                *counts.entry(caller).or_default() += count;
            }
        }
        self.implicit_callback_sites(target, &mut counts, budget)?;
        Ok(counts.into_iter().collect())
    }
}
