//! Resolve throws declarations independently of catch placement. A missing
//! owner, dependency or overload is unknown and cannot prove dead handlers.
mod calls;
mod candidates;
pub(super) use candidates::ExceptionCache;
mod constructors;
mod contracts;
mod variables;
use super::{Bindings, Resolver, Ty, types::implicit_java_name};
use crate::SymbolId;
use rivo_syntax::Expr;

fn display(ty: &Ty) -> String {
    if !ty.name.contains('.') && rivo_java_se::is_platform_type(&ty.name) {
        format!("java.lang.{}", ty.name)
    } else {
        ty.name.clone()
    }
}

impl Resolver<'_> {
    pub fn exception_type(&self, context: SymbolId, text: &str) -> String {
        display(&self.ty(context.file, Some(context.local), text, &Bindings::new()))
    }

    pub fn thrown_value(&mut self, owner: SymbolId, expr: &Expr) -> Option<String> {
        let ty = self.expr_ty(owner.file, Some(owner.local), expr);
        (!ty.unknown() && ty.name != "<null>").then(|| display(&ty))
    }

    pub fn declared_exceptions(&self, method: SymbolId) -> Vec<String> {
        self.db
            .unit(method.file)
            .declared_exceptions(method.local)
            .iter()
            .map(|name| self.exception_type(method, name))
            .collect()
    }

    /// Resolve a concrete exception through project declarations and then
    /// the selected JDK. Unknown ancestry is not proof of incompatibility.
    pub fn exception_is_a(&self, file: u32, from: &str, to: &str) -> Option<bool> {
        let from = implicit_java_name(from);
        let to = implicit_java_name(to);
        if from == to {
            return Some(true);
        }
        let release = self.db.release(file);
        if let Some(yes) = rivo_java_se::reference_assignable(from, to, release) {
            return Some(yes);
        }
        let base = Ty::named(from);
        if base.primitive() {
            return Some(false);
        }
        if self.class(&base).is_none() {
            return (rivo_java_se::is_platform_type(from) && self.class(&Ty::named(to)).is_some())
                .then_some(false);
        }
        let mut uncertain = false;
        for (class, ty, _) in self.lineage(&base) {
            if ty.name == to {
                return Some(true);
            }
            for parent in self.immediate_parents(class, &ty) {
                if parent.name == to
                    || rivo_java_se::reference_assignable(&parent.name, to, release) == Some(true)
                {
                    return Some(true);
                }
                if self.class(&parent).is_none() && !rivo_java_se::is_platform_type(&parent.name) {
                    uncertain = true;
                }
            }
        }
        (!uncertain).then_some(false)
    }
}
