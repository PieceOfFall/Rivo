//! Keep enough distinct navigation positions for the consumer. A binary
//! member without a source range shares its position with its class.
use super::{LocalRank, Model, PathRank};
use crate::index::search::ranking::compare;
use rivo_core::search_result;
use rivo_syntax::DeclarationRange;
use serde_json::{Value, json};
use std::{
    cmp::{Ordering, Reverse},
    collections::HashSet,
};

#[derive(Clone)]
struct Folded(String);

impl Ord for Folded {
    fn cmp(&self, other: &Self) -> Ordering {
        compare(&self.0, &other.0)
    }
}
impl PartialOrd for Folded {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Folded {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Folded {}

/// Provider delivery order with no open editor. Fields are compared in
/// the order in which the model, name and PSI comparators consume them.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SymbolRank {
    model: Model,
    pub(in crate::index::search) local: LocalRank,
    name: Folded,
    inexact: bool,
    discouraged: bool,
    has_module: bool,
    compiled: bool,
    degree: Reverse<i32>,
    qualified: Folded,
}

impl SymbolRank {
    pub(in crate::index::search) fn new(
        model: Model,
        local: LocalRank,
        name: &str,
        path: PathRank,
        qualified: String,
        ty: bool,
        project: bool,
    ) -> Self {
        let discouraged = ty
            && (qualified == "java.awt.List"
                || ["com.sun.", "sun.", "org.omg."]
                    .iter()
                    .any(|p| qualified.starts_with(p)));
        Self {
            model,
            local,
            name: Folded(name.to_owned()),
            inexact: path.0,
            discouraged,
            has_module: project,
            compiled: false,
            degree: path.1,
            qualified: Folded(qualified.replace(['.', '#', '$'], "\0")),
        }
    }

    /// A compiled item navigates to itself only if no source mirror was found.
    pub fn binary(mut self) -> Self {
        self.compiled = true;
        self
    }
}

struct Item {
    rank: SymbolRank,
    path: String,
    span: Option<DeclarationRange>,
}

pub struct SymbolPage {
    items: Vec<Item>,
    cap: usize,
    strict: bool,
}

impl SymbolPage {
    pub(super) fn new(cap: usize, strict: bool) -> Self {
        Self {
            items: vec![],
            cap,
            strict,
        }
    }

    pub fn capacity(&self) -> usize {
        self.cap + usize::from(!self.strict)
    }

    pub fn insert(&mut self, rank: SymbolRank, path: String, span: Option<DeclarationRange>) {
        self.items.push(Item { rank, path, span });
        if self.items.len() >= self.capacity() * 2 + 64 {
            self.compact();
        }
    }

    fn compact(&mut self) {
        self.items.sort_by(|a, b| a.rank.cmp(&b.rank));
        let mut seen = HashSet::new();
        self.items.retain(|i| {
            let span = i
                .span
                .map(|p| (p.start_line, p.start_column, p.end_line, p.end_column));
            seen.insert((i.path.clone(), span))
        });
        self.items.truncate(self.capacity());
    }

    // The initial rank assumes a source mirror exists. Resolving an
    // entry can only move it later. Stop when the next bound is worse.
    pub fn may_enter(&mut self, lower_bound: &SymbolRank) -> bool {
        if self.items.len() < self.capacity() {
            return true;
        }
        self.compact();
        self.items.len() < self.capacity()
            || self.items.last().is_some_and(|i| i.rank >= *lower_bound)
    }

    pub fn classes_fill_page(&mut self) -> bool {
        self.compact();
        self.items.len() == self.capacity()
            && self
                .items
                .last()
                .is_some_and(|i| i.rank.model == Model::Class)
    }

    pub fn finish(mut self, reason: Option<&str>) -> Value {
        self.compact();
        let filled = self.items.len() >= self.cap;
        let items = self
            .items
            .into_iter()
            .map(|item| {
                let mut pos = item.span.map_or_else(|| json!({}), |p| json!(p));
                pos["filePath"] = item.path.into();
                pos
            })
            .collect();
        let mut result = search_result(items, self.cap, reason);
        if self.strict && (filled || reason.is_some()) {
            result["more"] = true.into();
        }
        result
    }
}
