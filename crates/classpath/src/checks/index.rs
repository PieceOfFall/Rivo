//! A cache hit never grants visibility. Reconstruct the ordered compile
//! path from the current module and compare each dependency's identity.
use super::directory::{self, Directory};
use crate::{Libraries, archive, archive::Location, roots::Root};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, FileStamp};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

struct Saved {
    stamp: FileStamp,
    directory: Arc<Directory>,
}

#[derive(Default)]
pub(crate) struct Cache {
    jars: HashMap<PathBuf, Saved>,
    bytes: usize,
    active: Option<(Instant, Arc<Index>)>,
}

pub(crate) struct Index {
    pub sources: Arc<crate::sdk_sources::Sources>,
    pub archives: archive::Set,
    attached: parking_lot::Mutex<Option<Arc<archive::Set>>>,
    pub(super) directories: Vec<Arc<Directory>>,
}

impl Index {
    pub fn attachments(&self, roots: Vec<Root>, budget: &Budget) -> Result<Arc<archive::Set>> {
        let mut slot = self
            .attached
            .try_lock_for(budget.remaining())
            .context("Source attachments busy")?;
        if let Some(old) = &*slot
            && old.matches(&roots)
        {
            return Ok(old.clone());
        }
        let archives = Arc::new(archive::Set::new(roots, Default::default()));
        *slot = Some(archives.clone());
        Ok(archives)
    }

    pub fn locate(&self, name: &str) -> Option<Location> {
        let hash = directory::key(name);
        self.directories
            .iter()
            .enumerate()
            .find_map(|(root, classes)| {
                classes.get(hash, name).map(|entry| Location {
                    root,
                    entry: entry.to_owned(),
                })
            })
    }
}

impl Cache {
    pub fn release_if_idle(&mut self, duration: Duration) {
        if self
            .active
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= duration)
        {
            *self = Self::default();
        }
    }

    pub(super) fn directory(&mut self, root: &Root, budget: &Budget) -> Result<Arc<Directory>> {
        if let Some(saved) = self.jars.get(&root.path)
            && saved.stamp == root.stamp
        {
            return Ok(saved.directory.clone());
        }
        let directory = Arc::new(Directory::read(root, budget)?);
        budget.check()?;
        if let Some(previous) = self.jars.remove(&root.path) {
            self.bytes -= previous.directory.bytes();
        }
        if self.jars.len() >= 4096 || self.bytes + directory.bytes() > directory::MAX_BYTES {
            self.jars.clear();
            self.bytes = 0;
        }
        if directory.bytes() <= directory::MAX_BYTES {
            self.bytes += directory.bytes();
            self.jars.insert(
                root.path.clone(),
                Saved {
                    stamp: root.stamp,
                    directory: directory.clone(),
                },
            );
        }
        Ok(directory)
    }

    fn select(
        &mut self,
        roots: Vec<Root>,
        sources: &Arc<crate::sdk_sources::Sources>,
        budget: &Budget,
    ) -> Result<Arc<Index>> {
        budget.check()?;
        if let Some((at, index)) = &mut self.active
            && index.archives.matches(&roots)
        {
            *at = Instant::now();
            return Ok(index.clone());
        }
        let mut directories = Vec::with_capacity(roots.len());
        let (mut bytes, mut classes) = (0, 0);
        for root in &roots {
            budget.check()?;
            let directory = self.directory(root, budget)?;
            classes += directory.len();
            bytes += directory.bytes();
            ensure!(
                bytes <= directory::MAX_BYTES && classes <= directory::MAX_CLASSES,
                "Compilation classpath exceeds limits"
            );
            directories.push(directory);
        }
        let index = Arc::new(Index {
            sources: sources.clone(),
            attached: Default::default(),
            archives: archive::Set::new(roots, Default::default()),
            directories,
        });
        self.active = Some((Instant::now(), index.clone()));
        Ok(index)
    }
}

impl Libraries {
    pub(super) fn compile_index(&self, roots: Vec<Root>, budget: &Budget) -> Result<Arc<Index>> {
        self.cached
            .try_lock_for(budget.remaining())
            .context("Indexing compile dependencies timed out")?
            .compile
            .select(roots, &self.sdk, budget)
    }
}
