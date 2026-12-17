//! Equal folded names retain provider enumeration order. Keep the original
//! owner and overload order within each distinct spelling.
mod case;

use super::{Budget, Result, Snapshot, pattern::LocalRank, ranking};
use crate::SymbolId;
use case::FileOrder;
use std::cmp::Reverse;

pub(super) fn break_ties<'a, T>(
    db: &Snapshot,
    choices: &mut [T],
    budget: &Budget,
    key: impl Fn(&T) -> (LocalRank, &'a str, SymbolId),
) -> Result<()> {
    let mut files = FileOrder::new();
    for group in choices.chunk_by_mut(|a, b| {
        let (ar, an, _) = key(a);
        let (br, bn, _) = key(b);
        ar == br && ranking::compare(an, bn).is_eq()
    }) {
        let (_, first, id) = key(&group[0]);
        if group.len() == 1
            || group.iter().all(|c| key(c).1 == first)
            || group.iter().any(|c| {
                let other = key(c).2;
                other.file != id.file || db.symbol(other).kind != rivo_syntax::Kind::Method
            })
        {
            continue;
        }
        budget.check()?;
        let source = &db.files[id.file as usize];
        if !source.path.contains("!/")
            && let Some(slots) = files.positions(id.file, &source.unit)
            && group.iter().all(|c| slots.contains_key(key(c).1))
        {
            group.sort_by_key(|c| Reverse(slots[key(c).1]));
        }
    }
    budget.check()
}
