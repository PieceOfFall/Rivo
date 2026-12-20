//! JavaMethodsConflictResolver retains non-applicable methods if a call is
//! incomplete. A navigation target does not make an invocation type-correct.
use super::{Resolved, Resolver, SymbolId, Ty, applicability::SourceArguments, display_call_type};
use crate::RefId;
use rivo_syntax::{Expr, Kind, Reference, UseKind};

impl Resolver<'_> {
    pub(super) fn recover_call(
        &self,
        file: u32,
        r: &Reference,
        rejected: &[(SymbolId, &Ty)],
    ) -> Resolved {
        if rejected.len() > 128 {
            return Resolved::default();
        }
        let arity_matches = |id: SymbolId| {
            let formals = &self.db.symbol(id).params;
            formals.len() == r.args.len()
                || formals.last().is_some_and(|p| p.ty.ends_with("..."))
                    && formals.len() <= r.args.len() + 1
        };
        let matched = rejected.iter().any(|&(id, _)| arity_matches(id));
        let mut ids = Vec::new();
        let mut results = Vec::new();
        for &(id, receiver) in rejected {
            if matched && !arity_matches(id) || ids.iter().any(|&other| self.overrides(other, id)) {
                continue;
            }
            let Some(class) = self.db.owner_type(id) else {
                return Resolved::default();
            };
            let mut map = self.member_params(class, receiver);
            let s = self.db.symbol(id);
            map.retain(|name, _| !s.type_params.contains(name));
            if !s.type_params.is_empty()
                && !self
                    .bind_explicit(file, r, s.type_params.iter().map(String::as_str), &mut map)
                    .unwrap_or(false)
            {
                self.complete_bounds(id, &mut map);
            }
            ids.push(id);
            results.push(self.ty(id.file, Some(id.local), &s.ty, &map));
        }
        let mut result = Resolved::inferred(self.call_result(file, results.iter()));
        if let [only] = ids.as_slice() {
            result.recovered = Some(*only);
        } else {
            result.ambiguous = ids;
        }
        result
    }

    /// Candidate descriptions use the substitutor on each method, never
    /// the join of the return types used for its enclosing expression.
    pub(crate) fn method_candidates(&mut self, site: RefId) -> Option<Vec<(SymbolId, String)>> {
        let binding = self.resolve(site);
        if binding.navigation().is_some() {
            return None;
        }
        let r = self.db.reference(site);
        let receiver = if r.receiver == Expr::Unqualified {
            self.expr_ty(site.file, r.owner(), &Expr::This)
        } else {
            self.receiver(site.file, r)
        };
        // An empty source lookup says nothing about a binary or SDK class.
        // Keep the originating receiver through an unresolved call chain.
        if binding.ambiguous.is_empty() && self.class(&receiver).is_none() {
            let mut prior = r;
            let mut found = false;
            for _ in 0..32 {
                let Expr::Ref(at) = prior.receiver else {
                    break;
                };
                let Some(previous) = self.db.reference_at(site.file, at) else {
                    break;
                };
                prior = self.db.reference(previous);
                if prior.kind != UseKind::Call {
                    break;
                }
                let origin = self.receiver(site.file, prior);
                if self.class(&origin).is_some() {
                    found = true;
                    break;
                }
            }
            if !found {
                return None;
            }
        }
        let args = self.arguments(site.file, r);
        let lineage = self.lineage(&receiver);
        let unresolved_call = r.args.iter().any(|arg| {
            let Expr::Ref(at) = arg else { return false };
            self.db.reference_at(site.file, *at).is_some_and(|id| {
                self.db.reference(id).kind == UseKind::Call
                    && self.resolve(id).navigation().is_none()
            })
        });
        let mut rows = Vec::new();
        for id in binding.ambiguous {
            let s = self.db.symbol(id);
            if s.kind != Kind::Method || rows.iter().any(|&(other, _)| self.overrides(other, id)) {
                continue;
            }
            let owner = self.db.owner_type(id);
            let mut class_params = lineage
                .iter()
                .find(|(class, _, _)| Some(*class) == owner)
                .map(|(class, ty, _)| self.member_params(*class, ty))
                .unwrap_or_default();
            class_params.retain(|name, _| !s.type_params.contains(name));
            if !unresolved_call && !s.type_params.is_empty() {
                if let Some((_, map)) = self.applicable_with_bindings(
                    id,
                    &args,
                    &class_params,
                    self.db.release(site.file),
                    SourceArguments::invocation(site.file, r),
                ) {
                    class_params = map;
                } else if r.args.is_empty() {
                    self.complete_bounds(id, &mut class_params);
                }
            }
            let display = |name: &str| {
                let ty = self.ty(id.file, Some(id.local), name, &class_params);
                let text = if ty.unknown() {
                    name.to_owned()
                } else {
                    ty.display()
                };
                let mut short = display_call_type(&text);
                if name.ends_with("...") && short.ends_with("[]") {
                    short.truncate(short.len() - 2);
                    short.push_str("...");
                }
                short
            };
            let params = s
                .params
                .iter()
                .map(|p| display(&p.ty))
                .collect::<Vec<_>>()
                .join(", ");
            rows.push((id, format!("{} {}({params})", display(&s.ty), s.name)));
        }
        Some(rows)
    }
}
