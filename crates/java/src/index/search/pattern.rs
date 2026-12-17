//! Compile the plan once per provider. Ranking uses the first round to
//! accept a name. Eligibility for item lookup depends on the last round.
mod model;
use super::{
    matcher::{Found, Matcher},
    prefilter,
    ranking::compare,
};
use anyhow::{Result, ensure};
pub(super) use model::Model;
use model::{decorate, exact_suffix};
use std::cmp::Reverse;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct LocalRank {
    round: usize,
    different_input: bool,
    different_pattern: bool,
    score: Reverse<i32>,
}

impl LocalRank {
    pub(super) fn literal(quality: u8) -> Self {
        Self {
            round: 0,
            different_input: quality > 0,
            different_pattern: quality > 1,
            score: Reverse(-i32::from(quality)),
        }
    }

    pub const LAST: Self = Self {
        round: usize::MAX,
        different_input: true,
        different_pattern: true,
        score: Reverse(i32::MIN),
    };
}

pub(super) type PathRank = (bool, Reverse<i32>);

struct Round {
    comparison: String,
    first: Option<Matcher>,
    local: Matcher,
}

impl Round {
    fn new(comparison: String, local: String) -> Self {
        Self {
            first: (comparison != local).then(|| Matcher::new(&comparison)),
            comparison,
            local: Matcher::new(&local),
        }
    }

    fn evaluate(&self, name: &str, enhanced: bool) -> Option<Found> {
        self.first
            .as_ref()
            .and_then(|m| m.find(name, enhanced))
            .or_else(|| self.local.find(name, enhanced))
    }
}

pub(super) struct Query<'a> {
    model: Model,
    raw: &'a str,
    pub(super) member: &'a str,
    pub(super) required: u64,
    rounds: Vec<Round>,
    full: Matcher,
    fallback: Option<Matcher>,
    exact: Option<String>,
    java: Option<Matcher>,
    inner: Option<Matcher>,
    enhanced: bool,
}

impl<'a> Query<'a> {
    pub(super) fn new(raw: &'a str) -> Result<Self> {
        Self::compile(raw, Model::Symbol, false)
    }

    pub(super) fn compile(input: &'a str, model: Model, enhanced: bool) -> Result<Self> {
        ensure!(input.len() <= 8192, "Symbol name is too long");
        ensure!(
            input.matches(model.separators()).count() <= 64,
            "Too many symbol qualifiers"
        );
        let raw = model.strip(input);
        let member = model.short(raw);
        let transformed = model.strip(raw);
        let qualified = model.strip(transformed);
        let comparison = decorate(model.strip(qualified));
        let local = model.strip(model.short(transformed));
        let mut rounds = Vec::new();
        if !raw.trim().is_empty() && !comparison.is_empty() {
            rounds.push(Round::new(comparison, decorate(local)));
            for (i, _) in qualified.match_indices('*') {
                if i != 0 && i + 1 < qualified.len() {
                    ensure!(rounds.len() <= 100, "Too many symbol wildcards");
                    let pattern = decorate(model.strip(&qualified[i + 1..]));
                    rounds.push(Round::new(pattern.clone(), pattern));
                }
            }
        }
        // A wildcard can cross a separator. The first round can also
        // admit names missing from the last round's spelling list.
        let required = if rounds.len() > 1 {
            0
        } else {
            prefilter::mask(local) & prefilter::mask(model.strip(qualified))
        };
        let java = raw.contains(['#', '.', '$']).then(|| {
            // In the provider these are successive replacements. A '#'
            // produces a dot which participates in the second replacement.
            let normalized = raw.replace('#', ".*").replace(['.', '$'], ".*");
            Matcher::new(&format!("*{normalized}"))
        });
        let inner = inner_class_pattern(raw);
        Ok(Self {
            model,
            raw,
            member,
            required,
            rounds,
            enhanced,
            full: Matcher::new(&model.full(transformed)),
            fallback: (transformed != qualified).then(|| Matcher::new(&model.full(qualified))),
            exact: model.exact(raw, qualified),
            java,
            inner,
        })
    }

    pub(super) fn qualified(&self) -> bool {
        self.java.is_some()
    }

