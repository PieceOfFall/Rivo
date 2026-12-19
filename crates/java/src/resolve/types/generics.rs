//! Distinguish a declaration's own type parameters from a raw use (JLS 4.8).
//! A raw reference uses the leftmost bound for a class variable. Inside the
//! class, this and super still carry the declaration's actual variables.
use super::{Bindings, Lang, Resolver, SymbolId, Ty};

impl Resolver<'_> {
    pub(in crate::resolve) fn declaration_type(&self, class: SymbolId) -> Ty {
        let unit = self.db.unit(class.file);
        let mut ty = Ty::named(self.db.fqn(class));
        if unit.lang == Lang::Java {
            ty.args = self
                .db
                .symbol(class)
                .type_params
                .iter()
                .cloned()
                .map(Ty::named)
                .collect();
        }
        if unit.is_local_type(class.local) {
            ty.identity = super::Identity::Local(class);
        }
        ty
    }

    pub(in crate::resolve) fn is_raw(&self, class: SymbolId, ty: &Ty) -> bool {
        ty.args.is_empty()
            && !self.db.symbol(class).type_params.is_empty()
            && self.db.unit(class.file).lang == Lang::Java
    }

    pub(in crate::resolve) fn class_params(&self, class: SymbolId, ty: &Ty) -> Bindings {
        let symbol = self.db.symbol(class);
        let mut out = if let Some(outer) = &ty.enclosing
            && !symbol.has_flag("static")
            && let Some(owner) = self.class(outer)
        {
            self.class_params(owner, outer)
        } else {
            Bindings::new()
        };
        if self.is_raw(class, ty) {
            for name in &symbol.type_params {
                if let Some(bound) = self.erased_variable(class, name) {
                    out.insert(name.clone(), Ty::named(bound));
                }
            }
        } else {
            out.extend(
                symbol
                    .type_params
                    .iter()
                    .cloned()
                    .zip(ty.args.iter().cloned()),
            );
        }
        out
    }
}
