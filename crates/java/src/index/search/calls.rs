//! Java call hierarchy navigation. Local, archive and project candidates
//! share the same pattern, independently of Java invocation binding.
use super::ordering;
mod window;
use super::{
    Query, SymbolRank,
    contributors::Contributors,
    matcher::Matcher,
    pattern::{LocalRank, Model},
};
use crate::{Resolver, Snapshot, SymbolId};
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::Kind;
use std::cmp::Reverse;
use window::{Entry, Window};

pub(crate) const MAX_HITS: usize = 500;

pub struct CallPattern<'a> {
    spelling: &'a str,
    query: Query<'a>,
    class: Option<Query<'a>>,
    owner: Option<Matcher>,
}

impl<'a> CallPattern<'a> {
    pub const LIMIT: usize = MAX_HITS;

    pub fn new(name: &'a str) -> Result<Self> {
        let query = Query::new(name)?;
        let owner = name
            .rsplit_once(['.', '#', '$'])
            .map(|(path, _)| Matcher::new(&format!("*{}.", path.replace(['.', '#', '$'], ".*"))));
        Ok(Self {
            spelling: name,
            class: name
                .contains(['@', '#'])
                .then(|| Query::compile(name, Model::Class, false))
                .transpose()?,
            query,
            owner,
        })
    }

    pub fn spelling(&self) -> &'a str {
        self.spelling
    }

    pub fn member(&self) -> &'a str {
        self.query.member
    }

    pub fn matches_owner(&self, owner: &str) -> bool {
        self.owner
            .as_ref()
            .is_none_or(|m| m.evaluate(&format!("{owner}.")).is_some())
    }

    pub fn rank_in_owner(&self, name: &str, owner: &str) -> Option<LocalRank> {
        let rank = self.rank_member(name)?;
        self.query.path(&format!("{owner}.{name}"), false)?;
        Some(rank)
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

    pub fn rank_member(&self, method: &str) -> Option<LocalRank> {
        let required = self.query.required;
        if method.is_ascii() && super::prefilter::mask(method) & required != required {
            return None;
        }
        self.query.local(method)
    }

    pub(crate) fn find(
        &self,
        resolver: &Resolver<'_>,
        budget: &Budget,
        member_slots: usize,
        archive_types: &[String],
    ) -> Result<Vec<SymbolId>> {
        let mut classes = Window::default();
        let mut members = Window::default();
        let db = resolver.db;
        let mut visit = |query: &Query<'_>, model: Option<Model>| -> Result<()> {
            let contributors = Contributors::project(db, query, budget)?;
            contributors.visit(query, db, budget, |name, local, id| {
                let kind = db.symbol(id).kind;
                let ty = kind.is_type();
                if ty {
                    if db.path(id.file).contains("!/") || !db.navigable_type(query, id) {
                        return;
                    }
                } else if model == Some(Model::Class)
                    || member_slots == 0
                    || !matches!(kind, Kind::Method | Kind::Field | Kind::Constant)
                    || (!self.spelling.contains('.')
                        && resolver.has_navigation_super(
                            id,
                            |_| true,
                            |fqn| query.member_matches(fqn),
                        ))
                {
                    return;
                }
                let Some((fqn, path)) = query.navigation_item(db, id) else {
                    return;
                };
                if model != Some(Model::Symbol) && ty {
                    classes.insert(Entry {
                        rank: SymbolRank::new(
                            Model::Class,
                            local,
                            name,
                            path,
                            fqn.clone(),
                            true,
                            true,
                        ),
                        target: Some(id),
                    });
                }
                if model != Some(Model::Class) {
                    let file = db.path(id.file);
                    let mut rank = SymbolRank::new(
                        Model::Symbol,
                        local,
                        name,
                        path,
                        fqn,
                        ty,
                        !file.contains("!/"),
                    );
                    if file.ends_with(".class")
                        && db
                            .unit(id.file)
                            .binary_method(id.local)
                            .is_none_or(|m| m.source.is_none())
                    {
                        rank = rank.binary();
                    }
                    members.insert(Entry {
                        rank,
                        target: Some(id),
                    });
                }
            })
        };
        // For patterns without model-specific markup both providers can
        // enumerate the same name index in a single pass.
        if let Some(class) = &self.class {
            visit(class, Some(Model::Class))?;
            visit(&self.query, Some(Model::Symbol))?;
        } else {
            visit(&self.query, None)?;
        }
        // Compiled types cannot supply light constructors. They can take
        // positions between methods even when their bodies were never read.
        for name in archive_types {
            if let Some(local) = self.query.local(name) {
                members.insert(Entry {
                    rank: SymbolRank::new(
                        Model::Symbol,
                        local,
                        name,
                        (true, Reverse(0)),
                        String::new(),
                        true,
                        false,
                    ),
                    target: None,
                });
            }
        }
        let slots = member_slots.min(MAX_HITS - classes.size());
        let mut ids = classes
            .select(MAX_HITS)
            .map(|(_, id)| id)
            .collect::<Vec<_>>();
        let mut choices = members.select(slots).collect::<Vec<_>>();
        ordering::break_ties(db, &mut choices, budget, |(rank, id)| {
            (rank.local, db.symbol(*id).name.as_str(), *id)
        })?;
        ids.extend(choices.into_iter().map(|(_, id)| id));
        Ok(ids)
    }
}
