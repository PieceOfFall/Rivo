//! A callback on a separate thread can lag behind a completed save. Drain
//! the non-blocking kernel queue while choosing the next snapshot instead.
use super::Dirty;
use anyhow::{Result, ensure};
use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use std::{
    collections::HashMap,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(in crate::index) struct Listener {
    handle: Inotify,
    dirs: HashMap<WatchDescriptor, PathBuf>,
    buffer: Vec<u8>,
}

impl Listener {
    pub(in crate::index) fn watch(
        project: &Project,
        _: Arc<Mutex<Dirty>>,
        budget: &Budget,
    ) -> Result<Self> {
        let mut listener = Self {
            handle: Inotify::init()?,
            dirs: HashMap::new(),
            buffer: vec![0; 16 * 1024],
        };
        // Register each parent before descending. A subsequent directory
        // move invalidates the path map and is reconciled in the same query.
        for entry in project.walk(false) {
            budget.check()?;
            let entry = entry?;
            if entry.file_type().is_some_and(|ty| ty.is_dir()) {
                listener.add(project, entry.path())?;
            }
        }
        let idea = project.root().join(".idea");
        if idea.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            listener.add(project, &idea)?;
        }
        Ok(listener)
    }

    fn add(&mut self, project: &Project, dir: &Path) -> Result<()> {
        ensure!(
            self.dirs.len() < super::super::MAX_PROJECT_FILES,
            "Too many watched directories"
        );
        let wd = self.handle.watches().add(
            dir,
            WatchMask::CREATE
                | WatchMask::MODIFY
                | WatchMask::CLOSE_WRITE
                | WatchMask::DELETE
                | WatchMask::MOVE
                | WatchMask::MOVE_SELF
                | WatchMask::DELETE_SELF
                | WatchMask::ATTRIB
                | WatchMask::DONT_FOLLOW
                | WatchMask::ONLYDIR,
        )?;
        self.dirs
            .insert(wd, dir.strip_prefix(project.root())?.to_owned());
        Ok(())
    }

    /// False means the previous directory map can no longer prove freshness.
    pub(in crate::index) fn collect(&mut self, changes: &mut Dirty, budget: &Budget) -> bool {
        // Bound the work even if a build keeps creating files during a query.
        for _ in 0..32 {
            if budget.check().is_err() {
                return false;
            }
            let events = match self.handle.read_events(&mut self.buffer) {
                Ok(events) => events,
                Err(err) if err.kind() == ErrorKind::WouldBlock => return true,
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return false,
            };
            for event in events {
                if event.mask.intersects(
                    EventMask::Q_OVERFLOW
                        | EventMask::IGNORED
                        | EventMask::UNMOUNT
                        | EventMask::DELETE_SELF
                        | EventMask::MOVE_SELF,
                ) {
                    return false;
                }
                let (Some(parent), Some(name)) = (self.dirs.get(&event.wd), event.name) else {
                    return false;
                };
                if name == ".git" || name == ".rivo" {
                    continue;
                }
                if (event.mask.contains(EventMask::ISDIR)
                    && event.mask.intersects(
                        EventMask::CREATE
                            | EventMask::DELETE
                            | EventMask::MOVED_FROM
                            | EventMask::MOVED_TO,
                    ))
                    || name == ".gitignore"
                    || name == ".ignore"
                {
                    return false;
                }
                changes.mark(&parent.join(name));
            }
        }
        false
    }
}
