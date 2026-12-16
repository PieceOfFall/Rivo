use crate::annotations::short;
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn collect(
    db: &Snapshot,
    r: &Resolver<'_>,
    budget: &Budget,
) -> Result<BTreeMap<String, BTreeSet<SymbolId>>> {
    let mut repositories = BTreeMap::<String, BTreeSet<SymbolId>>::new();
    for id in db.symbols() {
        let s = db.symbol(id);
        if s.kind != Kind::Interface
            || s.parents.is_empty()
            || s.annotated("NoRepositoryBean").is_some()
        {
            continue;
        }
        budget.check()?;
        for (base, args) in r.generic_supertypes(id) {
            let recognized = match short(&base) {
                "BaseMapper" => {
                    !base.contains('.') || base.starts_with("com.baomidou.mybatisplus.")
                }
                "Repository"
                | "CrudRepository"
                | "ListCrudRepository"
                | "JpaRepository"
                | "PagingAndSortingRepository" => {
                    !base.contains('.') || base.starts_with("org.springframework.data.")
                }
                _ => false,
            };
            if recognized
                && let Some(entity) = args.first()
                && db.types_named(entity).len() == 1
            {
                repositories.entry(entity.clone()).or_default().insert(id);
            }
        }
    }
    Ok(repositories)
}
