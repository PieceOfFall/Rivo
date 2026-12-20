//! SDK attachments may contain tools omitted from the runtime image, or
//! branches omitted by javac. Resolve their callers for strict incoming
//! trees without adding them to the editable project reference index.
mod batch;
mod bindings;
mod conditional;
mod contracts;
pub(super) mod fields;
mod initializers;
mod memo;
mod parsed;
mod scope;
mod snippets;
pub(super) use conditional::guards::Scan;

use super::{Catalog, Session};
use crate::{archive::Location, declarations::relative, roots::Kind};
use anyhow::{Result, ensure};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use rivo_java::ExternalCall;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Weak},
    time::Duration,
};

const MAX_FILES: usize = 2048;
const MAX_SOURCE_BYTES: usize = 8 << 20;
const MAX_RESULT_BYTES: usize = 4 << 20;

#[derive(Default)]
pub(super) struct Cache(Mutex<Option<Index>>);

struct Document {
    location: Location,
    text: String,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Row {
    location: Origin,
    key: u32,
    signature: String,
    usages: usize,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum Origin {
    Detached(usize),
    Initializer(Option<u32>),
    Compiled,
}

struct Index {
    // The enclosing SDK graph already tracks runtime generations. A new
    // catalog retires the source side even when only src.zip was replaced.
    catalog: Weak<Catalog>,
    parsed: Arc<parsed::Parsed>,
    documents: Vec<Document>,
    source_entries: HashMap<usize, Location>,
    conditional: Vec<Location>,
    memo: memo::Memo,
    file: Option<super::disk::File>,
}

/// Overlap the one-time source pass with cold runtime indexing. Nothing is
/// spawned for outgoing requests or a graph restored from the disk cache.
pub(super) fn build_with_guards<T>(
    sources: Option<&Catalog>,
    budget: &Budget,
    build: impl FnOnce() -> Result<T>,
) -> Result<(T, Option<Scan>)> {
    let Some(catalog) = sources else {
        return Ok((build()?, None));
    };
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("rivo-sdk-guards".into())
            .spawn_scoped(scope, move || {
                use conditional::guards;
                guards::scan(catalog, &guards::entries(catalog), budget)
            });
        // If a thread cannot be created, scan on demand in Index::load.
        let graph = build();
        let hits = match worker {
            Ok(handle) => Some(
                handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("SDK source scan failed"))??,
            ),
            Err(_) => None,
        };
        Ok((graph?, hits))
    })
}

impl Session {
    fn source_path(&self, p: &Project, loc: &Location) -> String {
        let root = &self.catalog.archives.roots[loc.root];
        format!("{}!/{}", relative(p.root(), &root.path), loc.entry)
    }

    fn documents(&self, budget: &Budget) -> Result<Vec<Document>> {
        let mut compiled = HashSet::new();
        let graph = &self.data.graph;
        for (i, class) in graph.classes.iter().enumerate() {
            if i % 1024 == 0 {
                budget.check()?;
            }
            let path = graph.text(class.name);
            let (package, name) = path.rsplit_once('/').unwrap_or(("", path));
            // Sibling top-level classes and inner classes can share a
            // single source whose name differs from every binary name.
            let top = name.split_once('$').map_or(name, |(s, _)| s);
            let file = class.source.map_or(top, |id| graph.text(id));
            compiled.insert((package, file));
        }
        let mut documents = Vec::new();
        let mut bytes = 0;
        for (i, (_, loc)) in self.catalog.classes.iter().enumerate() {
            if i % 512 == 0 {
                budget.check()?;
            }
            let roots = &self.catalog.archives.roots;
            if roots[loc.root].kind != Kind::SdkSources {
                continue;
            }
            let Some(entry) = loc.entry.strip_suffix(".java") else {
                continue;
            };
            let path = entry
                .split_once('/')
                .filter(|(m, _)| m.contains('.'))
                .map_or(entry, |(_, path)| path);
            if compiled.contains(&path.rsplit_once('/').unwrap_or(("", path))) {
                continue;
            }
            let data = self.catalog.archives.content(loc, budget)?;
            bytes += data.len();
            ensure!(
                documents.len() < MAX_FILES && bytes <= MAX_SOURCE_BYTES,
                "SDK source-only index exceeds limits"
            );
            let Ok(text) = String::from_utf8(data) else {
                continue;
            };
            documents.push(Document {
                location: loc.clone(),
                text,
            });
        }
        Ok(documents)
    }

