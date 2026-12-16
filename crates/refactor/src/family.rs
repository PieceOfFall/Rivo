//! When the selected Java method overrides an interface, the strict
//! presentation points at its base declaration. The edit set still contains
//! each definition and call at most once.
use crate::{Rename, Session};
use anyhow::{Result, ensure};
use rivo_java::{Definition, SymbolId};
use rivo_syntax::{Kind, Lang};
use std::collections::BTreeSet;

impl Session<'_> {
    pub(crate) fn family(
        &mut self,
        chosen: Definition,
        request: &Rename,
    ) -> Result<(Definition, Vec<Definition>)> {
        let db = self.resolver.db;
        let symbol = db.symbol(chosen.symbol);
        if chosen.parameter.is_some() || symbol.kind != Kind::Method {
            return Ok((chosen, vec![chosen]));
        }
        let family = self.resolver.method_family(chosen.symbol, self.budget)?;
        if !self.idea || db.unit(chosen.symbol.file).lang != Lang::Java {
            return Ok((chosen, family.into_iter().map(Into::into).collect()));
        }
        let mut bases = Vec::new();
        for &id in &family {
            self.budget.check()?;
            if family
                .iter()
                .any(|&other| self.resolver.overrides(id, other))
            {
                // The reference provider visits each concrete usage through
                // the base method and again through its implementation.
                self.dispatch_uses += self
                    .resolver
                    .usages(id.into(), self.budget)?
                    .references
                    .len();
            } else {
                bases.push(id);
            }
        }
        let primary = if let [base] = bases.as_slice() {
            (*base).into()
        } else {
            chosen
        };
        let mut targets = family.into_iter().collect::<BTreeSet<_>>();
        if request.apply_automatic_renamers.unwrap_or(true) {
            self.include_overloads(&mut targets, &symbol.name)?;
        }
        Ok((primary, targets.into_iter().map(Into::into).collect()))
    }

    fn include_overloads(&self, targets: &mut BTreeSet<SymbolId>, name: &str) -> Result<()> {
        let db = self.resolver.db;
        let owners = targets
            .iter()
            .filter_map(|&id| db.owner_type(id))
            .collect::<BTreeSet<_>>();
        for &id in db.named(name) {
            self.budget.check()?;
            if targets.contains(&id)
                || db.symbol(id).kind != Kind::Method
                || db.unit(id.file).lang != Lang::Java
                || !db
                    .owner_type(id)
                    .is_some_and(|owner| owners.contains(&owner))
            {
                continue;
            }
            let siblings = self.resolver.method_family(id, self.budget)?;
            // An independently inherited API is not an automatic renamer
            // candidate when a different sibling was selected.
            if siblings
                .iter()
                .any(|&base| self.resolver.overrides(id, base))
            {
                continue;
            }
            targets.extend(siblings);
            ensure!(targets.len() <= 4096, "Too many related methods to rename");
        }
        Ok(())
    }
}
