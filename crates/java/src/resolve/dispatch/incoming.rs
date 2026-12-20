//! Each method search visits its own direct and overriding references.
//! Share the walk of the name index, but keep the contributions of the
//! selected method and *each* deepest super declaration independent.
use super::{CallProvider, Resolver, SymbolId};
use crate::RefId;
use crate::resolve::types::{Bindings, Identity, Ty};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java_se::generics::Variance;
use rivo_syntax::{Expr, Kind, UseKind};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The qualifier before reading its upper bound. Library source and
/// project references need the same distinction even when the bytecode
/// method reference uses the erasure of a type parameter.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum CallQualifier {
    Implicit,
    Super,
    NonClass,
    Variable,
    Class(String, Vec<String>),
    Unknown,
}

impl Resolver<'_> {
    // PsiClass.findMethodBySignature uses the first matching declaration
    // in the member cache's preorder, before overload conflict resolution.
    fn first_signature(&self, qualifier: SymbolId, root: SymbolId) -> Option<SymbolId> {
        let db = self.db;
        let target = db.symbol(root);
        let pattern = self.signature(root, &Bindings::new());
        let mut pending = vec![(qualifier, self.declaration_type(qualifier))];
        let mut visited = HashSet::new();
        while let Some((class, ty)) = pending.pop() {
            if !visited.insert(class) {
                continue;
            }
            if visited.len() > 64 {
                break;
            }
            let args = self.signature_bindings(class, &ty);
            for (local, symbol) in db.unit(class.file).symbols.iter().enumerate() {
                if symbol.owner == Some(class.local)
                    && symbol.kind == Kind::Method
                    && symbol.name == target.name
                    && symbol.params.len() == target.params.len()
                {
                    let id = SymbolId {
                        file: class.file,
                        local: local as u32,
                    };
                    if self.signature(id, &args).same_as(&pattern) {
                        return Some(id);
                    }
                }
            }
            let parents = self.signature_parents(class, &ty);
            let object_first = db.symbol(class).kind == Kind::Interface
                || parents.first().is_none_or(|first| {
                    self.class(first)
                        .is_some_and(|id| db.symbol(id).kind == Kind::Interface)
                });
            for parent in parents.into_iter().rev() {
                if let Some(id) = self.class(&parent) {
                    pending.push((id, parent));
                }
            }
            if object_first
                && let [object] = db.types_named("java.lang.Object")
                && !visited.contains(object)
            {
                pending.push((*object, Ty::named("Object")));
            }
        }
        None
    }

    fn raw_lineage(&self, owner: SymbolId) -> Vec<(SymbolId, Ty, u32)> {
        let mut original = self.declaration_type(owner);
        original.args.clear();
        self.signature_lineage(&original)
    }

    /// Preserve concrete type arguments fixed in a parent declaration.
    pub fn call_ancestors(&self, owner: SymbolId) -> Vec<(SymbolId, Vec<String>)> {
        self.raw_lineage(owner)
            .into_iter()
            .map(|(class, ty, _)| (class, ty.args.iter().map(Ty::display).collect()))
            .collect()
    }

    // A type element on the left of :: selects the method, but is not
    // an expression whose run-time type constrains the incoming search.
    pub(in crate::resolve) fn without_qualifier_expression(&mut self, site: RefId) -> bool {
        let r = self.db.reference(site);
        r.receiver == Expr::Unqualified
            || r.kind == UseKind::MethodLookup
            || (r.kind == UseKind::MethodRef && self.type_qualifier(site))
    }

    pub fn call_qualifier(&mut self, site: RefId) -> Option<(SymbolId, CallQualifier)> {
        let caller = self.db.call_site_owner(site, true)?;
        let r = self.db.reference(site);
        let qualifier = if self.without_qualifier_expression(site) {
            CallQualifier::Implicit
        } else if r.receiver.is_super() {
            CallQualifier::Super
        } else {
            let ty = self.expr_ty_at(site.file, r.owner(), &r.receiver, r.at.start);
            if ty.unknown() {
                CallQualifier::Unknown
            } else if ty.dims != 0
                || ty.variance != Variance::Exact
                || matches!(ty.identity, Identity::Capture | Identity::Intersection)
            {
                CallQualifier::NonClass
            } else if matches!(ty.identity, Identity::Variable(_)) {
                CallQualifier::Variable
            } else {
                CallQualifier::Class(ty.name, ty.args.iter().map(Ty::display).collect())
            }
        };
        Some((caller, qualifier))
    }
}