    pub(super) fn multiple_rounds(&self) -> bool {
        self.rounds.len() > 1
    }

    pub(super) fn last_accepts(&self, name: &str) -> bool {
        self.rounds
            .last()
            .is_some_and(|round| round.evaluate(name, self.enhanced).is_some())
    }

    pub(super) fn first_rank(&self, name: &str) -> Option<LocalRank> {
        self.rounds.iter().enumerate().find_map(|(round, matches)| {
            let found = matches.evaluate(name, self.enhanced)?;
            let bonus = if found.leading && !self.raw.starts_with('*') {
                10_000
            } else {
                0
            };
            Some(LocalRank {
                round,
                different_input: !compare(self.raw, name).is_eq(),
                different_pattern: !compare(&matches.comparison, name).is_eq(),
                score: Reverse(found.degree.saturating_add(bonus)),
            })
        })
    }

    // A single name outside an index cannot contribute a hash collision.
    pub(super) fn local(&self, name: &str) -> Option<LocalRank> {
        if self.multiple_rounds() && !self.last_accepts(name) {
            return None;
        }
        self.first_rank(name)
    }

    pub(super) fn member_matches(&self, fqn: &str) -> bool {
        self.java
            .as_ref()
            .is_none_or(|m| m.find(fqn, self.enhanced).is_some())
    }

    pub(super) fn accepts_type(
        &self,
        annotation: bool,
        nested_name: impl FnOnce() -> Option<String>,
    ) -> bool {
        (!self.member.starts_with('@') || annotation)
            && self.inner.as_ref().is_none_or(|m| {
                nested_name().is_some_and(|jvm| m.find(&jvm, self.enhanced).is_some())
            })
    }

    /// Java's qualified-name filter uses the actual declaring class. The
    /// symbol model ranks a different string supplied by its presentation.
    /// A local class has only a simple name. An anonymous class has neither.
    pub(super) fn navigation_item(
        &self,
        db: &super::Snapshot,
        id: crate::SymbolId,
    ) -> Option<(String, PathRank)> {
        let symbol = db.symbol(id);
        if !self.enhanced
            && !symbol.kind.is_type()
            && db.unit(id.file).lang == rivo_syntax::Lang::Java
            && !db.has_callable_name(id)
        {
            if self.qualified() {
                return None;
            }
            let owner = db.owner_type(id).map(|owner| db.symbol(owner));
            let full = match owner.filter(|class| !class.is_anonymous()) {
                Some(class) => format!("of {}.{}", class.name, symbol.name),
                None => format!("null.{}", symbol.name),
            };
            let rank = self.display_path(&full)?;
            return Some((full, rank));
        }
        let mut fqn = db.fqn(id);
        if !symbol.kind.is_type() {
            if !self.member_matches(&fqn) {
                return None;
            }
            fqn.insert_str(0, "of ");
        }
        let rank = self.display_path(&fqn)?;
        Some((fqn, rank))
    }

    pub(super) fn path(&self, fqn: &str, is_type: bool) -> Option<PathRank> {
        if !is_type && !self.member_matches(fqn) {
            return None;
        }
        if is_type {
            self.display_path(fqn)
        } else {
            self.display_path(&format!("of {fqn}"))
        }
    }

    fn display_path(&self, full: &str) -> Option<PathRank> {
        let path = full.replace(self.model.separators(), "\0");
        let result = self
            .full
            .find(&path, self.enhanced)
            .or_else(|| self.fallback.as_ref()?.find(&path, self.enhanced))?;
        let exact = self
            .exact
            .as_ref()
            .is_some_and(|suffix| exact_suffix(suffix, &path));
        Some((!exact, Reverse(result.degree)))
    }
}

fn inner_class_pattern(raw: &str) -> Option<Matcher> {
    let short = raw.rsplit('.').next()?;
    let (head, tail) = short.split_once('$')?;
    // ChooseByNamePopup strips chains of numeric anonymous-class suffixes
    // after a nonempty ASCII word. Named nested classes retain '$'.
    if !head.is_empty()
        && head.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && (tail.is_empty()
            || tail
                .strip_suffix('$')
                .unwrap_or(tail)
                .split('$')
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
    {
        return None;
    }
    Some(Matcher::new(&format!("*{short}")))
}
