//! A generic throws type is constrained by its declaration at a throw
//! statement and by the selected method's argument substitutions at calls.
use super::{Bindings, Resolver, display};
use crate::{RefId, SymbolId};

impl Resolver<'_> {
    pub(super) fn call_declarations(
        &mut self,
        method: SymbolId,
        call: RefId,
    ) -> Option<Vec<String>> {
        let symbol = self.db.symbol(method);
        let mut declared = self.declared_exceptions(method);
        if declared.is_empty() {
            return Some(declared);
        }
        if let Some(owner) = self.db.owner_type(method)
            && declared
                .iter()
                .any(|ty| self.db.symbol(owner).type_params.contains(ty))
        {
            let r = self.db.reference(call);
            let receiver = if r.receiver == rivo_syntax::Expr::Unqualified {
                self.expr_ty(call.file, r.owner(), &rivo_syntax::Expr::This)
            } else {
                self.receiver(call.file, r)
            };
            let mut found = self
                .lineage(&receiver)
                .into_iter()
                .find(|(c, _, _)| *c == owner);
            if found.is_none() && r.receiver == rivo_syntax::Expr::Unqualified {
                let mut cur = r.owner();
                while let Some(local) = cur {
                    let sym = self.db.symbol(SymbolId {
                        file: call.file,
                        local,
                    });
                    if sym.kind.is_type() {
                        let enc_ty = self.ty(call.file, Some(local), &sym.name, &Bindings::new());
                        if let Some(hit) = self
                            .lineage(&enc_ty)
                            .into_iter()
                            .find(|(c, _, _)| *c == owner)
                        {
                            found = Some(hit);
                            break;
                        }
                    }
                    cur = sym.owner;
                }
            }
            if let Some((class, ty, _)) = found {
                declared = self.bind_throws(method, &self.class_params(class, &ty));
            }
        }
        if !declared.iter().any(|ty| symbol.type_params.contains(ty)) {
            return Some(declared);
        }
        let mut map = Bindings::new();
        let args = self.arguments(call.file, self.db.reference(call));
        for (param, arg) in symbol.params.iter().zip(args) {
            let formal = self.ty(method.file, symbol.owner, &param.ty, &Bindings::new());
            self.infer_input(symbol, &formal, &arg, &mut map, self.db.release(call.file));
        }
        for ty in &mut declared {
            if symbol.type_params.contains(ty) {
                *ty = display(map.get(ty)?);
            }
        }
        Some(declared)
    }

    pub(super) fn bind_throws(&self, method: SymbolId, bindings: &Bindings) -> Vec<String> {
        let mut declared = self.declared_exceptions(method);
        for ty in &mut declared {
            if !self.db.symbol(method).type_params.contains(ty)
                && let Some(actual) = bindings.get(ty)
            {
                *ty = display(actual);
            }
        }
        declared
    }

    pub fn exception_bound(&self, context: SymbolId, name: &str) -> Option<String> {
        if name.contains('.') {
            return None;
        }
        let unit = self.db.unit(context.file);
        let mut current = Some(context.local);
        for _ in 0..32 {
            let local = current?;
            let symbol = &unit.symbols[local as usize];
            if symbol.type_params.iter().any(|p| p == name) {
                let bound = unit.upper_bounds(symbol, name).next()?;
                return Some(self.exception_type(context, bound));
            }
            current = symbol.owner;
        }
        None
    }
}
