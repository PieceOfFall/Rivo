//! Resolve the constructor that actually runs on the current instance.
//! Java constructor overloads belong to one declaring class and do not
//! participate in virtual dispatch. Keep these edges out of rename sites.
use super::{Resolver, Ty, specificity::Candidate};
use crate::SymbolId;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{ConstructorCall, Kind, Lang, UseKind};
use std::collections::BTreeSet;

impl Resolver<'_> {
    pub(super) fn select_constructor(
        &self,
        file: u32,
        target: &Ty,
        args: &[Ty],
        expressions: &[rivo_syntax::Expr],
    ) -> Option<SymbolId> {
        let class = self.class(target)?;
        let map = self.class_params(class, target);
        let mut choices = vec![];
        for id in self.db.constructors(class) {
            if id == class {
                return args.is_empty().then_some(class);
            }
            if let Some(call) = self.applicable(
                id,
                args,
                &map,
                self.db.release(file),
                super::applicability::SourceArguments {
                    file,
                    expressions,
                    site: None,
                },
            ) {
                choices.push(Candidate { id, level: 0, call });
            }
        }
        if choices.is_empty() {
            return None;
        }
        Some(
            self.choose(choices, file, target, args, UseKind::New, None)
                .def?
                .symbol,
        )
    }

    /// Resolve a named constructor reference against the functional
    /// interface. Keep the class token bound to its class for source edits.
    pub fn constructor_reference(&mut self, site: crate::RefId) -> Option<SymbolId> {
        let unit = self.db.unit(site.file);
        let reference = self.db.reference(site);
        let offset = unit.constructor_reference_at(reference.at.start)?;
        let target = &unit.functional_site(offset)?.result;
        let owner = reference.owner();
        let ty = self.expr_ty_at(site.file, owner, target, offset);
        let inputs = self.functional_inputs(site.file, owner, offset)?;
        self.select_constructor(site.file, &ty, &inputs, &[])
    }

    /// Return the declaring class of a constructor, including an implicit
    /// default constructor. An ordinary class use is not a constructor site.
    pub fn constructor_owner(&self, caller: SymbolId) -> Option<SymbolId> {
        if self.db.unit(caller.file).lang != Lang::Java {
            return None;
        }
        match self.db.symbol(caller).kind {
            Kind::Class => Some(caller),
            Kind::Constructor => self.db.owner_type(caller),
            _ => None,
        }
    }

    fn super_type(&self, class: SymbolId, current: &Ty) -> Option<Ty> {
        if current.name == "java.lang.Object" {
            return None;
        }
        for parent in self.immediate_parents(class, current) {
            // Do not substitute Object for an unresolved explicit superclass.
            let base = self.class(&parent)?;
            if self.db.symbol(base).kind == Kind::Class {
                return Some(parent);
            }
        }
        Some(Ty::named("java.lang.Object"))
    }

    pub fn constructor_delegate(&mut self, caller: SymbolId) -> Option<SymbolId> {
        let class = self.constructor_owner(caller)?;
        let current = self.declaration_type(class);
        let (same, args) = match self.db.unit(caller.file).constructor_call(caller.local) {
            Some(ConstructorCall::Source { current, arguments }) => (*current, arguments.as_ref()),
            Some(ConstructorCall::Binary { delegate, .. }) => {
                let (same, descriptor) = delegate.as_ref()?;
                let target = if *same {
                    current
                } else {
                    self.super_type(class, &current)?
                };
                return self.binary_delegate(caller.file, &target, descriptor);
            }
            None => (false, &[][..]),
        };
        let target = if same {
            current
        } else {
            self.super_type(class, &current)?
        };
        let types = args
            .iter()
            .map(|arg| self.expr_ty(caller.file, Some(caller.local), arg))
            .collect::<Vec<_>>();
        self.select_constructor(caller.file, &target, &types, args)
    }

    fn binary_delegate(&self, file: u32, target: &Ty, descriptor: &str) -> Option<SymbolId> {
        let ty = self.class(target)?;
        if self.db.path(ty.file).ends_with(".class") {
            return self.db.constructors(ty).into_iter().find(|candidate| {
                matches!(self.db.unit(ty.file).constructor_call(candidate.local),
                    Some(ConstructorCall::Binary{descriptor: actual, ..}) if actual.as_ref() == descriptor)
            });
        }
        // The superclass may have an attached source file (notably the SDK).
        // Match its source declaration against the bytecode parameter types.
        use rivo_java_se::descriptor::{decode, parameters, take_type};
        let mut inputs = parameters(descriptor)?;
        let mut types = Vec::new();
        while !inputs.is_empty() {
            if types.len() >= 255 {
                return None;
            }
            let text = decode(take_type(&mut inputs)?)?;
            types.push(self.ty(ty.file, Some(ty.local), &text, &Default::default()));
        }
        self.select_constructor(file, target, &types, &[])
    }

    /// A this(...) call can only be in the same class. A super(...) call
    /// must be in an immediate subclass. Use indexed type references to
    /// avoid inspecting every method in a large project.
    pub fn delegated_by(&mut self, target: SymbolId, budget: &Budget) -> Result<Vec<SymbolId>> {
        let Some(class) = self.constructor_owner(target) else {
            return Ok(vec![]);
        };
        let mut candidates = BTreeSet::from([class]);
        let name = &self.db.symbol(class).name;
        for (n, &site) in self.db.references_named(name).iter().enumerate() {
            if n % 128 == 0 {
                budget.check()?;
            }
            let r = self.db.reference(site);
            if r.kind != UseKind::Type {
                continue;
            }
            if let Some(local) = r.owner() {
                let owner = SymbolId {
                    file: site.file,
                    local,
                };
                let ty = self.db.symbol(owner);
                if ty.kind == Kind::Class && !ty.parents.is_empty() {
                    candidates.insert(owner);
                }
            }
        }
        let mut results = Vec::new();
        for candidate in candidates {
            budget.check()?;
            for caller in self.db.constructors(candidate) {
                if self.constructor_delegate(caller) == Some(target) {
                    results.push(caller);
                }
            }
        }
        Ok(results)
    }
}
