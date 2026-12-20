//! File content, not timestamps, is the cache identity. A new snapshot becomes
//! visible only after all changed syntax units and lookup tables are ready.
mod cache;
mod fragments;
pub use fragments::FragmentMatches;
mod postings;
mod releases;
mod search;
pub(crate) use search::MAX_HITS;
pub use search::{CallPattern, LocalRank, SymbolPage, SymbolRank, SymbolSearch};
mod snapshot;
mod source_refs;
pub(crate) use source_refs::SourceRefKind;
mod update;
mod watch;
mod words;
pub use snapshot::{IndexStats, RefId, Snapshot, Source, SymbolId};
pub use words::WordIndex;

use anyhow::{Context, Result, ensure};
use cache::Cache;
use parking_lot::Mutex;
use rayon::prelude::*;
use rivo_core::{Budget, Project, slash};
use rivo_syntax::{Lang, Names, parse_project};
use std::{
    collections::HashSet,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use watch::{Dirty, Listener};

const MAX_PROJECT_BYTES: u64 = 384 << 20;
const MAX_PROJECT_FILES: usize = 60_000;

#[derive(Default)]
struct State {
    words: words::Slot,
    current: Option<Arc<Snapshot>>,
    watcher: Option<Listener>,
    last_scan: Option<Instant>,
    last_used: Option<Instant>,
}

pub struct Index {
    project: Project,
    state: Mutex<State>,
    changes: Arc<Mutex<Dirty>>,
}

enum Origin {
    Memory,
    Cache,
    Parser,
}

impl Index {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            state: Mutex::default(),
            changes: Arc::default(),
        }
    }
    pub fn invalidate(&self, path: impl AsRef<Path>) {
        match self.project.relative(path) {
            Ok(p) => self.changes.lock().mark(&p),
            Err(_) => self.changes.lock().scan = true,
        }
    }
    pub fn rescan(&self) {
        self.changes.lock().scan = true;
    }
    pub fn release_if_idle(&self, idle: Duration) -> bool {
        let Some(mut state) = self.state.try_lock() else {
            return false;
        };
        if state.last_used.is_some_and(|t| t.elapsed() >= idle) {
            *state = State::default();
            true
        } else {
            false
        }
    }
    pub fn refresh(&self, budget: &Budget) -> Result<Arc<Snapshot>> {
        self.update(true, budget)
    }
    pub fn snapshot(&self, budget: &Budget) -> Result<Arc<Snapshot>> {
        self.update(false, budget)
    }

    /// File-directed queries can arrive sooner than an OS notification.
    /// Compare only their requested sources. A matching revision keeps its
    /// resolution cache, and previously issued readers remain immutable.
    pub fn snapshot_for<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a str>,
        budget: &Budget,
    ) -> Result<Arc<Snapshot>> {
        let db = self.snapshot(budget)?;
        let mut changed = false;
        let mut seen = HashSet::new();
        for input in paths {
            budget.check()?;
            let path = self.project.resolve_uri(input)?;
            if Lang::for_path(&path).is_none() || !seen.insert(path.clone()) {
                continue;
            }
            ensure!(seen.len() <= 1000, "Too many selected sources");
            let stale = match db.file(&slash(&path)) {
                Ok(n) => db.files[n as usize].checked_text(&self.project).is_err(),
                Err(_) => self.project.require_file(&path).is_ok(),
            };
            if stale {
                self.invalidate(path);
                changed = true;
            }
        }
        if changed {
            self.snapshot(budget)
        } else {
            Ok(db)
        }
    }

    fn update(&self, force: bool, budget: &Budget) -> Result<Arc<Snapshot>> {
        let start = Instant::now();
        let mut state = loop {
            budget.check()?;
            if let Some(state) = self.state.try_lock_for(Duration::from_millis(25)) {
                break state;
            }
        };
        state.last_used = Some(start);
        let mut notes = Vec::new();
        let renew = state
            .watcher
            .as_mut()
            .is_some_and(|listener| !listener.collect(&mut self.changes.lock(), budget));
        if renew {
            state.watcher = None;
            self.rescan();
        }
        if state.watcher.is_none() {
            budget.check()?;
            match Listener::watch(&self.project, self.changes.clone(), budget) {
                Ok(watcher) => state.watcher = Some(watcher),
                Err(e) => notes.push(format!(
                    "Watcher unavailable: {e}. Refreshing on every query"
                )),
            }
        }
        let changes = std::mem::take(&mut *self.changes.lock());
        let current = state.current.as_ref();
        let full = force
            || current.is_none()
            || changes.scan
            || state.watcher.is_none()
            || state
                .last_scan
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
            || changes.paths.iter().any(|path| {
                current.is_some_and(|s| s.file(path).is_err())
                    || !self.project.root().join(path).is_file()
            });
        if full || changes.words {
            state.words = Default::default();
        }
        let current = state.current.as_ref();
        if !full
            && changes.paths.is_empty()
            && let Some(snapshot) = current
        {
            return Ok(snapshot.clone());
        }
        let result = self.rebuild(
            current.map(Arc::as_ref),
            full,
            &changes.paths,
            notes,
            budget,
        );
        let mut snapshot = match result {
            Ok(s) => s,
            Err(e) => {
                self.rescan();
                return Err(e);
            }
        };
        if full {
            state.last_scan = Some(Instant::now());
        }
        snapshot.stats.elapsed_ms = start.elapsed().as_millis() as u64;
        let snapshot = Arc::new(snapshot);
        state.last_used = Some(Instant::now());
        state.current = Some(snapshot.clone());
        Ok(snapshot)
    }

    fn rebuild(
        &self,
        previous: Option<&Snapshot>,
        full: bool,
        changed: &HashSet<String>,
        warnings: Vec<String>,
        budget: &Budget,
    ) -> Result<Snapshot> {
        let mut stats = IndexStats {
            warnings,
            ..Default::default()
        };
        let targets: Vec<String> = match previous {
            Some(s) if !full => s.files.iter().map(|f| f.path.clone()).collect(),
            _ => self
                .project
                .files(false, budget)?
                .into_iter()
                .filter(|p| Lang::for_path(p).is_some())
                .map(|p| slash(&p))
                .collect(),
        };
        ensure!(
            targets.len() <= MAX_PROJECT_FILES,
            "Source file count exceeds {MAX_PROJECT_FILES}. Select a subproject"
        );
        let cache = match Cache::open(&self.project) {
            Ok(c) => Some(c),
            Err(e) => {
                stats.warnings.push(format!("Using memory only: {e}"));
                None
            }
        };
        let total = AtomicU64::new(0);
        // Share names within a worker's batch without a global lock or a
        // process-wide string pool. Tiny updates start with an empty pool.
        let min_batch = (targets.len() / (4 * rayon::current_num_threads())).max(1);
        let items = targets
            .par_iter()
            .with_min_len(min_batch)
            .map_init(Names::default, |names, path| -> Result<(Source, Origin)> {
                budget.check()?;
                let old = previous.and_then(|s| s.file(path).ok().map(|n| &s.files[n as usize]));
                if !full
                    && !changed.contains(path)
                    && let Some(source) = old
                {
                    total.fetch_add(source.bytes, Ordering::Relaxed);
                    return Ok((source.clone(), Origin::Memory));
                }
                let text = self
                    .project
                    .text(path)
                    .with_context(|| format!("Cannot index {path}"))?;
                let bytes = text.len() as u64;
                ensure!(
                    total.fetch_add(bytes, Ordering::Relaxed) + bytes <= MAX_PROJECT_BYTES,
                    "Project exceeds the index size budget. Select a subproject"
                );
                let hash = *blake3::hash(text.as_bytes()).as_bytes();
                if let Some(s) = old.filter(|s| s.unit.hash == hash) {
                    return Ok((s.clone(), Origin::Memory));
                }
                if let Some(mut unit) = cache.as_ref().and_then(|c| c.load(path, &hash)) {
                    names.compact(&mut unit, budget)?;
                    return Ok((
                        Source {
                            path: path.clone(),
                            bytes,
                            unit: Arc::new(unit),
                        },
                        Origin::Cache,
                    ));
                }
                let lang = Lang::for_path(path).context("Unsupported source")?;
                let mut unit = parse_project(lang, &text, budget)
                    .with_context(|| format!("Parsing {path}"))?;
                names.compact(&mut unit, budget)?;
                let unit = Arc::new(unit);
                Ok((
                    Source {
                        path: path.clone(),
                        bytes,
                        unit,
                    },
                    Origin::Parser,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            total.load(Ordering::Relaxed) <= MAX_PROJECT_BYTES,
            "Project too large"
        );
        let mut updated = HashSet::new();
        let mut files = Vec::with_capacity(items.len());
        for (index, (file, origin)) in items.into_iter().enumerate() {
            match origin {
                Origin::Parser => {
                    stats.parsed += 1;
                    updated.insert(targets[index].as_str());
                }
                Origin::Cache => stats.loaded += 1,
                Origin::Memory => stats.reused += 1,
            }
            files.push(file);
        }
        budget.check()?;
        if let Some(cache) = cache
            && (!updated.is_empty() || previous.is_some_and(|p| p.files.len() != files.len()))
            && let Err(e) = cache.save(&files, &updated, full, budget)
        {
            stats.warnings.push(format!("Cache write failed: {e:#}"));
        }
        budget.check()?;
        stats.changed_files = stats.parsed + stats.loaded;
        let mut next = match previous {
            Some(old) => old.reconcile(files, stats, budget),
            None => Snapshot::build(files, stats, budget),
        }?;
        if full {
            next.refresh_releases(&self.project, budget)?;
        }
        Ok(next)
    }
}
