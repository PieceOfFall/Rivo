//! Lookup.findVirtual, findStatic and findSpecial bind the member name.
//! An imprecise IDE reference is never enough evidence to rewrite source.
use super::{Resolved, Resolver, Ty};
use crate::{RefId, SymbolId};
use rivo_syntax::{Expr, HandleSignature, Kind};

impl Resolver<'_> {
    fn signature_factory(&mut self, file: u32, offset: u32) -> Option<()> {
        let db = self.db;
        let id = db.reference_at(file, offset)?;
        let r = db.reference(id);
        let owner = match r.name.as_str() {
            "methodType" => "java.lang.invoke.MethodType",
            "of" => "java.util.List",
            "asList" => "java.util.Arrays",
            _ => return None,
        };
        if r.receiver != Expr::Unqualified {
            return (self.receiver_type(id)? == owner).then_some(());
        }
        if let Some(def) = self.definition(id) {
            return (db.fqn(db.owner_type(def.symbol)?) == owner).then_some(());
        }
        db.unit(file)
            .imports
            .iter()
            .any(|i| {
                i.is_static
                    && i.path.rsplit_once('.').is_some_and(|(ty, name)| {
                        ty == owner && (name == "*" || name == r.name.as_str())
                    })
            })
            .then_some(())
    }

    fn handle_signature(
        &mut self,
        site: RefId,
        sig: &HandleSignature,
    ) -> Option<(String, Vec<String>)> {
        for &factory in &sig.factories {
            self.signature_factory(site.file, factory)?;
        }
        let result = self.lookup_parameter(site, &sig.result)?;
        let params = sig
            .parameters
            .iter()
            .map(|p| self.lookup_parameter(site, p))
            .collect::<Option<Vec<_>>>()?;
        Some((result, params))
    }

    fn handle_returns(&self, method: SymbolId, result: &str) -> bool {
        let s = self.db.symbol(method);
        let ty = self.ty_at(method.file, Some(method.local), &s.ty, s.at.start);
        let base = s.ty.split(['[', '<']).next().unwrap_or_default().trim();
        let erased = self.erased_variable(method, base).unwrap_or(ty.name);
        format!("{erased}{}", "[]".repeat(ty.dims)) == result
    }

    pub(super) fn handle_method(
        &mut self,
        site: RefId,
        strict: bool,
        ty: &Ty,
        call: u32,
        signature: Option<&HandleSignature>,
    ) -> Resolved {
        let db = self.db;
        let Some(factory) = db.reference_at(site.file, call) else {
            return Resolved::default();
        };
        if !matches!(
            self.receiver_type(factory).as_deref(),
            Some("java.lang.invoke.MethodHandles.Lookup" | "java.lang.invoke.MethodHandles$Lookup")
        ) {
            return Resolved::default();
        }
        let is_static = db.reference(factory).name == "findStatic";
        let mut candidates = Vec::new();
        let parents = self.lineage(ty);
        for &id in db.named(&db.reference(site).name) {
            let method = db.symbol(id);
            if method.kind != Kind::Method
                || method.has_flag("static") != is_static
                || (strict
                    && method.has_flag("private")
                    && !db.in_private_scope(site.file, db.reference(site).owner(), id))
            {
                continue;
            }
            let Some(owner) = db.owner_type(id) else {
                continue;
            };
            if let Some((_, _, rank)) = parents.iter().find(|(base, _, _)| *base == owner) {
                candidates.push((*rank, id));
            }
        }
        candidates.sort_unstable();
        let Some(&(_, first)) = candidates.first() else {
            return Resolved::default();
        };
        let bind = |id| Resolved::bound(id, Ty::named("String"));
        if strict && candidates.len() == 1 {
            return bind(first);
        }
        if let Some((result, parameters)) = signature.and_then(|s| self.handle_signature(site, s)) {
            candidates.retain(|&(_, id)| {
                self.erased_parameters(id) == parameters && self.handle_returns(id, &result)
            });
            if let Some(&(rank, id)) = candidates.first()
                && (strict || candidates.get(1).is_none_or(|c| c.0 != rank))
            {
                return bind(id);
            }
        } else if strict {
            return bind(first);
        }
        Resolved {
            ambiguous: candidates.into_iter().map(|(_, id)| id).collect(),
            ..Resolved::default()
        }
    }
}
