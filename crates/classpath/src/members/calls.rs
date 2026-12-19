//! Keep the full binary owner while checking a query. Only then follow
//! its source attachment, which may be shared by many nested declarations.
mod cache;
use super::{BTreeSet, Budget, Catalog, Location, Result};
pub(crate) use cache::CallNames;
use rivo_java::CallPattern;
use std::sync::Arc;

const MAX_OWNERS: usize = 2048;

pub(crate) struct CallOwner {
    pub name: String,
    pub binary: Option<Location>,
}

pub(crate) struct CallMatches {
    pub owners: Vec<CallOwner>,
    pub incomplete: bool,
}

impl Catalog {
    pub(crate) fn call_members(
        &self,
        pattern: &CallPattern<'_>,
        short: Option<&str>,
        budget: &Budget,
    ) -> Result<Arc<CallMatches>> {
        budget.check()?;
        if let Some(names) = self.call_names.get(pattern.spelling(), short) {
            return Ok(names);
        }
        let query = pattern.member().trim_matches('*');
        let mut hits = BTreeSet::new();
        let mut limited = false;
        let short_owner = |class: &str| short.is_some_and(|s| class.rsplit('.').next() == Some(s));
        let accepts = |class: &str| short_owner(class) || pattern.matches_owner(class);
        // Any letter can be followed by a new word or number. Only a
        // literal in the final wildcard pass is mandatory in the member.
        let anchor = query
            .rsplit('*')
            .next()
            .unwrap_or(query)
            .trim()
            .bytes()
            .next()
            .filter(u8::is_ascii_alphanumeric);
        // Qualified requests can reject an SDK owner using its archive path
        // before decompressing the class. Use the same full and short-owner
        // predicate again on cached rows. The member ranking is unchanged.
        let filter = pattern
            .spelling()
            .contains(['.', '#', '$'])
            .then_some(&accepts as &dyn Fn(&str) -> bool);
        let incomplete = self.visit_tables(budget, filter, |root, table, scan| {
            table.navigation(anchor, scan, |entry, members| {
                let Some(class) = self.class_name(root, entry) else {
                    return;
                };
                if !accepts(&class) {
                    return;
                }
                // The independent short-name pass may supply a declaration
                // from a different package. The call resolver checks owner,
                // parameters and inheritance after loading the class.
                let by_short_name = short_owner(&class);
                let rank = members
                    .split('\t')
                    .filter_map(|name| {
                        if by_short_name {
                            pattern.rank_member(name)
                        } else {
                            pattern.rank_in_owner(name, &class)
                        }
                    })
                    .min();
                if let Some(rank) = rank {
                    hits.insert((
                        rank,
                        class,
                        Some(Location {
                            root,
                            entry: entry.into(),
                        }),
                    ));
                    if hits.len() > MAX_OWNERS {
                        limited = true;
                        hits.pop_last();
                    }
                }
            })
        })?;
        for name in &self.standalone {
            budget.check()?;
            if !accepts(name) {
                continue;
            }
            if hits.len() >= MAX_OWNERS {
                limited = true;
                break;
            }
            hits.insert((rivo_java::LocalRank::LAST, name.clone(), None));
        }
        let result = Arc::new(CallMatches {
            owners: hits
                .into_iter()
                .map(|(_, name, binary)| CallOwner { name, binary })
                .collect(),
            incomplete: incomplete || limited,
        });
        budget.check()?;
        self.call_names.insert(pattern.spelling(), short, &result);
        Ok(result)
    }
}
