//! Cross-platform file watcher for macOS (FSEvents), Windows
//! (ReadDirectoryChangesW) and other non-inotify platforms.
//!
//! OS notification callbacks on these platforms are asynchronous and can lag
//! behind a just-completed save or rename. For bounded workspaces we pair the
//! recursive `notify` watcher with a synchronous metadata check in `collect()`
//! so queries immediately observe completed writes and directory moves without
//! adding polling gaps or per-query stat overhead on very large repositories.
use super::Dirty;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

const MAX_SYNC_DIRS: usize = 512;
const MAX_SYNC_FILES: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EntryStamp {
    length: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn entry_stamp(path: &Path) -> Option<EntryStamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    Some(EntryStamp {
        length: meta.len(),
        modified: meta.modified().ok(),
        #[cfg(unix)]
        identity,
    })
}

struct Tracked {
    dirs: Vec<(PathBuf, EntryStamp)>,
    descriptors: Vec<(PathBuf, EntryStamp)>,
    files: Vec<(PathBuf, PathBuf, EntryStamp)>,
}

impl Tracked {
    fn capture(project: &Project, budget: &Budget) -> Option<Self> {
        let mut dirs = Vec::new();
        let mut descriptors = Vec::new();
        let mut files = Vec::new();
        for entry in project.walk(false) {
            if budget.check().is_err() {
                return None;
            }
            let Ok(entry) = entry else {
                return None;
            };
            let abs = entry.path();
            let Some(ty) = entry.file_type() else {
                continue;
            };
            if ty.is_dir() {
                if dirs.len() >= MAX_SYNC_DIRS {
                    return None;
                }
                let stamp = entry_stamp(abs)?;
                dirs.push((abs.to_path_buf(), stamp));
            } else if ty.is_file() {
                let Ok(rel) = abs.strip_prefix(project.root()) else {
                    continue;
                };
                if super::super::releases::descriptor(rel)
                    || rel
                        .file_name()
                        .is_some_and(|name| name == ".gitignore" || name == ".ignore")
                {
                    let stamp = entry_stamp(abs)?;
                    descriptors.push((abs.to_path_buf(), stamp));
                } else {
                    // Non-source text also contributes to the word index.
                    if files.len() >= MAX_SYNC_FILES {
                        return None;
                    }
                    let stamp = entry_stamp(abs)?;
                    files.push((abs.to_path_buf(), rel.to_path_buf(), stamp));
                }
            }
        }
        let idea = project.root().join(".idea");
        if let Some(stamp) = entry_stamp(&idea)
            && idea.symlink_metadata().is_ok_and(|meta| meta.is_dir())
        {
            if dirs.len() >= MAX_SYNC_DIRS {
                return None;
            }
            dirs.push((idea, stamp));
        }
        Some(Self {
            dirs,
            descriptors,
            files,
        })
    }
}

pub(in crate::index) struct Listener {
    _watcher: RecommendedWatcher,
    tracked: Option<Tracked>,
}

impl Listener {
    /// False means a directory layout or descriptor changed and the watcher
    /// must be rebuilt with a full reconciliation pass.
    pub(in crate::index) fn collect(&mut self, changes: &mut Dirty, budget: &Budget) -> bool {
        if changes.scan {
            return false;
        }
        let Some(tracked) = &mut self.tracked else {
            return true;
        };
        for (i, (dir, stamp)) in tracked.dirs.iter().enumerate() {
            if i % 64 == 0 && budget.check().is_err() {
                return false;
            }
            if entry_stamp(dir) != Some(*stamp) {
                return false;
            }
        }
        for (i, (desc, stamp)) in tracked.descriptors.iter().enumerate() {
            if i % 64 == 0 && budget.check().is_err() {
                return false;
            }
            if entry_stamp(desc) != Some(*stamp) {
                return false;
            }
        }
        for (i, (abs, rel, stamp)) in tracked.files.iter_mut().enumerate() {
            if i % 64 == 0 && budget.check().is_err() {
                return false;
            }
            let Some(now) = entry_stamp(abs) else {
                return false;
            };
            if now != *stamp {
                *stamp = now;
                changes.mark(rel);
            }
        }
        true
    }

    pub(in crate::index) fn watch(
        project: &Project,
        dirty: Arc<Mutex<Dirty>>,
        budget: &Budget,
    ) -> notify::Result<Self> {
        let project_copy = project.clone();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let Ok(event) = event else {
                dirty.lock().scan = true;
                return;
            };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let mut state = dirty.lock();
            if event.need_rescan() || event.paths.is_empty() {
                state.scan = true;
                return;
            }
            for path in &event.paths {
                let Ok(path) = project_copy.relative(path) else {
                    continue;
                };
                if path.starts_with(".git") || path.starts_with(".rivo") {
                    continue;
                }
                if matches!(
                    event.kind,
                    EventKind::Create(notify::event::CreateKind::Folder)
                        | EventKind::Remove(notify::event::RemoveKind::Folder)
                ) || (matches!(
                    event.kind,
                    EventKind::Modify(notify::event::ModifyKind::Name(_))
                ) && path.extension().is_none())
                {
                    state.scan = true;
                    return;
                }
                state.mark(&path);
            }
        })?;
        watcher.watch(project.root(), RecursiveMode::Recursive)?;
        let tracked = Tracked::capture(project, budget);
        Ok(Self {
            _watcher: watcher,
            tracked,
        })
    }
}
