//! The call hierarchy includes virtual dispatch and implicit construction.
//! Keep the direct site API separate so refactoring only sees precise bindings.
pub(super) mod incoming;
pub use incoming::CallQualifier;
mod presentation;
use super::{CallProvider, Direction, Resolver};
use crate::SymbolId;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Expr, Kind};
use std::collections::BTreeMap;

impl Resolver<'_> {
    pub(super) fn edges(
        &mut self,
        target: SymbolId,
        direction: Direction,
        idea_compat: bool,
        accessors: &mut BTreeMap<(SymbolId, u32), usize>,
        provider: &mut dyn CallProvider,
        budget: &Budget,
    ) -> Result<Vec<(SymbolId, usize)>> {
        let mut counts = BTreeMap::new();
        let db = self.db;
        let sym = db.symbol(target);
        if idea_compat
            && direction == Direction::Incoming
            && sym.kind == Kind::Method
            && !sym.has_flag("static")
            && !sym.has_flag("private")
            && db.unit(target.file).lang == rivo_syntax::Lang::Java
            && let Some(owner) = db.owner_type(target)
        {
            return self.virtual_callers(target, owner, provider, budget);
        }
        if idea_compat
            && direction == Direction::Outgoing
            && matches!(sym.kind, Kind::Field | Kind::Constant)
        {
            return Ok(vec![]);
        }
        let binding = if idea_compat && direction == Direction::Incoming {
            self.source_equivalent(target, budget)?.unwrap_or(target)
        } else {
            target
        };
        let direct =
            self.sites_with_accessors(binding, direction, idea_compat, accessors, budget)?;
        for (&owner, sites) in &direct {
            counts.insert(owner, sites.len());
        }

        if idea_compat && direction == Direction::Outgoing {
            self.combine_creation_sites(&direct, &mut counts);
        }
        if matches!(sym.kind, Kind::Constructor | Kind::Class) {
            if direction == Direction::Outgoing {
                if let Some(parent) = self.constructor_delegate(target) {
                    counts.entry(parent).or_insert(1);
                }
            } else {
                if idea_compat {
                    self.count_named_methods(target, &mut counts, budget)?;
                }
                for caller in self.delegated_by(target, budget)? {
                    counts.entry(caller).or_insert(1);
                }
            }
        }
        if sym.kind == Kind::Method && !sym.has_flag("private") && !sym.has_flag("static") {
            if idea_compat && direction == Direction::Incoming {
                self.implicit_callback_sites(target, &mut counts, budget)?;
            }
            let mut receivers = None;
            let mut implicit = Vec::new();
            let mut roots = 0;
            for (n, &other) in db.named(&sym.name).iter().enumerate() {
                if n % 64 == 0 {
                    budget.check()?;
                }
                if target == other {
                    continue;
                }
                let derived = self.overrides(other, target);
                if direction == Direction::Outgoing {
                    if derived {
                        counts.entry(other).or_insert(1);
                    }
                    continue;
                }
                let base = self.overrides(target, other);
                if !derived && !base {
                    continue;
                }
                for (owner, sites) in self.call_sites(other, direction, idea_compat, budget)? {
                    // A super call targets its lexically chosen base. It
                    // cannot dispatch back to an overriding implementation.
                    let uses = if base {
                        let accepted = receivers.get_or_insert_with(|| {
                            db.owner_type(target)
                                .map(|ty| self.lineage(&self.declaration_type(ty)))
                                .unwrap_or_default()
                        });
                        sites
                            .iter()
                            .filter(|&&site| {
                                let reference = db.reference(site);
                                if reference.receiver.is_super() {
                                    return false;
                                }
                                // When Sibling and Target implement Base independently,
                                // Sibling.act() resolves to Base.act() but cannot dispatch
                                // to Target. Retain unresolved receivers conservatively.
                                let receiver = self.receiver(site.file, reference);
                                self.class(&receiver).is_none_or(|id| {
                                    accepted.iter().any(|(ancestor, _, _)| *ancestor == id)
                                })
                            })
                            .count()
                    } else {
                        if idea_compat {
                            let bare = sites
                                .iter()
                                .filter(|&&site| {
                                    let r = db.reference(site);
                                    r.kind == rivo_syntax::UseKind::Call
                                        && r.receiver == Expr::Unqualified
                                })
                                .count();
                            if bare != 0 {
                                implicit.push((owner, bare));
                            }
                        }
                        sites.len()
                    };
                    if uses > 0 {
                        *counts.entry(owner).or_default() += uses;
                    }
                }
                // IDEA searches the concrete declaration and each distinct
                // root contract. An intermediate override is not another root.
                if base && idea_compat && !self.has_matching_override_base(other, |_| true) {
                    roots += 1;
                }
            }
            if roots != 0 {
                for (&owner, sites) in &direct {
                    *counts.entry(owner).or_default() += sites.len() * roots;
                }
                // The additional root search also sees calls without an
                // explicit receiver in a subclass. this.m() remains distinct.
                for (owner, n) in implicit {
                    *counts.entry(owner).or_default() += n * roots;
                }
            }
        }
        let mut visible = Vec::with_capacity(counts.len());
        for (child, count) in counts {
            if provider.visible(db, binding, child)? {
                visible.push((child, count));
            }
        }
        Ok(visible)
    }
}
