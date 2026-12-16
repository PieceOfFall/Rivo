//! Strict hierarchy navigation. These abbreviations are never used for
//! binding source invocations, resolving usages or authorizing an edit.
mod words;
use super::{Name, Pattern, Query, Ranking, pattern::word_start};
use crate::{Resolver, Snapshot, SymbolId};
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::Kind;

pub(crate) const MAX_HITS: usize = 500;

// A qualified lowercase pair is a literal fragment. In an unqualified
// lookup both "lc" and "lC" can stand for the initials of loadCart.
fn lowercase_pair(term: &str) -> bool {
    term.len() == 2 && term.bytes().all(|c| c.is_ascii_lowercase())
}

fn contains_pair(name: &str, term: &str) -> bool {
    name.as_bytes()
        .windows(2)
        .any(|w| w.eq_ignore_ascii_case(term.as_bytes()))
}

pub struct CallPattern<'a> {
    spelling: &'a str,
    query: Query<'a>,
    ranking: Ranking<'a>,
    word_search: bool,
}

impl<'a> CallPattern<'a> {
    pub const LIMIT: usize = MAX_HITS;

    pub fn new(name: &'a str) -> Result<Self> {
        let query = Query::parse(name, true)?;
        let ranking = Ranking::new(query.tail.raw, !query.head.is_empty());
        // The bare name chooser accepts initials in any case for pairs.
        // Longer mixed-case names use their internal capitals as boundaries.
        let member = query.tail.raw;
        let word_search = query.head.is_empty()
            && member.chars().nth(1).is_some()
            && member.chars().all(char::is_alphabetic)
            && (member.chars().nth(2).is_none()
                || !member.chars().skip(1).any(char::is_uppercase)
                || member.chars().all(char::is_uppercase));
        Ok(Self {
            word_search,
            spelling: name,
            query,
            ranking,
        })
    }

