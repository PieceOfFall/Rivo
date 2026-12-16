use super::Dirty;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use std::sync::Arc;

pub(in crate::index) struct Listener {
    _watcher: RecommendedWatcher,
}
impl Listener {
    // Native notifications on these platforms already update the dirty set.
    pub(in crate::index) fn collect(&mut self, _: &mut Dirty, _: &Budget) -> bool {
        true
    }

    pub(in crate::index) fn watch(
        project: &Project,
        dirty: Arc<Mutex<Dirty>>,
        _: &Budget,
    ) -> notify::Result<Self> {
        let dir = project.root().to_path_buf();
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
                let Ok(path) = path.strip_prefix(&dir) else {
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
                state.mark(path);
            }
        })?;
        watcher.watch(project.root(), RecursiveMode::Recursive)?;
        Ok(Self { _watcher: watcher })
    }
}
