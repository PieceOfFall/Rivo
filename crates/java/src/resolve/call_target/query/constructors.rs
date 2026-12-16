//! Java represents an explicit constructor by a class in the displayed
//! signature but by a repeated member name during qualified lookup.
use super::{CallQuery, Kind, Resolver, Result, Snapshot, SymbolId};
use rivo_core::Budget;
use rivo_syntax::Lang;

pub(super) enum TypeLookup {
    Ordinary,
    Exact(Vec<SymbolId>),
    Search(Vec<SymbolId>),
}

impl CallQuery<'_> {
    /// Only a full type name can seed a constructor search. Abbreviated
    /// owners and binary spellings remain ordinary name patterns.
    pub(super) fn type_lookup(&self, db: &Snapshot, budget: &Budget) -> Result<TypeLookup> {
        use TypeLookup::{Exact, Ordinary, Search};

        let repeated_owner = self
            .owner()
            .filter(|_| self.short_owner() == Some(self.member()));
        let name = repeated_owner.unwrap_or(self.name());
        let [ty] = db.types_named(name) else {
            return Ok(Ordinary);
        };
        let ty = *ty;
        let unit = db.unit(ty.file);
        let symbol = db.symbol(ty);
        if !matches!(symbol.kind, Kind::Class | Kind::Record | Kind::Enum)
            || !db.has_callable_name(ty)
        {
            return Ok(Ordinary);
        }

        let ctors = db.constructors(ty);
        let implicit = ctors == [ty];
        if unit.lang != Lang::Java {
            return Ok(Exact(db.exact_targets(&self.raw.replace('#', "."), true)?));
        }
        // A bare, unnamed-package class name goes through ordinary
        // member search. Its constructor uses the repeated class name.
        if repeated_owner.is_none() && !implicit && !name.contains('.') {
            return Ok(Ordinary);
        }
        let resolver = Resolver::new(db);
        let mut methods = Vec::new();
        for (n, &id) in db.named(self.member()).iter().enumerate() {
            if n % 256 == 0 {
                budget.check()?;
            }
            if id.file == ty.file
                && db.symbol(id).owner == Some(ty.local)
                && db.symbol(id).kind == Kind::Method
            {
                methods.push(id);
            }
        }

        if repeated_owner.is_none() {
            if implicit && matches!(self.parameters, None | Some("()")) {
                return Ok(Exact(ctors));
            }
            // A Java method may legally have the name of the class. Its
            // short signature is displayed under the class itself.
            if let Some(params) = self.parameters {
                methods.retain(|id| {
                    db.display_signature(*id, true).strip_prefix(self.member()) == Some(params)
                });
            }
            if !methods.is_empty() {
                return Ok(Exact(methods));
            }
            let nested = symbol.owner.is_some()
                || db
                    .path(ty.file)
                    .rsplit('/')
                    .next()
                    .is_some_and(|s| s.contains('$') && s.ends_with(".class"));
            if !implicit && nested && self.parameters.is_some() {
                let matching = ctors
                    .iter()
                    .copied()
                    .filter(|id| self.matches_parameters(&resolver, *id))
                    .collect::<Vec<_>>();
                return Ok(if matching.is_empty() {
                    Search(ctors)
                } else {
                    Exact(matching)
                });
            }
            return Ok(Ordinary);
        }

        let Some(params) = self.parameters else {
            if !implicit || methods.is_empty() {
                methods.insert(0, ctors[0]);
            }
            return Ok(Exact(methods));
        };
        if implicit {
            return Ok(Ordinary);
        }
        // The Java qualified-name provider distinguishes an overload by
        // canonical types. For a sole declaration the displayed name does
        // not repeat the class, so other matching methods still participate.
        if ctors.len() + methods.len() > 1 {
            for id in ctors.iter().chain(&methods) {
                if Self::canonical_parameters(&resolver, *id, params) {
                    return Ok(Exact(vec![*id]));
                }
            }
        }
        Ok(Search(ctors))
    }
}
