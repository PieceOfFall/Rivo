//! Read-only call hierarchy lookup. Ordered PSI occurrences and provider
//! identities are separate sets. A short-name-only hit may win the plain
//! comparison but can never become the fallback on its own.
mod names;
mod providers;
mod variants;

use super::{Resolver, Snapshot, SymbolId};
use crate::{CallPattern, index::MAX_HITS};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_syntax::Kind;
use std::collections::{HashMap, HashSet, hash_map::Entry};

pub struct CallQuery<'a> {
    raw: &'a str,
    spelling: &'a str,
    class_path: String,
    compiled: Option<Vec<Element>>,
}

/// A parameter is a different PSI element from its containing method.
/// Mapping it before this merge can move the method to an earlier slot.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Element {
    Declaration(SymbolId),
    Parameter(SymbolId, usize),
}

impl From<SymbolId> for Element {
    fn from(id: SymbolId) -> Self {
        Self::Declaration(id)
    }
}

#[derive(Default)]
struct Occurrences {
    positions: HashMap<Element, usize>,
    items: Vec<(Element, bool)>,
}

impl Occurrences {
    fn include(&mut self, id: impl Into<Element>, matched_input: bool) {
        let id = id.into();
        match self.positions.entry(id) {
            Entry::Vacant(slot) => {
                slot.insert(self.items.len());
                self.items.push((id, matched_input));
            }
            Entry::Occupied(slot) => self.items[*slot.get()].1 |= matched_input,
        }
    }
}

#[derive(Default)]
struct Alternatives {
    seen: HashSet<String>,
    ids: Vec<SymbolId>,
}

impl Alternatives {
    fn push(&mut self, key: String, id: SymbolId) {
        if self.seen.insert(key) {
            self.ids.push(id);
        }
    }
}

#[derive(Default)]
struct Choices {
    plain: Alternatives,
    fallback: Alternatives,
    plain_from_short: bool,
}

impl Choices {
    fn best(&self) -> &[SymbolId] {
        if self.plain.ids.is_empty() {
            &self.fallback.ids
        } else {
            &self.plain.ids
        }
    }
}

impl<'a> CallQuery<'a> {
    pub fn new(query: &'a str) -> Result<Self> {
        let raw = query.trim();
        ensure!(!raw.is_empty(), "symbolFqn must not be blank");
        ensure!(raw.len() <= 8192, "Callable name is too long");
        let spelling = variants::head(raw);
        Ok(Self {
            raw,
            spelling,
            class_path: spelling.replace('#', "."),
            compiled: None,
        })
    }

    /// Archive loading uses source class names. Provider searches always
    /// use spelling(), so '#' remains distinct from a package separator.
    pub fn name(&self) -> &str {
        &self.class_path
    }

