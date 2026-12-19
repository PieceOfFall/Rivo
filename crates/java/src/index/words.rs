//! File-level word postings include comments, strings and non-source resources.
//! They are candidates for a scoped search, never evidence of a resolved use.
mod keys;
use super::{Index, MAX_PROJECT_FILES, Snapshot};
use anyhow::Result;
use parking_lot::Mutex;
use rivo_core::{Budget, Project, slash};
use std::{collections::HashMap, sync::Arc, time::Duration};

const MAX_FILE_BYTES: u64 = 4 << 20;
const MAX_INPUT_BYTES: u64 = 128 << 20;
const MAX_KEYS: usize = 200_000;
const MAX_PATH_BYTES: usize = 8 << 20;
const MAX_POSTINGS: usize = 2_000_000;

#[derive(Default)]
struct Table {
    files: Vec<(String, u64)>,
    words: HashMap<u32, Vec<u32>>,
}

/// An independent lazy cache per watcher generation. A source or resource
/// edit detaches the entire slot, including any still-running builder.
pub(super) type Slot = Arc<Mutex<Option<Arc<WordIndex>>>>;

pub struct WordIndex {
    project: Project,
    data: Data,
}

enum Data {
    Indexed(Table),
    Direct(Arc<Snapshot>),
}

impl Index {
    pub fn word_index(&self, budget: &Budget) -> Result<Arc<WordIndex>> {
        // Also drain the watcher for callers using a pinned syntax snapshot.
        self.snapshot(budget)?;
        let (slot, snapshot) = loop {
            budget.check()?;
            if let Some(state) = self.state.try_lock_for(Duration::from_millis(25)) {
                if let Some(db) = &state.current {
                    break (state.words.clone(), db.clone());
                }
                drop(state);
                self.snapshot(budget)?;
            }
        };
        // Never hold the source index lock during I/O. Waiters are cancellable.
        let mut cached = loop {
            budget.check()?;
            if let Some(guard) = slot.try_lock_for(Duration::from_millis(25)) {
                break guard;
            }
        };
        if let Some(ready) = cached.as_ref() {
            return Ok(ready.clone());
        }
        let table = Table::build(&self.project, &snapshot, budget)?;
        budget.check()?;
        let index = Arc::new(WordIndex {
            project: self.project.clone(),
            data: table.map_or_else(|| Data::Direct(snapshot), Data::Indexed),
        });
        *cached = Some(index.clone());
        Ok(index)
    }
}

// Stop on the first satisfied predicate. An incomplete read prevents the
// builder from publishing partial postings. Direct searches retain the
// existing best-effort behavior on unreadable entries.
fn scan(
    project: &Project,
    scope: impl Fn(&str) -> bool,
    mut visit: impl FnMut(String, u64, &[u8]) -> Result<bool>,
    building: bool,
    budget: &Budget,
) -> Result<bool> {
    for (i, entry) in project.walk(false).enumerate() {
        if i.is_multiple_of(32) {
            budget.check()?;
        }
        let Ok(entry) = entry else {
            if building {
                return Ok(true);
            }
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(project.root()) else {
            continue;
        };
        let path = slash(rel);
        if path.starts_with(".idea/")
            || path.starts_with(".git/")
            || path.starts_with("target/")
            || path.contains("/target/")
            || path.starts_with("build/")
            || path.contains("/build/")
            || !scope(&path)
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            if building {
                return Ok(true);
            }
            continue;
        };
        let len = meta.len();
        if len == 0 || len > MAX_FILE_BYTES {
            continue;
        }
        let Ok(data) = project.bytes(rel, MAX_FILE_BYTES) else {
            if building {
                return Ok(true);
            }
            continue;
        };
        if (path.ends_with(".java") || !data[..data.len().min(4096)].contains(&0))
            && visit(path, len, &data)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Table {
    fn build(project: &Project, db: &Snapshot, budget: &Budget) -> Result<Option<Self>> {
        let mut table = Self::default();
        let (mut total, mut paths, mut count) = (0, 0, 0);
        let stopped = scan(
            project,
            |_| true,
            |path, len, bytes| {
                total += len;
                paths += path.len();
                if total > MAX_INPUT_BYTES
                    || table.files.len() >= MAX_PROJECT_FILES
                    || paths > MAX_PATH_BYTES
                {
                    return Ok(true);
                }
                let file = table.files.len() as u32;
                let full = keys::visit(
                    db,
                    &path,
                    bytes,
                    |hash| {
                        let ids = table.words.entry(hash).or_default();
                        if ids.last() != Some(&file) {
                            ids.push(file);
                            count += 1;
                        }
                        table.words.len() > MAX_KEYS || count > MAX_POSTINGS
                    },
                    budget,
                )?;
                table.files.push((path, len));
                Ok(full)
            },
            true,
            budget,
        )?;
        Ok((!stopped).then_some(table))
    }
}

impl WordIndex {
    /// Call `stop` with the length of each distinct file containing every
    /// search key in scope. An over-budget index uses the same lexer directly.
    pub fn process_files(
        &self,
        word: &str,
        scope: impl Fn(&str) -> bool,
        mut stop: impl FnMut(u64) -> bool,
        budget: &Budget,
    ) -> Result<bool> {
        budget.check()?;
        let keys = keys::query(word);
        if keys.is_empty() {
            return Ok(false);
        }
        match &self.data {
            Data::Indexed(table) => {
                let Some(mut lists) = keys
                    .iter()
                    .map(|k| table.words.get(k))
                    .collect::<Option<Vec<_>>>()
                else {
                    return Ok(false);
                };
                lists.sort_unstable_by_key(|ids| ids.len());
                for (i, &id) in lists[0].iter().enumerate() {
                    if i.is_multiple_of(512) {
                        budget.check()?;
                    }
                    let (path, len) = &table.files[id as usize];
                    if scope(path)
                        && lists[1..].iter().all(|ids| ids.binary_search(&id).is_ok())
                        && stop(*len)
                    {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Data::Direct(db) => {
                let mut found = vec![false; keys.len()];
                scan(
                    &self.project,
                    scope,
                    |path, len, bytes| {
                        found.fill(false);
                        let mut left = keys.len();
                        let matches = keys::visit(
                            db,
                            &path,
                            bytes,
                            |hash| {
                                if let Ok(i) = keys.binary_search(&hash)
                                    && !found[i]
                                {
                                    found[i] = true;
                                    left -= 1;
                                }
                                left == 0
                            },
                            budget,
                        )?;
                        Ok(matches && stop(len))
                    },
                    false,
                    budget,
                )
            }
        }
    }
}
