//! Read-only IDEA call hierarchy lookup. Prefer the requested signature,
//! retaining presentation whitespace until the parameter-free fallback.
mod anonymous;
mod constructors;
use super::{Resolver, Snapshot, SymbolId};
use crate::{
    CallPattern,
    index::{MAX_HITS, owner_weight},
};
use anyhow::{Result, ensure};
use constructors::TypeLookup;
use rivo_core::Budget;
use rivo_syntax::Kind;
use std::collections::HashSet;

impl Resolver<'_> {
    pub(crate) fn inherited_call_member(&self, id: SymbolId) -> bool {
        self.db.symbol(id).annotated("Override").is_some()
            || !self.overridden_contracts(id).is_empty()
    }
}

pub struct CallQuery<'a> {
    raw: &'a str,
    path: String,
    parameters: Option<&'a str>,
}

impl<'a> CallQuery<'a> {
    pub fn new(query: &'a str) -> Result<Self> {
        let raw = query.trim();
        ensure!(!raw.is_empty(), "symbolFqn must not be blank");
        ensure!(raw.len() <= 8192, "Callable name is too long");
        let (path, parameters) = match raw.find('(') {
            Some(at) => (&raw[..at], Some(&raw[at..])),
            None => (raw, None),
        };
        Ok(Self {
            raw,
            path: path.replace('#', "."),
            parameters,
        })
    }

    pub fn name(&self) -> &str {
        &self.path
    }

    pub fn owner(&self) -> Option<&str> {
        self.path.rsplit_once('.').map(|(owner, _)| owner)
    }

    pub fn member(&self) -> &str {
        self.path.rsplit('.').next().unwrap_or_default()
    }

    pub fn short_owner(&self) -> Option<&str> {
        self.owner()?.rsplit('.').next()
    }

    fn matches_parameters(&self, resolver: &Resolver<'_>, id: SymbolId) -> bool {
        let Some(params) = self.parameters else {
            return true;
        };
        let db = resolver.db;
        if db.display_signature(id, true).strip_prefix(self.member()) == Some(params) {
            return true;
        }
        if self.owner().is_none() || (!params.contains('.') && db.symbol(id).params.len() <= 7) {
            return false;
        }
        Self::canonical_parameters(resolver, id, params)
    }

    fn canonical_parameters(resolver: &Resolver<'_>, id: SymbolId, params: &str) -> bool {
        let sym = resolver.db.symbol(id);
        let types = sym
            .params
            .iter()
            .map(|p| {
                let ty = resolver.ty(id.file, sym.owner, &p.ty, &Default::default());
                let mut name = ty.display();
                if !ty.name.contains('.')
                    && rivo_java_se::is_platform_type(&format!("java.lang.{}", ty.name))
                {
                    name.insert_str(0, "java.lang.");
                }
                name
            })
            .collect::<Vec<_>>();
        params == format!("({})", types.join(", "))
    }

    /// Only a short-name collision needs the independent symbol window.
    /// Avoid constructing patterns or indexing archives on a project hit.
    pub fn direct(
        &self,
        db: &Snapshot,
        budget: &Budget,
        short_search: impl Fn() -> Result<bool>,
    ) -> Result<Option<SymbolId>> {
        self.direct_in(&Resolver::new(db), budget, short_search)
    }

