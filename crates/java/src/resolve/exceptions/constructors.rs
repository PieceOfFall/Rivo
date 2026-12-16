//! Constructors are selected on the declared type only. A delegating call
//! does not inherit a superclass's overloaded constructors.
use super::{Resolver, Ty};
use crate::SymbolId;
use rivo_syntax::{Expr, Kind};

impl Resolver<'_> {
    pub fn constructor_reference_exceptions(
        &mut self,
        owner: SymbolId,
        offset: u32,
    ) -> Option<Vec<String>> {
        let expression = &self.db.unit(owner.file).functional_site(offset)?.result;
        let target = self.expr_ty(owner.file, Some(owner.local), expression);
        let args = self.functional_inputs(owner.file, Some(owner.local), offset)?;
        self.constructor_effects(owner.file, &target, &args, &[])
    }

    pub fn delegate_exceptions(
        &mut self,
        owner: SymbolId,
        current: bool,
        args: &[Expr],
    ) -> Option<Vec<String>> {
        let class = if self.db.symbol(owner).kind == Kind::Class {
            owner
        } else {
            self.db.owner_type(owner)?
        };
        let ty = Ty::named(self.db.fqn(class));
        let target = if current {
            ty
        } else {
            if self.db.symbol(class).parents.is_empty() {
                return Some(vec![]);
            }
            self.immediate_parents(class, &ty).into_iter().next()?
        };
        let inputs = args
            .iter()
            .map(|arg| self.expr_ty(owner.file, Some(owner.local), arg))
            .collect::<Vec<_>>();
        self.constructor_effects(owner.file, &target, &inputs, args)
    }

    fn constructor_effects(
        &self,
        file: u32,
        target: &Ty,
        args: &[Ty],
        expressions: &[Expr],
    ) -> Option<Vec<String>> {
        if self.platform_type(target) {
            return self.platform_throws(file, target, "<init>", args);
        }
        let selected = self.select_constructor(file, target, args, expressions)?;
        Some(self.declared_exceptions(selected))
    }
}
