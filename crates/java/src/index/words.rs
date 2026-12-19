//! File-level word postings include comments, strings and non-source resources.
//! They are candidates for a scoped search, never evidence of a resolved use.
use super::{Index, MAX_PROJECT_FILES};
use anyhow::Result;
use parking_lot::Mutex;
use rivo_core::{Budget, Project, slash};
use std::{collections::HashMap, sync::Arc, time::Duration};

const MAX_FILE_BYTES: u64 = 4 << 20;
const MAX_INPUT_BYTES: u64 = 128 << 20;
const MAX_KEYS: usize = 200_000;
const MAX_KEY_BYTES: usize = 8 << 20;
const MAX_POSTINGS: usize = 2_000_000;
const MAX_WORD_LEN: usize = 256;

#[derive(Default)]
struct Table {
    files: Vec<(String, u64)>,
    words: HashMap<Box<[u8]>, Vec<u32>>,
}

/// An independent lazy cache per watcher generation. A source or resource
/// edit detaches the entire slot, including any still-running builder.
pub(super) type Slot = Arc<Mutex<Option<Arc<WordIndex>>>>;

pub struct WordIndex {
    project: Project,
    table: Option<Table>,
}

impl Index {
    pub fn word_index(&self, budget: &Budget) -> Result<Arc<WordIndex>> {
        // Also drain the watcher for callers using a pinned syntax snapshot.
        self.snapshot(budget)?;
        let slot = loop {
            budget.check()?;
            if let Some(state) = self.state.try_lock_for(Duration::from_millis(25)) {
                break state.words.clone();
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
        let table = Table::build(&self.project, budget)?;
        budget.check()?;
        let index = Arc::new(WordIndex {
            project: self.project.clone(),
            table,
        });
        *cached = Some(index.clone());
        Ok(index)
    }
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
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
        if !data[..data.len().min(4096)].contains(&0) && visit(path, len, &data)? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Table {
    fn build(project: &Project, budget: &Budget) -> Result<Option<Self>> {
        let mut table = Self::default();
        let mut total = 0;
        let mut keys = 0;
        let mut count = 0;
        let stopped = scan(
            project,
            |_| true,
            |path, len, bytes| {
                total += len;
                keys += path.len();
                if total > MAX_INPUT_BYTES
                    || table.files.len() >= MAX_PROJECT_FILES
                    || keys > MAX_KEY_BYTES
                {
                    return Ok(true);
                }
                let file = table.files.len() as u32;
                table.files.push((path, len));
                for (i, key) in bytes.split(|b| !word_byte(*b)).enumerate() {
                    if i.is_multiple_of(8192) {
                        budget.check()?;
                    }
                    if key.is_empty() || key.len() > MAX_WORD_LEN {
                        continue;
                    }
                    if let Some(ids) = table.words.get_mut(key) {
                        if ids.last() == Some(&file) {
                            continue;
                        }
                        ids.push(file);
                    } else {
                        keys += key.len();
                        if table.words.len() >= MAX_KEYS || keys > MAX_KEY_BYTES {
                            return Ok(true);
                        }
                        table.words.insert(key.into(), vec![file]);
                    }
                    count += 1;
                    if count > MAX_POSTINGS {
                        return Ok(true);
                    }
                }
                Ok(false)
            },
            true,
            budget,
        )?;
        Ok((!stopped).then_some(table))
    }
}

impl WordIndex {
    /// Call `stop` with the length of each distinct matching file in scope.
    /// Unsupported keys and over-budget tables use the same file walk.
    pub fn process_files(
        &self,
        word: &str,
        scope: impl Fn(&str) -> bool,
        mut stop: impl FnMut(u64) -> bool,
        budget: &Budget,
    ) -> Result<bool> {
        budget.check()?;
        let key = word.as_bytes();
        if key.is_empty() {
            return Ok(false);
        }
        if let Some(table) = &self.table
            && key.len() <= MAX_WORD_LEN
            && key.iter().copied().all(word_byte)
        {
            if let Some(ids) = table.words.get(key) {
                for (i, &id) in ids.iter().enumerate() {
                    if i.is_multiple_of(512) {
                        budget.check()?;
                    }
                    let (path, len) = &table.files[id as usize];
                    if scope(path) && stop(*len) {
                        return Ok(true);
                    }
                }
            }
            return Ok(false);
        }
        scan(
            &self.project,
            scope,
            |_, len, bytes| Ok(contains_word(bytes, key) && stop(len)),
            false,
            budget,
        )
    }
}

fn contains_word(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let mut start = 0;
    while start + needle.len() <= haystack.len() {
        let Some(pos) = haystack[start..]
            .windows(needle.len())
            .position(|w| w == needle)
        else {
            return false;
        };
        let at = start + pos;
        let left_ok = at == 0 || !word_byte(haystack[at - 1]);
        let right_ok =
            at + needle.len() == haystack.len() || !word_byte(haystack[at + needle.len()]);
        if left_ok && right_ok {
            return true;
        }
        start = at + 1;
    }
    false
}