    pub fn direct_in(
        &self,
        resolver: &Resolver<'_>,
        budget: &Budget,
        short_search: impl Fn() -> Result<bool>,
    ) -> Result<Option<SymbolId>> {
        let db = resolver.db;
        let member = self.member();
        let mut pattern = None;
        let mut choices = Vec::new();
        let mut anonymous = None;
        match self.type_lookup(db, budget)? {
            TypeLookup::Exact(ids) => return self.resolve(db, ids.into_iter()).map(Some),
            TypeLookup::Search(_) => return Ok(None),
            TypeLookup::Ordinary => {}
        }
        for (idx, &id) in db.named(member).iter().enumerate() {
            if idx % 256 == 0 {
                budget.check()?;
            }
            let symbol = db.symbol(id);
            if symbol.kind != Kind::Method {
                continue;
            }
            if !db.has_callable_name(id) {
                let Some(class) = db.anonymous_method(id) else {
                    continue;
                };
                if let Some(owner) = self.owner() {
                    if self.matches_anonymous(resolver, id, class, owner) {
                        let exact = self.matches_parameters(resolver, id);
                        if anonymous.is_none() || (exact && !matches!(anonymous, Some((true, _)))) {
                            anonymous = Some((exact, id));
                        }
                    }
                    continue;
                }
            }
            let fqn = db.fqn(id);
            let owner = fqn.rsplit_once('.').map_or("", |(owner, _)| owner);
            if self
                .short_owner()
                .is_some_and(|s| owner.rsplit('.').next() != Some(s))
                || !self.matches_parameters(resolver, id)
            {
                continue;
            }
            let preferred = self.owner().is_some_and(|q| {
                owner == q || owner.strip_suffix(q).is_some_and(|p| p.ends_with('.'))
            });
            let qualified = if preferred || self.owner().is_none() {
                preferred
            } else {
                let matcher = match &pattern {
                    Some(p) => p,
                    None => pattern.insert(CallPattern::new(self.name())?),
                };
                matcher.matches_owner(owner)
            };
            if !qualified
                && ((self.owner().is_some() && !short_search()?)
                    || resolver.inherited_call_member(id))
            {
                continue;
            }
            let distance = if qualified {
                // java.lang is implicit for an unqualified class name.
                let visible = owner
                    .strip_prefix("java.lang.")
                    .filter(|&name| !name.contains('.') && self.owner() == Some(name))
                    .unwrap_or(owner);
                owner_weight(visible)
            } else {
                0
            };
            choices.push((!preferred, !qualified, distance, owner.to_owned(), id));
            if choices.len() == MAX_HITS * 2 {
                choices.select_nth_unstable(MAX_HITS);
                choices.truncate(MAX_HITS);
            }
        }
        if choices.is_empty() {
            return Ok(anonymous.map(|(_, id)| id));
        }
        if let [(_, _, _, _, id)] = choices.as_slice() {
            return Ok(Some(*id));
        }
        choices.sort_unstable();
        self.resolve(db, choices.into_iter().map(|(_, _, _, _, id)| id))
            .map(Some)
    }

    pub fn no_match<T>(&self) -> Result<T> {
        super::no_callable(self.raw)
    }

    pub fn fallback(&self, db: &Snapshot, budget: &Budget) -> Result<SymbolId> {
        self.fallback_in(&Resolver::new(db), budget)
    }

    pub fn fallback_in(&self, resolver: &Resolver<'_>, budget: &Budget) -> Result<SymbolId> {
        self.fallback_with_limit(resolver, budget, MAX_HITS)
    }

    /// Unqualified type hits share the chooser with member matches.
    /// Keep the type hits even when they leave no room for methods.
    pub fn fallback_with_limit(
        &self,
        resolver: &Resolver<'_>,
        budget: &Budget,
        member_slots: usize,
    ) -> Result<SymbolId> {
        let db = resolver.db;
        let name = self.path.replace('$', ".");
        let mut matches = CallPattern::new(&name)?.find(resolver, budget, member_slots)?;
        // Class hits in the project precede fuzzy member hits for a type
        // query. Other name searches keep the normal method ranking.
        if db
            .types_named(self.name())
            .iter()
            .any(|ty| !db.path(ty.file).contains("!/"))
        {
            matches.sort_by_key(|id| {
                !db.symbol(*id).kind.is_type() || db.path(id.file).contains("!/")
            });
        }
        if let TypeLookup::Search(mut ctors) = self.type_lookup(db, budget)? {
            // Only the first declaration is available from the class
            // provider. Remaining overloads follow the member candidates.
            let rest = ctors.split_off(1);
            return self.resolve(db, ctors.into_iter().chain(matches).chain(rest));
        }
        self.resolve(db, matches.into_iter())
    }

    fn resolve(&self, db: &Snapshot, ids: impl Iterator<Item = SymbolId>) -> Result<SymbolId> {
        let resolver = Resolver::new(db);
        let mut unique = HashSet::new();
        // Non-public classes can occur as both a separate class file and
        // a sibling in a source file. Distinguish java.sql.Date from
        // java.util.Date even when both parameters render as Date.
        let ids = ids
            .filter(|id| {
                unique.insert((
                    db.fqn(db.call_identity(*id, true)),
                    resolver.call_parameters(*id),
                ))
            })
            .take(MAX_HITS)
            .collect::<Vec<_>>();
        db.select_call_target(self.raw, &ids, true)
    }
}