    pub fn spelling(&self) -> &'a str {
        self.spelling
    }

    pub fn member(&self) -> &'a str {
        self.query.tail.raw
    }

    pub fn matches_owner(&self, owner: &str) -> bool {
        self.owner_path(owner, false)
    }

    fn owner_path(&self, owner: &str, with_tail: bool) -> bool {
        let mut parts = owner.split(['.', '$', '_']);
        self.query.head.iter().all(|term| {
            let exact_pair = lowercase_pair(term.raw);
            parts.any(|s| {
                (exact_pair
                    && s.get(s.len().saturating_sub(term.raw.len())..)
                        .is_some_and(|tail| tail.eq_ignore_ascii_case(term.raw)))
                    || (term.owner(s, false) && (!exact_pair || contains_pair(s, term.raw)))
            })
        }) && (!with_tail || parts.any(|s| self.query.tail.owner(s, false)))
    }

    /// A qualified word may already match a type in the path. In that
    /// case the short-name provider can also return interior fragments
    /// from that type, even when the spelling is lowercase in a method.
    pub fn type_fragment(&self) -> bool {
        !self.query.head.is_empty() && self.member().starts_with(char::is_uppercase)
    }

    /// A word search can jump from any letter to the next initial.
    /// Longer literal prefixes are not safe archive filters.
    pub fn may_skip_letters(&self) -> bool {
        self.word_search || self.type_fragment()
    }

    fn relaxed_rank(&self, name: &str) -> Option<(u8, u8)> {
        if self.type_fragment() && self.query.tail.rank(name).is_some() {
            Some((9, 0))
        } else {
            None
        }
    }

    pub fn rank_in_owner(&self, name: &str, owner: &str) -> Option<(u8, u8)> {
        self.rank_member(name).or_else(|| {
            self.relaxed_rank(name)
                .filter(|_| self.owner_path(owner, true))
        })
    }

    pub fn project_type_count(&self, db: &Snapshot, budget: &Budget) -> Result<usize> {
        let mut count = 0;
        for (idx, (name, _, _)) in db.types.iter().enumerate() {
            if idx % 512 == 0 {
                budget.check()?;
            }
            if self
                .rank_member(name.rsplit('.').next().unwrap_or(name))
                .is_some()
            {
                count += 1;
                if count == MAX_HITS {
                    break;
                }
            }
        }
        Ok(count)
    }

    fn owner_distance(&self, owner: &str) -> usize {
        let Some(head) = self.query.head.last() else {
            return 0;
        };
        let last = owner.rsplit('.').next().unwrap_or_default();
        let suffix = last
            .get(last.len().saturating_sub(head.raw.len())..)
            .is_some_and(|s| s.eq_ignore_ascii_case(head.raw));
        let prefix = last
            .get(..head.raw.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(head.raw));
        owner_weight(owner) * 2 + usize::from(!suffix && !prefix)
    }

    pub fn rank_member(&self, method: &str) -> Option<(u8, u8)> {
        let q = &self.query;
        if method.is_ascii() && super::prefilter::mask(method) & q.required != q.required {
            return None;
        }
        if !self.word_search
            && lowercase_pair(self.member())
            && !contains_pair(method, self.member())
        {
            return None;
        }
        let text = self.member().trim_matches('*');
        let score = q
            .tail
            .rank_call(method, !q.head.is_empty(), self.word_search)?;
        if score == 6
            && !self.word_search
            && text.starts_with(char::is_uppercase)
            && !method.contains(text)
        {
            return None;
        }
        if self.word_search
            && let Some(rank) = words::quality(&q.tail, method, score)
        {
            return Some(rank);
        }
        let (grade, gap) = self.ranking.quality(method, score);
        let at_end = method
            .get(method.len().saturating_sub(text.len())..)
            .is_some_and(|s| s.eq_ignore_ascii_case(text));
        let folded_prefix = method
            .get(..text.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(text));
        Some((
            if score <= 1 {
                score
            } else if folded_prefix {
                grade.min(3)
            } else {
                grade + u8::from(grade >= 4 && !at_end)
            },
            gap,
        ))
    }

    pub(crate) fn find(
        &self,
        resolver: &Resolver<'_>,
        budget: &Budget,
        member_slots: usize,
    ) -> Result<Vec<SymbolId>> {
        let types_first = self.query.head.is_empty();
        let mut hits = Vec::new();
        let mut examined = 0usize;
        let db = resolver.db;
        for (i, (name, ids, entry)) in db.by_name.iter().enumerate() {
            if i % 512 == 0 {
                budget.check()?;
            }
            if entry.is_some_and(|e| !e.contains(self.query.required)) {
                continue;
            }
            let rank = self.rank_member(name);
            let Some(score) = rank.or_else(|| self.relaxed_rank(name)) else {
                continue;
            };
            for &id in ids {
                examined += 1;
                if examined.is_multiple_of(256) {
                    budget.check()?;
                }
                let kind = db.symbol(id).kind;
                if (member_slots == 0 && !kind.is_type())
                    || !matches!(
                        kind,
                        Kind::Method
                            | Kind::Field
                            | Kind::Constant
                            | Kind::Class
                            | Kind::Record
                            | Kind::Enum
                    )
                    || (!db.has_callable_name(id)
                        && (!self.query.head.is_empty() || db.anonymous_method(id).is_none()))
                    || (self.query.head.is_empty()
                        && kind == Kind::Method
                        && resolver.inherited_call_member(id))
                {
                    continue;
                }
                let fqn = db.fqn(id);
                let owner = fqn.rsplit_once('.').map_or("", |(owner, _)| owner);
                if !self.owner_path(owner, rank.is_none())
                    || (kind.is_type()
                        && (db.path(id.file).contains("!/") || db.constructors(id) != [id]))
                {
                    continue;
                }
                hits.push((
                    kind.is_type() != types_first,
                    score,
                    Name(name),
                    self.owner_distance(owner),
                    owner.to_owned(),
                    id,
                ));
                if hits.len() >= MAX_HITS * 2 {
                    hits.select_nth_unstable(MAX_HITS);
                    hits.truncate(MAX_HITS);
                }
            }
        }
        hits.sort_unstable();
        if types_first && member_slots < MAX_HITS {
            let constructors = hits.partition_point(|row| !row.0);
            hits.truncate(constructors + member_slots);
        }
        hits.truncate(MAX_HITS);
        // The symbol chooser spends slots on fields as well as methods.
        // Keep them in ranking, but never select them as callable roots.
        Ok(hits
            .into_iter()
            .map(|(_, _, _, _, _, id)| id)
            .filter(|&id| !matches!(db.symbol(id).kind, Kind::Field | Kind::Constant))
            .collect())
    }
}

pub(crate) fn owner_weight(owner: &str) -> usize {
    let mut last = '\0';
    let mut chars = owner.chars().peekable();
    let mut words = 0;
    while let Some(ch) = chars.next() {
        if ch.is_alphanumeric() && word_start(last, ch, chars.peek().copied()) {
            words += 1;
        }
        last = ch;
    }
    words
}
