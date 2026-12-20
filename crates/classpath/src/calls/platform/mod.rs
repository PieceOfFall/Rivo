//! Lazy SDK callers and implementations for the strict IDEA call hierarchy.
mod attached;
mod build;
mod cache;
mod disk;
mod dispatch;
mod graph;
mod signature;
mod words;
use crate::{Libraries, catalog::Catalog, declarations::relative, roots::Kind};
use anyhow::{Result, ensure};
pub(crate) use cache::Cache;
use rivo_core::{Budget, Project};
use rivo_java::{CallKey, Direction, ExternalCall, Snapshot, SymbolId};
use std::{collections::BTreeMap, sync::Arc};

pub(super) enum Query {
    Member(CallKey),
    /// Include references to overridden SDK declarations, excluding
    /// calls on sibling implementations.
    Contracts(SymbolId, Vec<SymbolId>),
}

pub(super) struct Session {
    data: Arc<cache::Data>,
    catalog: Arc<Catalog>,
    initial_guards: Option<attached::Scan>,
    fields: parking_lot::Mutex<attached::fields::Slots>,
}

impl Session {
    pub(super) fn new(
        libraries: &Libraries,
        p: &Project,
        direction: Direction,
        budget: &Budget,
    ) -> Result<Self> {
        let catalog = libraries.index(p, budget)?;
        let sources =
            (direction == Direction::Incoming && catalog.sdk_sources).then_some(catalog.as_ref());
        let (data, initial_guards) = libraries.calls.load(sources, budget)?;
        Ok(Self {
            catalog,
            data,
            initial_guards,
            fields: Default::default(),
        })
    }

    fn source(&self, owner: u32) -> Option<&crate::archive::Location> {
        let graph = &self.data.graph;
        let top = graph.text(owner).split('$').next()?;
        let class = graph.class(owner)?;
        let mut source = top.replace('/', ".");
        if let Some(file) = class.source {
            let start = source.rfind('.').map_or(0, |i| i + 1);
            source.replace_range(start.., graph.text(file));
        }
        self.catalog
            .get(&source)
            .filter(|loc| !loc.binary() && self.catalog.archives.roots[loc.root].sdk())
    }

    fn location(&self, p: &Project, owner: u32, direction: Direction) -> Option<String> {
        let graph = &self.data.graph;
        let top = graph.text(owner).split('$').next()?;
        let class = graph.class(owner)?;
        if (direction == Direction::Incoming || !graph.anonymous(owner))
            && let Some(loc) = self.source(owner)
        {
            let source = &self.catalog.archives.roots[loc.root];
            return Some(format!(
                "{}!/{}",
                relative(p.root(), &source.path),
                loc.entry
            ));
        }
        let root = &self.data.roots[class.root as usize];
        if let Some(module) = class.module {
            return Some(format!(
                "{}!/{}/{top}.class",
                relative(p.root(), &root.path),
                graph.text(module)
            ));
        }
        let prefix = if matches!(root.kind, Kind::Jmod(_)) {
            "classes/"
        } else {
            ""
        };
        Some(format!(
            "{}!/{prefix}{top}.class",
            relative(p.root(), &root.path)
        ))
    }

    pub(super) fn related(
        &self,
        db: &Snapshot,
        query: Query,
        direction: Direction,
        p: &Project,
        budget: &Budget,
    ) -> Result<Vec<ExternalCall>> {
        if let Query::Member(CallKey::External(key)) = query
            && attached::fields::is_field(key)
        {
            return self.field_callers(key, p, budget);
        }
        let graph = &self.data.graph;
        let mut counts = BTreeMap::<String, (u32, usize)>::new();
        let mut bytes = 0;
        let mut add = |k: u32| {
            let member = graph.methods[k as usize];
            // With attached sources IDEA finds incoming references in
            // source bodies. Generated, binary-only stubs are still
            // valid outgoing implementations and binary SDK fallbacks.
            if direction == Direction::Incoming
                && self.catalog.sdk_sources
                && self.source(member.owner).is_none()
            {
                return Ok(());
            }
            if direction == Direction::Outgoing
                && let Some(class) = graph.class(member.owner)
            {
                let root = &self.data.roots[class.root as usize];
                if matches!(root.kind, Kind::Standard)
                    && root.path.starts_with(root.owner.root().join("lib"))
                {
                    return Ok(());
                }
            }
            if let Some(signature) = graph.signature(member) {
                let entry = counts.entry(signature);
                if let std::collections::btree_map::Entry::Vacant(item) = &entry {
                    bytes += item.key().len();
                    ensure!(bytes <= 8 << 20, "SDK hierarchy exceeds 8 MiB");
                }
                // Anonymous classes can have the same display signature.
                // Prefer a host that implements the same contract, then
                // an attached source. Break ties by SDK archive order.
                let (first, count) = entry.or_insert((k, 0));
                if *first != k {
                    let rank = |key: u32| {
                        let owner = graph.methods[key as usize].owner;
                        (
                            !graph.related_host(owner),
                            self.source(owner).is_none(),
                            key,
                        )
                    };
                    if rank(k) < rank(*first) {
                        *first = k;
                    }
                }
                *count += 1;
                ensure!(counts.len() <= 65_536, "Too many SDK call sites");
            }
            Ok(())
        };
        let original = match query {
            Query::Contracts(id, _) => Some(id),
            _ => None,
        };
        let keys: Vec<u32> = match query {
            Query::Member(CallKey::RecordAccessor(..)) => vec![],
            Query::Member(CallKey::External(key)) => vec![key],
            Query::Member(CallKey::Symbol(id)) => graph.key(db, id).into_iter().collect(),
            Query::Contracts(_, contracts) => contracts
                .into_iter()
                .filter_map(|id| graph.key(db, id))
                .collect(),
        };
        if let Some(id) = original {
            self.contracts(db, id, &keys, p, budget, &mut add)?;
        } else {
            for &key in &keys {
                if graph.methods.get(key as usize).is_some() {
                    graph.visit(key, direction, budget, &mut add)?;
                }
            }
        }
        let mut result = Vec::with_capacity(counts.len());
        for (signature, (key, usages)) in counts {
            budget.check()?;
            if let Some(file_path) = self.location(p, graph.methods[key as usize].owner, direction)
            {
                bytes += file_path.len();
                ensure!(bytes <= 8 << 20, "SDK hierarchy exceeds 8 MiB");
                result.push(ExternalCall {
                    key,
                    signature,
                    file_path,
                    usages,
                });
            }
        }
        if direction == Direction::Incoming && self.catalog.sdk_sources && !keys.is_empty() {
            self.append_sources(&keys, original.is_some(), p, budget, &mut result, bytes)?;
        }
        Ok(result)
    }
}
