//! Some SDKs ship sources for tools or other operating systems that have
//! no matching runtime classes. Their callers are visible only in a strict
//! incoming tree. Keep them out of the project's reference index.
mod bindings;
mod scope;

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

struct Row {
    file: usize,
    key: u32,
    signature: String,
    usages: usize,
}

struct Index {
    // The enclosing SDK graph already tracks runtime generations. A new
    // catalog retires the source side even when only src.zip was replaced.
    catalog: Weak<Catalog>,
    documents: Vec<Document>,
    matches: HashMap<(u32, bool), Arc<[Row]>>,
    bytes: usize,
}

impl Session {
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

    pub(super) fn append_sources(
        &self,
        keys: &[u32],
        contract: bool,
        p: &Project,
        budget: &Budget,
        result: &mut Vec<ExternalCall>,
        mut bytes: usize,
    ) -> Result<()> {
        let mut guard = loop {
            budget.check()?;
            if let Some(guard) = self.data.attached.0.try_lock_for(Duration::from_millis(25)) {
                break guard;
            }
        };
        let catalog = Arc::downgrade(&self.catalog);
        if guard.as_ref().is_none_or(|s| !s.catalog.ptr_eq(&catalog)) {
            *guard = Some(Index {
                catalog,
                documents: self.documents(budget)?,
                matches: HashMap::new(),
                bytes: 0,
            });
        }
        let index = guard.as_mut().unwrap();
        if index.documents.is_empty() {
            return Ok(());
        }
        for &key in keys {
            budget.check()?;
            let rows = index.callers(self, key, contract, p, budget)?;
            for row in rows.iter() {
                let loc = &index.documents[row.file].location;
                let root = &self.catalog.archives.roots[loc.root];
                let file_path = format!("{}!/{}", relative(p.root(), &root.path), loc.entry);
                bytes += file_path.len() + row.signature.len();
                ensure!(
                    bytes <= 8 << 20 && result.len() < 65_536,
                    "SDK hierarchy exceeds limits"
                );
                result.push(ExternalCall {
                    key: row.key,
                    signature: row.signature.clone(),
                    file_path,
                    usages: row.usages,
                });
            }
        }
        Ok(())
    }
}

impl Index {
    fn callers(
        &mut self,
        session: &Session,
        key: u32,
        contract: bool,
        p: &Project,
        budget: &Budget,
    ) -> Result<Arc<[Row]>> {
        let query = (key, contract);
        if !self.matches.contains_key(&query) {
            let rows = self.resolve(session, key, contract, p, budget)?;
            let size = rows
                .iter()
                .map(|row| size_of::<Row>() + row.signature.len())
                .sum::<usize>();
            ensure!(size <= MAX_RESULT_BYTES, "Too many SDK source callers");
            if self.matches.len() >= 2048 || self.bytes + size > MAX_RESULT_BYTES {
                self.matches.clear();
                self.bytes = 0;
            }
            self.bytes += size;
            self.matches.insert(query, rows.into());
        }
        Ok(self.matches[&query].clone())
    }
}
