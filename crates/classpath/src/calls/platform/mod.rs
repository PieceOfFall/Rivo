//! Lazy SDK callers and implementations for the strict IDEA call hierarchy.
mod build;
mod cache;
mod disk;
mod dispatch;
mod graph;
mod signature;
use crate::{Libraries, catalog::Catalog, declarations::relative, roots::Kind};
use anyhow::{Result, ensure};
pub(crate) use cache::Cache;
use rivo_core::{Budget, Project};
use rivo_java::{CallKey, Direction, ExternalCall, Snapshot};
use std::{collections::BTreeMap, sync::Arc};

pub(super) struct Session {
    data: Arc<cache::Data>,
    catalog: Arc<Catalog>,
}

impl Session {
    pub(super) fn new(libraries: &Libraries, p: &Project, budget: &Budget) -> Result<Self> {
        let catalog = libraries.index(p, budget)?;
        let data = libraries.calls.load(budget)?;
        Ok(Self { catalog, data })
    }

    fn location(&self, p: &Project, owner: u32, direction: Direction) -> Option<String> {
        let graph = &self.data.graph;
        let top = graph.text(owner).split('$').next()?;
        let class = graph.class(owner)?;
        let mut source = top.replace('/', ".");
        if let Some(file) = class.source {
            let start = source.rfind('.').map_or(0, |i| i + 1);
            source.replace_range(start.., graph.text(file));
        }
        if (direction == Direction::Incoming || !graph.anonymous(owner))
            && let Some(loc) = self.catalog.get(&source).filter(|l| !l.binary())
            && let source = &self.catalog.archives.roots[loc.root]
            && source.sdk()
        {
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
        key: CallKey,
        direction: Direction,
        p: &Project,
        budget: &Budget,
    ) -> Result<Vec<ExternalCall>> {
        let graph = &self.data.graph;
        let key = match key {
            CallKey::Symbol(symbol) => {
                let Some(key) = graph.key(db, symbol) else {
                    return Ok(vec![]);
                };
                key
            }
            CallKey::External(key) => key,
        };
        let mut counts = BTreeMap::<String, (u32, usize)>::new();
        let mut bytes = 0;
        graph.visit(key, direction, budget, |k| {
            let member = graph.methods[k as usize];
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
                entry.or_insert((k, 0)).1 += 1;
                ensure!(counts.len() <= 65_536, "Too many SDK call sites");
            }
            Ok(())
        })?;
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
        Ok(result)
    }
}
