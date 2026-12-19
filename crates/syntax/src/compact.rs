//! Share common spellings while a batch of syntax units is being loaded.
//! Dropping the pool leaves only the references held by live source units.
use crate::{Expr, Unit};
use anyhow::Result;
use arcstr::ArcStr;
use rivo_core::Budget;
use std::collections::HashSet;

#[derive(Default)]
pub struct Names {
    names: HashSet<ArcStr>,
}

impl Names {
    fn share(&mut self, name: &mut ArcStr) {
        if name.len() > 128 {
            return;
        }
        if let Some(existing) = self.names.get(name.as_str()) {
            *name = existing.clone();
        } else if self.names.len() < 32_768 {
            self.names.insert(name.clone());
        }
    }

    fn expression(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Typed(ty) | Expr::EnclosingThis(ty) | Expr::QualifiedSuper(ty) => self.share(ty),
            Expr::Operation(op) => {
                self.expression(&mut op.left);
                self.expression(&mut op.right);
            }
            _ => {}
        }
    }

    /// Use the same representation for freshly parsed units and disk hits.
    /// All positions, ordering and serialized source facts stay unchanged.
    pub fn compact(&mut self, unit: &mut Unit, budget: &Budget) -> Result<()> {
        for (i, usage) in unit.refs.iter_mut().enumerate() {
            if i.is_multiple_of(1024) {
                budget.check()?;
            }
            self.share(&mut usage.name);
            self.expression(&mut usage.receiver);
            for arg in &mut usage.args {
                self.expression(arg);
            }
        }
        for sym in &mut unit.symbols {
            self.expression(&mut sym.value);
            sym.flags.shrink_to_fit();
            sym.params.shrink_to_fit();
            sym.parents.shrink_to_fit();
            sym.type_params.shrink_to_fit();
            sym.annotations.shrink_to_fit();
        }
        for (_, site) in &mut unit.functions {
            self.expression(&mut site.result);
        }
        unit.exceptions.shrink_to_fit();
        unit.imports.shrink_to_fit();
        unit.refs.shrink_to_fit();
        unit.symbols.shrink_to_fit();
        Ok(())
    }
}
