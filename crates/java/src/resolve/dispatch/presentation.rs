//! Match strict JVM presentation aliases without rewriting any source
//! reference, JVM descriptor, or declaration in the project index.
use super::{Resolver, SymbolId};
use crate::RefId;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Kind, Lang};
use std::collections::{BTreeMap, HashMap};

impl Resolver<'_> {
    pub(super) fn count_named_methods(
        &mut self,
        target: SymbolId,
        counts: &mut BTreeMap<SymbolId, usize>,
        budget: &Budget,
    ) -> Result<()> {
        let db = self.db;
        if db.unit(target.file).lang != Lang::Java {
            return Ok(());
        }
        let class = db.call_identity(target, true);
        let mut parameters = None;
        for (i, &candidate) in db.named(&db.symbol(class).name).iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            if candidate.file != class.file
                || db.symbol(candidate).kind != Kind::Method
                || db.symbol(candidate).owner != Some(class.local)
                || self.call_parameters(candidate)
                    != *parameters.get_or_insert_with(|| self.call_parameters(target))
            {
                continue;
            }
            for (owner, sites) in
                self.call_sites(candidate, super::Direction::Incoming, true, budget)?
            {
                *counts.entry(owner).or_default() += sites.len();
            }
        }
        Ok(())
    }

    pub(super) fn combine_creation_sites(
        &self,
        direct: &BTreeMap<SymbolId, Vec<RefId>>,
        counts: &mut BTreeMap<SymbolId, usize>,
    ) {
        let db = self.db;
        if !direct.keys().any(|&id| db.named_like_owner(id).is_some()) {
            return;
        }
        let mut groups = HashMap::new();
        for (&id, sites) in direct {
            let owner = db.call_identity(id, true);
            if owner == id && !db.symbol(id).kind.is_type() {
                continue;
            }
            let Some(start) = sites.iter().map(|r| db.reference(*r).at.start).min() else {
                continue;
            };
            let key = (owner, self.call_parameters(id));
            let first = groups.entry(key).or_insert((start, id));
            if first.1 == id {
                continue;
            }
            // When the display paths collide the first textual use wins
            // expansion, even if the method is declared after the constructor.
            let removed = if start < first.0 {
                std::mem::replace(first, (start, id)).1
            } else {
                id
            };
            let duplicate = counts.remove(&removed).unwrap_or(0);
            *counts.entry(first.1).or_default() += duplicate;
        }
    }
}

impl crate::Snapshot {
    /// Select the same body during classpath discovery and resolution.
    /// The Java outgoing tree recursively visits local class bodies. A
    /// direct usage search keeps the original lexical owner instead.
    pub fn visits_outgoing_body(
        &self,
        target: SymbolId,
        reference: &rivo_syntax::Reference,
        strict: bool,
    ) -> bool {
        let Some(mut current) = reference.owner() else {
            return false;
        };
        if current == target.local {
            return true;
        }
        let unit = self.unit(target.file);
        let kind = self.symbol(target).kind;
        if !strict {
            // Enhanced implicit constructors run instance field initializers.
            let member = &unit.symbols[current as usize];
            return kind.is_type()
                && member.owner == Some(target.local)
                && member.kind == Kind::Field
                && !member.has_flag("static");
        }
        if unit.lang != Lang::Java || !kind.callable() || current < target.local {
            return false;
        }
        for _ in 0..64 {
            let Some(outer) = unit.symbols[current as usize]
                .owner
                .filter(|&o| o < current)
            else {
                return false;
            };
            if outer == target.local {
                return true;
            }
            if outer < target.local {
                return false;
            }
            current = outer;
        }
        false
    }
}

impl Resolver<'_> {
    // The incoming provider also finds unqualified calls inside other
    // implementations represented by this anonymous path. A qualified
    // creation still calls only its own implementation.
    pub(super) fn implicit_callback_sites(
        &mut self,
        target: SymbolId,
        counts: &mut BTreeMap<SymbolId, usize>,
        budget: &Budget,
    ) -> Result<()> {
        let db = self.db;
        let Some(class) = db.anonymous_method(target) else {
            return Ok(());
        };
        let parents = self.immediate_parents(class, &crate::resolve::Ty::named(db.fqn(class)));
        if parents.is_empty() {
            return Ok(());
        }
        for (n, &site) in db
            .references_named(&db.symbol(target).name)
            .iter()
            .enumerate()
        {
            if n % 128 == 0 {
                budget.check()?;
            }
            let r = db.reference(site);
            if r.kind != rivo_syntax::UseKind::Call || r.receiver != rivo_syntax::Expr::Unqualified
            {
                continue;
            }
            let Some(local) = r.owner() else {
                continue;
            };
            let caller = SymbolId {
                file: site.file,
                local,
            };
            let Some(other) = db.anonymous_method(caller).filter(|&id| id != class) else {
                continue;
            };
            if self.immediate_parents(other, &crate::resolve::Ty::named(db.fqn(other))) != parents {
                continue;
            }
            if let Some(d) = self.definition(site)
                && db.anonymous_method(d.symbol) == Some(other)
                && db.short_signature(d.symbol) == db.short_signature(target)
            {
                *counts.entry(caller).or_default() += 1;
            }
        }
        Ok(())
    }
}
