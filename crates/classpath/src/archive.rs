//! Never extract dependency archives onto the project filesystem.
use crate::roots::{MAX_ARCHIVE, Root};
use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use rivo_core::{Budget, MAX_FILE_BYTES, Project, slash};
use std::{
    collections::VecDeque,
    fs::File,
    io::{BufReader, Read},
    path::Path,
};
use zip::ZipArchive;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub(super) struct Location {
    pub root: usize,
    pub entry: String,
}
impl Location {
    pub fn binary(&self) -> bool {
        self.entry.ends_with(".class")
    }
}

pub(super) enum Archive {
    Zip(ZipArchive<BufReader<File>>),
    Image(crate::jimage::Image),
}

impl Archive {
    pub fn len(&self) -> usize {
        match self {
            Self::Zip(jar) => jar.len(),
            Self::Image(image) => image.len(),
        }
    }
    pub fn file_names_raw(&self) -> Box<dyn Iterator<Item = &[u8]> + '_> {
        match self {
            Self::Zip(jar) => Box::new(jar.file_names_raw()),
            Self::Image(image) => Box::new(image.paths()),
        }
    }
    pub fn name(&self, index: usize) -> Result<String> {
        match self {
            Self::Zip(jar) => Ok(jar.by_index_data(index)?.name()?.into_owned()),
            Self::Image(image) => Ok(image
                .name(index)
                .context("Missing runtime class")?
                .to_owned()),
        }
    }
    pub fn index_for_name(&self, name: &str) -> Option<usize> {
        match self {
            Self::Zip(jar) => jar.index_for_name(name),
            Self::Image(image) => image.index(name),
        }
    }
}

pub(super) fn validate(entry: &str) -> Result<()> {
    ensure!(
        entry.len() <= 4096
            && !entry.contains(['\\', '\0', ':'])
            && entry.split('/').all(|s| !matches!(s, "" | "." | "..")),
        "Invalid archive path"
    );
    Ok(())
}

pub(super) fn open(owner: &Project, path: &Path) -> Result<Archive> {
    let file = owner.open_regular(path, MAX_ARCHIVE)?;
    let archive = ZipArchive::new(BufReader::with_capacity(64 * 1024, file))
        .with_context(|| format!("Cannot open archive {}", path.display()))?;
    ensure!(archive.len() <= 500_000, "Archive has too many entries");
    Ok(Archive::Zip(archive))
}

pub(super) fn load(root: &Root, budget: &Budget) -> Result<Archive> {
    if matches!(root.kind, crate::roots::Kind::Image) {
        return Ok(Archive::Image(crate::jimage::Image::open(root, budget)?));
    }
    open(&root.owner, &root.path)
}

pub(super) fn read(archive: &mut Archive, entry: &str, budget: &Budget) -> Result<Vec<u8>> {
    budget.check()?;
    validate(entry)?;
    let archive = match archive {
        Archive::Zip(zip) => zip,
        Archive::Image(image) => return image.read(entry, budget),
    };
    let mut item = archive
        .by_name(entry)
        .with_context(|| format!("Archive entry not found: {entry}"))?;
    ensure!(
        item.is_file() && item.size() <= MAX_FILE_BYTES,
        "Expected regular archive entry up to 16 MiB"
    );
    let mut result = Vec::with_capacity((item.size() as usize).min(1024 * 1024));
    let mut buf = [0u8; 32768];
    loop {
        budget.check()?;
        let n = item.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ensure!(
            result.len() + n <= MAX_FILE_BYTES as usize,
            "Archive entry too large"
        );
        result.extend_from_slice(&buf[..n]);
    }
    ensure!(
        result.len() as u64 == item.size(),
        "Invalid archive entry size"
    );
    Ok(result)
}

/// Open handles and parsed signatures are private to an ordered revision of
/// the roots. The search catalog and the compiler can use different indexes.
pub(super) struct Set {
    pub roots: Vec<Root>,
    handles: Mutex<VecDeque<(usize, Archive)>>,
    pub declarations: Mutex<crate::declarations::Cache>,
}

impl Set {
    pub fn new(roots: Vec<Root>, handles: VecDeque<(usize, Archive)>) -> Self {
        Self {
            roots,
            handles: Mutex::new(handles),
            declarations: Default::default(),
        }
    }

    pub fn matches(&self, roots: &[Root]) -> bool {
        self.roots.len() == roots.len()
            && self
                .roots
                .iter()
                .zip(roots)
                .all(|(a, b)| a.path == b.path && a.kind == b.kind && a.stamp == b.stamp)
    }

    pub fn path(&self, loc: &Location) -> String {
        format!("jar://{}!/{}", slash(&self.roots[loc.root].path), loc.entry)
    }
    pub fn content(&self, loc: &Location, budget: &Budget) -> Result<Vec<u8>> {
        self.optional(loc, budget)?
            .with_context(|| format!("Archive entry not found: {}", loc.entry))
    }
    pub fn optional(&self, loc: &Location, budget: &Budget) -> Result<Option<Vec<u8>>> {
        self.with_entry(loc, budget, |jar| read(jar, &loc.entry, budget))
    }
    pub fn contains(&self, loc: &Location, budget: &Budget) -> Result<bool> {
        Ok(self.with_entry(loc, budget, |_| Ok(()))?.is_some())
    }
    fn with_entry<T>(
        &self,
        loc: &Location,
        budget: &Budget,
        access: impl FnOnce(&mut Archive) -> Result<T>,
    ) -> Result<Option<T>> {
        budget.check()?;
        validate(&loc.entry)?;
        let mut cache = self
            .handles
            .try_lock_for(budget.remaining())
            .context("Archive busy")?;
        let archive = if let Some(index) = cache.iter().position(|(i, _)| *i == loc.root) {
            cache.remove(index).unwrap().1
        } else {
            load(&self.roots[loc.root], budget)?
        };
        cache.push_front((loc.root, archive));
        cache.truncate(4);
        let jar = &mut cache[0].1;
        if jar.index_for_name(&loc.entry).is_none() {
            return Ok(None);
        }
        access(jar).map(Some)
    }
    pub fn archive_entry(&self, path: &Path, entry: &str) -> Option<Location> {
        self.roots
            .iter()
            .position(|r| r.path == path)
            .map(|root| Location {
                root,
                entry: entry.into(),
            })
    }
}
