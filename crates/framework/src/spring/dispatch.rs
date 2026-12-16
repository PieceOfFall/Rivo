//! Find implementation targets for a particular call site, preserving
//! overloads and qualifier decisions from the same snapshot.
use super::{Dependency, Spring};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{RefId, Resolver, SymbolId};
use rivo_syntax::{Expr, Kind};

impl Spring {
    pub fn injected_receiver(&self, r: &mut Resolver<'_>, site: RefId) -> Option<&Dependency> {
        let db = r.db;
        let Expr::Ref(start) = db.reference(site).receiver else {
            return None;
        };
        let receiver = r.definition(db.reference_at(site.file, start)?)?;
        let owner = db.owner_type(receiver.symbol).or_else(|| {
            db.symbol(receiver.symbol)
                .kind
                .is_type()
                .then_some(receiver.symbol)
        })?;
        let bean = self.declaration(owner)?;
        let name = db.definition_name(receiver);
        bean.dependencies.iter().find(|d| d.name == name)
    }

    pub fn dispatch(
        &self,
        r: &mut Resolver<'_>,
        site: RefId,
        callee: SymbolId,
        budget: &Budget,
    ) -> Result<Vec<SymbolId>> {
        let db = r.db;
        let Some(parent) = db.owner_type(callee) else {
            return Ok(vec![]);
        };
        if db.symbol(callee).kind != Kind::Method
            || (!db.symbol(callee).has_flag("abstract")
                && db.symbol(parent).kind != Kind::Interface)
        {
            return Ok(vec![]);
        }
        if self.clients.contains_key(&callee) {
            return Ok(vec![]);
        }
        let selected = self.injected_receiver(r, site).and_then(|d| d.selected_id);
        let mut targets = r.implementations(callee, budget)?;
        if let Some(bean) = selected.and_then(|id| self.declaration(id)) {
            // A factory declared with an interface return type does not tell
            // us the runtime implementation. Keep all compatible candidates.
            if bean.origin != "Bean" || bean.ty != db.fqn(parent) {
                targets.retain(|id| {
                    db.owner_type(*id)
                        .is_some_and(|class| bean.assignable_to.contains(&db.fqn(class)))
                });
            }
        }
        Ok(targets)
    }
}