    pub fn spelling(&self) -> &'a str {
        self.spelling
    }

    pub fn owner(&self) -> Option<&str> {
        self.class_path.rsplit_once('.').map(|(owner, _)| owner)
    }

    pub fn descendant_request(&self) -> Option<(&str, &str)> {
        variants::callable(self.raw)
    }

    /// The classpath adapter walked compiled members before mapping them
    /// to the source declarations in this query's append-only snapshot.
    /// An empty scan is meaningful, even when a source file is present.
    pub fn compiled_descendants(&mut self, items: Vec<(SymbolId, Option<usize>)>) {
        self.compiled = Some(
            items
                .into_iter()
                .map(|(id, parameter)| {
                    parameter.map_or(Element::Declaration(id), |index| {
                        Element::Parameter(id, index)
                    })
                })
                .collect(),
        );
    }

    pub fn member(&self) -> &'a str {
        self.spelling.rsplit(['.', '#']).next().unwrap_or_default()
    }

    pub fn short_owner(&self) -> Option<&'a str> {
        self.spelling.rsplit(['.', '#']).nth(1)
    }

    fn short_pattern(&self) -> Option<&str> {
        self.spelling
            .rsplit_once('.')
            .map(|(_, s)| s)
            .filter(|s| !s.trim().is_empty())
    }

    fn collect(
        &self,
        resolver: &Resolver<'_>,
        full: &CallPattern<'_>,
        budget: &Budget,
        member_slots: usize,
        archive_types: &[String],
    ) -> Result<Occurrences> {
        let db = resolver.db;
        let mut found = Occurrences::default();
        for variant in variants::lookup(self.raw) {
            budget.check()?;
            if let Some(id) = resolver.qualified_element(&variant, budget)? {
                found.include(id, true);
            }
        }
        // The full and short pattern each start their own 500-item set.
        // The archive name window only belongs to the unqualified search.
        let qualified = self.owner().is_some();
        let (slots, types) = if qualified {
            (MAX_HITS, &[][..])
        } else {
            (member_slots, archive_types)
        };
        for id in full.find(resolver, budget, slots, types)? {
            found.include(id, true);
        }
        if let Some(short) = self.short_pattern() {
            let scope = if short == self.member() {
                (member_slots, archive_types)
            } else {
                (MAX_HITS, &[][..])
            };
            for id in CallPattern::new(short)?.find(resolver, budget, scope.0, scope.1)? {
                found.include(id, false);
            }
        }
        if let Some((owner, member)) = self.descendant_request() {
            for class in db.type_candidates(owner, budget)? {
                if let Some(elements) = &self.compiled
                    && db.path(class.file).contains("!/")
                {
                    for &element in elements {
                        found.include(element, true);
                    }
                } else {
                    db.descendants(class, member, budget, &mut |id| found.include(id, true))?;
                }
            }
        } else {
            for class in db.type_candidates(self.raw, budget)? {
                found.include(class, true);
            }
        }
        Ok(found)
    }

    fn choices(
        &self,
        resolver: &Resolver<'_>,
        full: &CallPattern<'_>,
        budget: &Budget,
        member_slots: usize,
        archive_types: &[String],
    ) -> Result<Choices> {
        let elements = self.collect(resolver, full, budget, member_slots, archive_types)?;
        let requested = variants::Requested::new(self.raw);
        let mut choices = Choices::default();
        for (element, matched_input) in elements.items {
            budget.check()?;
            let Some(target) = resolver.db.hierarchy_target(element) else {
                continue;
            };
            let (key, plain) = resolver.names(target, &requested);
            if plain {
                choices.plain_from_short |= !matched_input;
                choices.plain.push(key, target);
            } else if matched_input {
                choices.fallback.push(key, target);
            }
        }
        Ok(choices)
    }

    /// A matched short-name candidate is the only way an archive outside
    /// the requested owner can change a qualified result. Load its independent
    /// name window on demand, including the types repeated by model two.
    fn qualified_choices<'w>(
        &self,
        resolver: &Resolver<'_>,
        pattern: &CallPattern<'_>,
        budget: &Budget,
        short_window: impl FnOnce() -> Result<(usize, &'w [String])>,
    ) -> Result<Choices> {
        let mut choices = self.choices(resolver, pattern, budget, MAX_HITS, &[])?;
        if self.short_pattern() == Some(self.member()) && choices.plain_from_short {
            let (slots, types) = short_window()?;
            if slots < MAX_HITS || !types.is_empty() {
                choices = self.choices(resolver, pattern, budget, slots, types)?;
            }
        }
        Ok(choices)
    }

    /// A narrow scope can omit fuzzy library hits. Return a decision
    /// only when the preferred set makes those hits irrelevant.
    pub fn exact_in<'w>(
        &self,
        resolver: &Resolver<'_>,
        pattern: &CallPattern<'_>,
        budget: &Budget,
        short_window: impl FnOnce() -> Result<(usize, &'w [String])>,
    ) -> Result<Option<SymbolId>> {
        let choices = self.qualified_choices(resolver, pattern, budget, short_window)?;
        if choices.plain.ids.is_empty() {
            return Ok(None);
        }
        resolver
            .db
            .select_call_target(self.raw, &choices.plain.ids, true)
            .map(Some)
    }

    pub fn select_qualified<'w>(
        &self,
        resolver: &Resolver<'_>,
        pattern: &CallPattern<'_>,
        budget: &Budget,
        short_window: impl FnOnce() -> Result<(usize, &'w [String])>,
    ) -> Result<SymbolId> {
        let choices = self.qualified_choices(resolver, pattern, budget, short_window)?;
        resolver
            .db
            .select_call_target(self.raw, choices.best(), true)
    }

    pub fn select_unqualified(
        &self,
        resolver: &Resolver<'_>,
        pattern: &CallPattern<'_>,
        budget: &Budget,
        slots: usize,
        types: &[String],
        mut label: impl FnMut(SymbolId) -> Result<Option<String>>,
    ) -> Result<SymbolId> {
        let choices = self.choices(resolver, pattern, budget, slots, types)?;
        resolver
            .db
            .select_with_labels(self.raw, choices.best(), |id| {
                Ok(label(id)?.unwrap_or_else(|| resolver.db.call_label(id)))
            })
    }
}
