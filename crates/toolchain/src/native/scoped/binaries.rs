//! Cache local classpath identities during planning. Changes to an inlined
//! constant must invalidate a downstream class even with preserved mtime.
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(super) struct Binaries<'a> {
    project: &'a Project,
    repository: Option<Project>,
    kotlin: Vec<PathBuf>,
    memo: BTreeMap<PathBuf, blake3::Hash>,
    entries: usize,
}

impl<'a> Binaries<'a> {
    pub(super) fn new(project: &'a Project) -> Self {
        Self {
            project,
            repository: crate::maven::repository(),
            kotlin: crate::commands::kotlin_libs(),
            memo: BTreeMap::new(),
            entries: 0,
        }
    }
    pub(super) fn identify(&mut self, path: &Path, budget: &Budget) -> Result<blake3::Hash> {
        if let Some(stamp) = self.memo.get(path) {
            return Ok(*stamp);
        }
        let tools;
        let owner = if path.starts_with(self.project.root()) {
            self.project
        } else if let Some(repo) = self
            .repository
            .as_ref()
            .filter(|r| path.starts_with(r.root()))
        {
            repo
        } else {
            ensure!(
                self.kotlin.iter().any(|jar| jar == path),
                "Unknown compiler classpath owner"
            );
            tools = Project::open(
                path.parent()
                    .ok_or_else(|| anyhow::anyhow!("Missing tools directory"))?,
            )?;
            &tools
        };
        let mut hash = blake3::Hasher::new();
        if path.is_dir() {
            // Class directories are already resolved beneath a project
            // capability when constructing the IDEA classpath.
            let root = owner.subproject(&rivo_core::slash(path.strip_prefix(owner.root())?))?;
            let mut stack = vec![PathBuf::from(".")];
            while let Some(dir) = stack.pop() {
                budget.check()?;
                self.entries += 1;
                ensure!(self.entries <= 100_000, "Too many classpath entries");
                for file in root.direct_files(&dir, budget)? {
                    if file
                        .extension()
                        .is_some_and(|s| s == "class" || s == "kotlin_module")
                    {
                        self.entries += 1;
                        ensure!(self.entries <= 100_000, "Too many classpath entries");
                        super::revisions::add(&mut hash, file.as_os_str().as_encoded_bytes());
                        hash.update(&root.content_hash(file, rivo_core::MAX_FILE_BYTES)?);
                    }
                }
                stack.extend(root.direct_dirs(dir, budget)?);
                ensure!(stack.len() <= 100_000, "Too many classpath directories");
            }
        } else {
            identify_file(&mut hash, owner, path, budget)?;
        }
        let stamp = hash.finalize();
        self.memo.insert(path.to_owned(), stamp);
        Ok(stamp)
    }
}

fn identify_file(
    hash: &mut blake3::Hasher,
    root: &Project,
    path: &Path,
    budget: &Budget,
) -> Result<()> {
    use std::io::Read;
    budget.check()?;
    #[cfg(unix)]
    if let Some(stamp) = root.stamp(path, 512 << 20)?.cache_key() {
        // FileStamp on Unix includes device, inode and ctime with nanos.
        hash.update(stamp.as_bytes());
        return Ok(());
    }
    let mut file = root.open_regular(path, 512 << 20)?;
    let mut buf = vec![0; 128 * 1024];
    loop {
        budget.check()?;
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        hash.update(&buf[..n]);
    }
}
