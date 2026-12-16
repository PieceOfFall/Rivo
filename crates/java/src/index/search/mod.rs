//! Search project declarations by local name and optional owner path.
//! Ranking is independent of hash iteration, source discovery and cache state.
mod calls;
pub use calls::CallPattern;
pub(crate) use calls::{MAX_HITS, owner_weight};
mod pattern;
mod prefilter;
mod ranking;
use crate::{Resolver, Snapshot, SymbolId};
use anyhow::{Result, ensure};
use pattern::Pattern;
pub(super) use prefilter::Declarations;
use ranking::{Name, Ranking, owner_distance};
use rivo_core::{Budget, Search, search_result};
use serde_json::{Value, json};

struct Spanning<'a> {
    owner: Pattern<'a>,
    suffix: Pattern<'a>,
    qualified: bool,
}

struct Query<'a> {
    head: Vec<Pattern<'a>>,
    tail: Pattern<'a>,
    collapse: bool,
    split_owner: bool,
    required: u64,
    across: Option<Spanning<'a>>,
}
impl<'a> Query<'a> {
    fn parse(q: &'a str, strict: bool) -> Result<Self> {
        let collapse = strict && !q.contains('.');
        let mut tokens = q.split(['.', '#']);
        let last = tokens.next_back().unwrap_or_default();
        let mut head = tokens
            .take(65)
            .map(|qualifier| {
                if strict && qualifier.ends_with('*') && qualifier != "*" && !last.starts_with('*')
                {
                    return Pattern::new("");
                }
                Pattern::new(qualifier)
            })
            .collect::<Vec<_>>();
        ensure!(head.len() <= 64, "Too many symbol qualifiers");
        let mut suffix = last;
        if strict
            && let Some((owner, remaining)) = last.rsplit_once('*')
            && remaining.chars().count() == 1
            && !owner.trim_matches('*').is_empty()
        {
            head.push(Pattern::new(owner.trim_matches('*')));
            suffix = remaining;
        }
        // A wildcard may span the separator between an owner and the
        // last name. The suffix must itself be a valid name match.
        let across = suffix
            .trim_end_matches('*')
            .rsplit_once('*')
            .and_then(|(left, right)| {
                let left = left.trim_matches('*');
                (!left.is_empty() && right.chars().nth(1).is_some()).then(|| Spanning {
                    owner: Pattern::new(left),
                    suffix: Pattern::new(right),
                    // A terminal acronym may be a plain substring. A
                    // trailing star requests another word transition.
                    qualified: suffix.ends_with('*') || !right.chars().all(char::is_uppercase),
                })
            });
        // For a wildcard spanning an owner, only the portion after the
        // last star must be present in the local name.
        let required = if let Some(parts) = &across {
            prefilter::mask(parts.suffix.raw)
        } else {
            prefilter::mask(suffix)
        };
        Ok(Self {
            required,
            split_owner: suffix != last,
            across,
            head,
            tail: Pattern::new(suffix),
            collapse,
        })
    }
    fn matches_owner(&self, index: &Snapshot, id: SymbolId, extra: Option<&Pattern<'_>>) -> bool {
        if self.head.is_empty() && extra.is_none() {
            return true;
        }
        let fqn = index.fqn(id);
        let mut parts = fqn.split('.');
        parts.next_back();
        let is_type = index.symbol(id).kind.is_type();
        self.head
            .iter()
            .chain(extra)
            .all(|term| parts.any(|s| term.owner(s, is_type)))
    }
}

impl Snapshot {
    pub fn search(&self, req: &Search, budget: &Budget) -> Result<Value> {
        let cap = req.cap()?;
        let scope = req.scope()?;
        let query = Query::parse(
            if req.idea_compat {
                &req.q
            } else {
                req.q.trim()
            },
            req.idea_compat,
        )?;
        let resolver = Resolver::new(self);
        let ranking = Ranking::new(query.tail.raw, !query.head.is_empty());
        let mut hits = Vec::new();
        let mut examined = 0usize;
        for (i, (name, ids, entry)) in self.by_name.iter().enumerate() {
            if i % 512 == 0 {
                budget.check()?
            }
            if entry.is_some_and(|e| !e.contains(query.required)) {
                continue;
            }
            let direct = query.tail.rank_in(name, !query.head.is_empty());
            let (score, extra) = if let Some(parts) = &query.across {
                let Some(last) = parts.suffix.rank_in(name, parts.qualified) else {
                    continue;
                };
                direct.map_or((last.saturating_add(1), Some(&parts.owner)), |score| {
                    (score, None)
                })
            } else if let Some(score) = direct {
                (score, None)
            } else {
                continue;
            };
            let preference = ranking.quality(name, score);
            for &id in ids {
                examined += 1;
                if examined.is_multiple_of(512) {
                    budget.check()?
                }
                if !scope.matches(self.path(id.file)) || !query.matches_owner(self, id, extra) {
                    continue;
                }
                if query.collapse
                    && resolver.has_matching_override_base(id, |base| {
                        scope.matches(self.path(base.file)) && query.matches_owner(self, base, None)
                    })
                {
                    continue;
                }
                let kind = self.symbol(id).kind;
                let (indirect, distance) = if let Some(term) = query.head.last()
                    && let Some(local) = self.symbol(id).owner
                {
                    let owner = &self.unit(id.file).symbols[local as usize];
                    (
                        query.split_owner && !term.owner(&owner.name, false),
                        owner_distance(
                            &owner.name,
                            term.raw,
                            query.tail.raw,
                            query.head.len() == 1,
                            score == 0,
                        ),
                    )
                } else {
                    (false, 0)
                };
                hits.push((
                    !kind.is_type(),
                    preference,
                    indirect,
                    Name(name),
                    distance,
                    id,
                ));
                // A broad wildcard must not retain the entire symbol table.
                if hits.len() >= 2 * (cap + 1) {
                    hits.select_nth_unstable(cap);
                    hits.truncate(cap + 1);
                }
            }
        }
        hits.sort_unstable();
        hits.truncate(cap + 1);
        let items = hits
            .into_iter()
            .map(|(_, _, _, _, _, id)| {
                let s = self.symbol(id);
                let mut pos = json!(s.declaration);
                pos["filePath"] = self.path(id.file).into();
                pos
            })
            .collect();
        Ok(search_result(items, cap, None))
    }
}
