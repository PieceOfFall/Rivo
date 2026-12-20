//! A selected binary is still the root. Only the reference search compares
//! its method to the declaration that Java source calls actually resolve to.
//! See PsiClassImplUtil.isMethodEquivalentTo and compareParamTypes.
use super::{
    Resolver, SymbolId,
    types::{Bindings, Identity, Ty},
};
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::Kind;

impl Resolver<'_> {
    pub(super) fn source_equivalent(
        &self,
        method: SymbolId,
        budget: &Budget,
    ) -> Result<Option<SymbolId>> {
        let db = self.db;
        let symbol = db.symbol(method);
        if db.unit(method.file).binary_version.is_none()
            || !matches!(symbol.kind, Kind::Method | Kind::Constructor)
        {
            return Ok(None);
        }
        let Some(owner) = db.owner_type(method) else {
            return Ok(None);
        };
        let fqn = db.fqn(owner);
        if db.types_named(&fqn).len() != 2 {
            return Ok(None);
        }
        let Some(source) = self.class(&Ty::named(fqn)).filter(|&id| id != owner) else {
            return Ok(None);
        };
        let mut found = None;
        for (i, &id) in db.named(&symbol.name).iter().enumerate() {
            if i % 128 == 0 {
                budget.check()?;
            }
            if id.file != source.file || db.symbol(id).owner != Some(source.local) {
                continue;
            }
            let candidate = db.symbol(id);
            if symbol.kind == candidate.kind
                && symbol.params.len() == candidate.params.len()
                && symbol.params.iter().zip(&candidate.params).all(|(p, q)| {
                    let mut seen = Vec::new();
                    self.equivalent_param(method, &p.ty, id, &q.ty, &mut seen)
                })
            {
                if found.is_some() {
                    return Ok(None);
                }
                found = Some(id);
            }
        }
        Ok(found)
    }

    fn equivalent_param(
        &self,
        left: SymbolId,
        a: &str,
        right: SymbolId,
        b: &str,
        seen: &mut Vec<String>,
    ) -> bool {
        let bindings = Bindings::new();
        let a = self.signature_type(left, a, &bindings);
        let b = self.signature_type(right, b, &bindings);
        if a.unknown() || a.name != b.name || a.dims != b.dims {
            return false;
        }
        match (a.identity, b.identity) {
            (Identity::Variable(x), Identity::Variable(y)) => {
                let index = |id| {
                    self.db
                        .symbol(id)
                        .type_params
                        .iter()
                        .position(|s| s == &a.name)
                };
                if index(x) != index(y) || seen.contains(&a.name) || seen.len() >= 48 {
                    return false;
                }
                seen.push(a.name.clone());
                let bounds = |id: SymbolId| {
                    self.db
                        .unit(id.file)
                        .upper_bounds(self.db.symbol(id), &a.name)
                };
                let mut second = bounds(y);
                bounds(x).all(|bound| {
                    second
                        .next()
                        .is_some_and(|other| self.equivalent_param(x, bound, y, other, seen))
                }) && second.next().is_none()
            }
            (Identity::Named, Identity::Named) => true,
            _ => false,
        }
    }
}