    fn index(&self, budget: &Budget) -> Result<parking_lot::MappedMutexGuard<'_, Index>> {
        let mut guard = loop {
            budget.check()?;
            if let Some(guard) = self.data.attached.0.try_lock_for(Duration::from_millis(25)) {
                break guard;
            }
        };
        let catalog = Arc::downgrade(&self.catalog);
        if guard.as_ref().is_none_or(|s| !s.catalog.ptr_eq(&catalog)) {
            *guard = Some(Index::load(self, budget)?);
        }
        Ok(parking_lot::MutexGuard::map(guard, |s| s.as_mut().unwrap()))
    }

    pub(super) fn append_sources(
        &self,
        keys: &[u32],
        contract: bool,
        p: &Project,
        budget: &Budget,
        result: &mut Vec<ExternalCall>,
        mut bytes: usize,
    ) -> Result<()> {
        if keys == [initializers::LEAF] {
            return Ok(());
        }
        let mut index = self.index(budget)?;
        let mut positions = None;
        let mut dirty = false;
        // Keep this list stable while individual roots replace constructor
        // rows with the owning source fields and initializer blocks.
        let inputs: Arc<[(u32, usize)]> = result
            .iter()
            .filter(|r| initializers::owner(&self.data.graph, r.key).is_some())
            .map(|r| (r.key, r.usages))
            .collect();
        for &key in keys {
            budget.check()?;
            let query = memo::Search {
                key,
                contract,
                initializers: inputs.clone(),
            };
            dirty |= !index.memo.matches.contains_key(&query);
            let rows = index.callers(self, query, p, budget)?;
            let graph = &self.data.graph;
            let restored = rows
                .iter()
                .filter(|r| matches!(r.location, Origin::Initializer(_)))
                .filter_map(|r| initializers::owner(graph, r.key))
                .collect::<HashSet<_>>();
            if !restored.is_empty() {
                result.retain(|r| {
                    initializers::owner(graph, r.key).is_none_or(|o| !restored.contains(&o))
                });
                positions = None;
            }
            for row in rows.iter() {
                let loc = match row.location {
                    Origin::Detached(file) => &index.documents[file].location,
                    Origin::Initializer(_) => {
                        let Some(loc) = self.source(graph.methods[row.key as usize].owner) else {
                            continue;
                        };
                        loc
                    }
                    Origin::Compiled => {
                        // The same source body includes live calls already
                        // observed in the class. Do not add those twice.
                        let by_key = positions.get_or_insert_with(|| {
                            result
                                .iter()
                                .enumerate()
                                .map(|(i, r)| (r.key, i))
                                .collect::<HashMap<_, _>>()
                        });
                        if let Some(&i) = by_key.get(&row.key) {
                            result[i].usages = result[i].usages.max(row.usages);
                            continue;
                        }
                        let owner = self.data.graph.methods[row.key as usize].owner;
                        let Some(loc) = self.source(owner) else {
                            continue;
                        };
                        by_key.insert(row.key, result.len());
                        loc
                    }
                };
                let file_path = self.source_path(p, loc);
                bytes += file_path.len() + row.signature.len();
                ensure!(
                    bytes <= 8 << 20 && result.len() < 65_536,
                    "SDK hierarchy exceeds limits"
                );
                result.push(ExternalCall {
                    key: match row.location {
                        Origin::Initializer(Some(local)) => self
                            .fields
                            .lock()
                            .intern(graph.methods[row.key as usize].owner, local)?,
                        Origin::Initializer(None) => initializers::LEAF,
                        _ => row.key,
                    },
                    signature: row.signature.clone(),
                    file_path,
                    usages: row.usages,
                });
            }
        }
        if dirty && let Some(file) = &index.file {
            let _ = file.write(&index.memo, budget);
        }
        budget.check()
    }
}

impl Index {
    fn callers(
        &mut self,
        session: &Session,
        query: memo::Search,
        p: &Project,
        budget: &Budget,
    ) -> Result<Arc<[Row]>> {
        if let Some(cached) = self.memo.matches.get(&query) {
            return Ok(cached.clone());
        }
        let rows: Arc<[Row]> = self
            .resolve(
                session,
                query.key,
                query.contract,
                p,
                budget,
                &query.initializers,
            )?
            .into();
        let size = memo::size(&query, &rows);
        ensure!(size <= MAX_RESULT_BYTES, "Too many SDK source callers");
        if self.memo.matches.len() >= 2048 || self.memo.bytes + size > MAX_RESULT_BYTES {
            self.memo.matches.clear();
            self.memo.bytes = 0;
        }
        self.memo.bytes += size;
        self.memo.matches.insert(query, rows.clone());
        Ok(rows)
    }
}
