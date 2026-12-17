//! Compile the request once for project, library and SDK indexes.
//! Symbol positions are consumed only after the two models have ranked
//! their declarations, so a small page can begin with an attached source.
mod archive;
mod page;
use super::{
    Budget, LocalRank, Query, Resolver, Result, Snapshot,
    contributors::Contributors,
    ordering,
    pattern::{Model, PathRank},
    prefilter,
};
use crate::SymbolId;
use archive::Literal;
pub use page::{SymbolPage, SymbolRank};
use rivo_core::Search;
use rivo_syntax::Kind;
use serde_json::Value;
use std::collections::HashSet;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Hit {
    rank: SymbolRank,
    id: SymbolId,
}

pub struct SymbolSearch<'a> {
    request: &'a Search,
    literal: Option<Literal<'a>>,
    class: Option<Query<'a>>,
    symbol: Query<'a>,
}

impl<'a> SymbolSearch<'a> {
    pub fn new(request: &'a Search) -> Result<Self> {
        request.cap()?;
        let strict = request.idea_compat;
        let raw = if strict { &request.q } else { request.q.trim() };
        let class = raw
            .contains(['@', '#'])
            .then(|| Query::compile(raw, Model::Class, !strict))
            .transpose()?;
        Ok(Self {
            request,
            literal: if request.include_external && !strict {
                Literal::new(raw)
            } else {
                None
            },
            class,
            symbol: Query::compile(raw, Model::Symbol, !strict)?,
        })
    }

    pub fn qualified(&self) -> bool {
        self.symbol.qualified()
    }

    pub fn collapse_overrides(&self) -> bool {
        self.request.idea_compat && !self.request.q.contains('.')
    }

    /// A conservative filter for archive entries. Non-ASCII keys can
    /// match via transliteration or keyboard layout and always pass here.
    pub fn member_anchor(&self) -> Option<u8> {
        let bits = self.symbol.required & ((1 << 26) - 1);
        (bits != 0).then(|| b'a' + bits.trailing_zeros() as u8)
    }

    fn indexed_name(query: &Query<'_>, name: &str) -> Option<LocalRank> {
        if query.required != 0
            && name.is_ascii()
            && prefilter::mask(name) & query.required != query.required
        {
            return None;
        }
        query.local(name)
    }

    pub fn type_name(&self, name: &str) -> Option<LocalRank> {
        if let Some(terms) = &self.literal {
            return terms.local(name);
        }
        Self::indexed_name(self.class.as_ref().unwrap_or(&self.symbol), name)
    }

    pub fn type_match(
        &self,
        name: &str,
        fqn: &str,
        jvm_short: Option<&str>,
        annotation: bool,
    ) -> Option<SymbolRank> {
        if let Some(terms) = &self.literal {
            return terms.class(name, fqn);
        }
        let query = self.class.as_ref().unwrap_or(&self.symbol);
        let local = Self::indexed_name(query, name)?;
        if !query.accepts_type(annotation, || jvm_short.map(str::to_owned)) {
            return None;
        }
        let path = query.path(fqn, true)?;
        Some(SymbolRank::new(
            Model::Class,
            local,
            name,
            path,
            fqn.to_owned(),
            true,
            false,
        ))
    }

    pub fn accepts_member_owner(&self, owner: &str, name: &str) -> bool {
        self.symbol.member_matches(&format!("{owner}.{name}"))
    }

    pub fn member_name(&self, name: &str) -> Option<LocalRank> {
        if let Some(terms) = &self.literal {
            return terms.local(name);
        }
        Self::indexed_name(&self.symbol, name)
    }

    pub fn member_match(&self, name: &str, local: LocalRank, fqn: String) -> Option<SymbolRank> {
        if let Some(terms) = &self.literal {
            return terms.member(local, &fqn);
        }
        let path = self.symbol.path(&fqn, false)?;
        Some(SymbolRank::new(
            Model::Symbol,
            local,
            name,
            path,
            format!("of {fqn}"),
            false,
            false,
        ))
    }

    pub fn project(&self, resolver: &Resolver<'_>, budget: &Budget) -> Result<SymbolPage> {
        let db = resolver.db;
        let req = self.request;
        let scope = req.scope()?;
        let mut page = SymbolPage::new(req.cap()?, req.idea_compat);
        let take = page.capacity();
        let collapse = self.collapse_overrides();
        let mut hits = Vec::new();
        let mut collect = |query: &Query<'_>, model: Option<Model>| -> Result<()> {
            let contributors = Contributors::project(db, query, budget)?;
            contributors.visit(query, db, budget, |name, local, id| {
                let kind = db.symbol(id).kind;
                let is_type = kind.is_type();
                if !scope.matches(db.path(id.file))
                    || (!is_type && model == Some(Model::Class))
                    || (is_type && !db.navigable_type(query, id))
                    || (req.idea_compat && kind == Kind::Constructor)
                {
                    return;
                }
                let Some((qualified, path)) = query.navigation_item(db, id) else {
                    return;
                };
                if collapse
                    && resolver.has_navigation_super(
                        id,
                        |base| scope.matches(db.path(base.file)),
                        |fqn| query.member_matches(fqn),
                    )
                {
                    return;
                }
                let model = model.unwrap_or(if is_type { Model::Class } else { Model::Symbol });
                let rank = SymbolRank::new(model, local, name, path, qualified, is_type, true);
                hits.push(Hit { rank, id });
                if hits.len() >= 2 * take + 64 {
                    hits.sort_unstable();
                    let mut seen = HashSet::new();
                    hits.retain(|h| seen.insert(h.id));
                    hits.truncate(take);
                }
            })
        };
        if let Some(class) = &self.class {
            collect(class, Some(Model::Class))?;
            collect(&self.symbol, Some(Model::Symbol))?;
        } else {
            collect(&self.symbol, None)?;
        }
        hits.sort_unstable();
        ordering::break_ties(db, &mut hits, budget, |hit| {
            (hit.rank.local, db.symbol(hit.id).name.as_str(), hit.id)
        })?;
        for Hit { rank, id } in hits {
            page.insert(
                rank,
                db.path(id.file).to_owned(),
                Some(db.symbol(id).declaration),
            );
        }
        Ok(page)
    }
}

impl Snapshot {
    pub fn search(&self, req: &Search, budget: &Budget) -> Result<Value> {
        Ok(SymbolSearch::new(req)?
            .project(&Resolver::new(self), budget)?
            .finish(None))
    }
}
