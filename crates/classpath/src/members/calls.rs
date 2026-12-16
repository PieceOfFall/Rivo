//! Keep the full binary owner while checking a query. Only then follow
//! its source attachment, which may be shared by many nested declarations.
mod cache;
use super::{BTreeSet, Budget, Catalog, Result};
pub(crate) use cache::CallNames;
use rivo_java::CallPattern;
use std::sync::Arc;

const MAX_OWNERS: usize = 2048;

pub(crate) struct CallMatches {
    pub names: Vec<String>,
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
        let accepts = |class: &str| {
            pattern.matches_owner(class)
                || short.is_some_and(|s| class.rsplit('.').next() == Some(s))
        };
        // openCL can match openCartLater. Only its leading literal is
        // a safe substring filter for the member table.
        let end = query
            .char_indices()
            .skip(1)
            .find(|(_, c)| c.is_uppercase() || c.is_whitespace() || *c == '*')
            .map_or(query.len(), |(at, _)| at);
        let lower = if pattern.may_skip_letters() {
            query.chars().take(1).flat_map(char::to_lowercase).collect()
        } else {
            query[..end].to_lowercase()
        };
        let incomplete = self.visit_tables(budget, |root, table, scan| {
            table.search(&lower, scan, |entry, members| {
                let Some(class) = self.class_name(root, entry) else {
                    return;
                };
                if !accepts(&class) {
                    return;
                }
                let rank = members
                    .split('\t')
                    .filter_map(|name| pattern.rank_in_owner(name, &class))
                    .min();
                if let Some(rank) = rank {
                    hits.insert((rank, class));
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
            hits.insert(((u8::MAX, 0), name.clone()));
        }
        let result = Arc::new(CallMatches {
            names: hits.into_iter().map(|(_, name)| name).collect(),
            incomplete: incomplete || limited,
        });
        budget.check()?;
        self.call_names.insert(pattern.spelling(), short, &result);
        Ok(result)
    }
}