pub(in crate::resolve) struct Search {
    target: SymbolId,
    owner: SymbolId,
    ancestors: HashMap<SymbolId, Ty>,
    roots: Vec<SymbolId>,
    signatures: HashMap<(SymbolId, SymbolId), Option<SymbolId>>,
}

struct Matches {
    selected: bool,
    parents: Vec<SymbolId>,
}

impl Search {
    pub(in crate::resolve) fn reference_count(
        &mut self,
        resolver: &mut Resolver<'_>,
        site: RefId,
        resolved: SymbolId,
    ) -> usize {
        let hits = self.matches(resolver, resolved);
        self.count(resolver, site, resolved, &hits)
    }

    pub(in crate::resolve) fn new(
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
        for (class, view, _) in resolver.raw_lineage(owner) {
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
        // Traverse the selected class's own supers. The direct search,
        // qualifier checks and override checks use equivalent source IDs.
        let mut target = target;
        let mut owner = owner;
        if let Some(source) = resolver.source_equivalent(target, budget)?
            && let Some(class) = db.owner_type(source)
        {
            if let Some(view) = ancestors.get(&owner).cloned() {
                ancestors.insert(class, view);
            }
            target = source;
            owner = class;
        }
        Ok(Self {
            target,
            owner,
            ancestors,
            roots,
            signatures: HashMap::new(),
        })
    }

    fn matches(&self, resolver: &Resolver<'_>, resolved: SymbolId) -> Matches {
        let selected = resolved == self.target || resolver.overrides(resolved, self.target);
        let parents = self
            .roots
            .iter()
            .filter(|&&base| resolved == base || resolver.overrides(resolved, base))
            .copied()
            .collect();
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
        &mut self,
        resolver: &mut Resolver<'_>,
        site: RefId,
        resolved: SymbolId,
        hits: &Matches,
    ) -> usize {
        if !hits.selected && hits.parents.is_empty() {
            return 0;
        }
        let db = resolver.db;
        let reference = db.reference(site);
        let bare = resolver.without_qualifier_expression(site);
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
        let mut count = usize::from(hits.selected);
        if variable {
            if resolved == self.target || self.roots.contains(&resolved) {
                count += hits.parents.len();
            }
        } else if let Some((class, ty)) = qualifier.zip(receiver.as_ref())
            && !self.accepts_original(class, ty)
        {
            for &root in &hits.parents {
                let callee = *self
                    .signatures
                    .entry((class, root))
                    .or_insert_with(|| resolver.first_signature(class, root));
                if callee.is_none_or(|id| id == self.target || self.roots.contains(&id)) {
                    count += 1;
                }
            }
        } else {
            count += hits.parents.len();
        }
        count
    }
}

impl Resolver<'_> {
    pub(super) fn virtual_callers(
        &mut self,
        target: SymbolId,
        owner: SymbolId,
        provider: &mut dyn CallProvider,
        budget: &Budget,
    ) -> Result<Vec<(SymbolId, usize)>> {
        let mut search = Search::new(self, target, owner, budget)?;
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
                    Some(rows) => rows[n]
                        .definition
                        .or_else(|| rows[n].recovered.map(Into::into)),
                    None => self.resolve(site).navigation(),
                },
                UseKind::MethodLookup => self.lookup_method(site, true).def,
                _ => continue,
            };
            let Some(def) = def.filter(|d| d.parameter.is_none()) else {
                continue;
            };
            let resolved = def.symbol;
            let hits = matches
                .entry(resolved)
                .or_insert_with(|| search.matches(self, resolved));
            let count = search.count(self, site, resolved, hits);
            // The selected method and each deepest super are searched
            // independently. A caller need only see the declaration its
            // expression resolves to, which can be in a different archive.
            if count > 0
                && let Some(caller) = db.call_site_owner(site, true)
                && provider.visible(db, resolved, caller)?
            {
                *counts.entry(caller).or_default() += count;
            }
        }
        self.implicit_callback_sites(target, &mut counts, budget)?;
        Ok(counts.into_iter().collect())
    }
}
