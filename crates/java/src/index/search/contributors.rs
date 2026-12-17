//! Name enumeration and element lookup are different operations. A final
//! wildcard pass replaces the per-contributor hash filters. A retained hash
//! only authorizes a lookup, never a lookup under a different spelling.
use super::{LocalRank, Query, Snapshot};
use crate::SymbolId;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Kind, Lang};
use std::collections::HashMap;

pub(super) fn java_hash(name: &str) -> u32 {
    name.encode_utf16()
        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)))
}

fn contributor(kind: Kind, lang: Lang) -> u8 {
    let bit = match kind {
        Kind::Method | Kind::Constructor => 1,
        Kind::Field | Kind::Constant => 2,
        _ => 4,
    };
    if lang == Lang::Java { bit } else { bit << 3 }
}

#[derive(Default)]
pub(super) struct Contributors {
    hashes: HashMap<u32, u8>,
}

impl Contributors {
    pub(super) fn project(db: &Snapshot, query: &Query<'_>, budget: &Budget) -> Result<Self> {
        let mut result = Self::default();
        if query.multiple_rounds() {
            let mut visited = 0usize;
            for (i, (name, ids, _)) in db.by_name.iter().enumerate() {
                if i % 512 == 0 {
                    budget.check()?;
                }
                if !query.last_accepts(name) {
                    continue;
                }
                let mut mask = 0;
                for &id in ids {
                    visited += 1;
                    if visited.is_multiple_of(512) {
                        budget.check()?;
                    }
                    mask |= contributor(db.symbol(id).kind, db.unit(id.file).lang);
                }
                *result.hashes.entry(java_hash(name)).or_default() |= mask;
            }
        }
        Ok(result)
    }

    pub(super) fn visit<'s>(
        &self,
        query: &Query<'_>,
        db: &'s Snapshot,
        budget: &Budget,
        mut visit: impl FnMut(&'s str, LocalRank, SymbolId),
    ) -> Result<()> {
        let mut visited = 0usize;
        for (i, (name, ids, entry)) in db.by_name.iter().enumerate() {
            if i % 512 == 0 {
                budget.check()?;
            }
            if entry.is_some_and(|e| !e.contains(query.required)) {
                continue;
            }
            let allowed = if query.multiple_rounds() {
                let Some(&mask) = self.hashes.get(&java_hash(name)) else {
                    continue;
                };
                mask
            } else {
                u8::MAX
            };
            let Some(local) = query.first_rank(name) else {
                continue;
            };
            for &id in ids {
                visited += 1;
                if visited.is_multiple_of(256) {
                    budget.check()?;
                }
                if allowed == u8::MAX
                    || allowed & contributor(db.symbol(id).kind, db.unit(id.file).lang) != 0
                {
                    visit(name, local, id);
                }
            }
        }
        budget.check()
    }
}

impl Snapshot {
    pub(super) fn navigable_type(&self, query: &Query<'_>, id: SymbolId) -> bool {
        let symbol = self.symbol(id);
        query.accepts_type(symbol.kind == Kind::Annotation, || {
            symbol.owner?;
            if !self.has_callable_name(id) {
                return None;
            }
            let unit = self.unit(id.file);
            let full = self.fqn(id);
            let short = if unit.package.is_empty() {
                full.as_str()
            } else {
                full.get(unit.package.len() + 1..)?
            };
            Some(short.replace('.', "$"))
        })
    }
}
