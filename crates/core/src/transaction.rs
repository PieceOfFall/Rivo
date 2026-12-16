//! Checked batches of source edits. Cooperating writers use a project lock.
//! Revalidation and guarded rollback protect unrelated changes made outside Rivo.
use crate::{Budget, MAX_FILE_BYTES, Project, slash};
use anyhow::{Context, Result, bail, ensure};
use cap_std::fs::{Dir, OpenOptions, Permissions};
use std::collections::BTreeSet;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct Change {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
}
impl Change {
    pub fn new(path: impl Into<PathBuf>, before: Option<&str>, after: Option<&str>) -> Self {
        Self {
            path: path.into(),
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
        }
    }
    pub fn reverse(&self) -> Self {
        Self {
            path: self.path.clone(),
            before: self.after.clone(),
            after: self.before.clone(),
        }
    }
}

impl Project {
    pub fn cache_base() -> Result<PathBuf> {
        std::env::var_os("RIVO_CACHE_DIR")
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|d| d.cache_dir().join("rivo")))
            .context("Set RIVO_CACHE_DIR to a writable directory")
    }
    pub fn cache_dir(&self) -> Result<PathBuf> {
        let base = Self::cache_base()?;
        let key = blake3::hash(self.root().as_os_str().as_encoded_bytes()).to_hex();
        let dir = base.join("projects").join(key.as_str());
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("Cannot create cache directory {}", dir.display()))?;
        Ok(dir)
    }

    pub fn snapshot(&self, path: impl AsRef<Path>) -> Result<Option<String>> {
        let path = self.relative(path)?;
        match self.dir.symlink_metadata(&path) {
            Ok(_) => self.text(path).map(Some),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn create_file(
        &self,
        path: &str,
        text: Option<&str>,
        overwrite: bool,
        budget: &Budget,
    ) -> Result<()> {
        let before = self.snapshot(path)?;
        ensure!(
            before.is_none() || overwrite,
            "File already exists: {path}. Specify 'overwrite=true' to overwrite it"
        );
        let after = text.or(before.as_deref()).unwrap_or_default();
        self.commit(&[Change::new(path, before.as_deref(), Some(after))], budget)
    }

    /// Publish a new file at the root atomically. A hard link is a no-replace
    /// operation, so another exporter or editor cannot lose an existing file.
    pub fn create_export(
        &self,
        name: &str,
        extension: &str,
        bytes: &[u8],
        budget: &Budget,
    ) -> Result<PathBuf> {
        budget.check()?;
        ensure!(
            !name.trim().is_empty()
                && name == name.trim()
                && name.len() <= 200
                && !name.contains(['/', '\\', '.', ':', '*', '?', '"', '<', '>', '|'])
                && !name.chars().any(char::is_control),
            "fileName must be a bare name without a directory or extension"
        );
        ensure!(
            !extension.is_empty()
                && extension.len() <= 16
                && extension.bytes().all(|c| c.is_ascii_alphanumeric()),
            "Invalid file extension"
        );
        ensure!(bytes.len() <= 64 * 1024 * 1024, "Export exceeds 64 MiB");
        let temp = PathBuf::from(format!(".rivo-{}.tmp", Uuid::new_v4()));
        let mut file = self
            .dir
            .open_with(&temp, OpenOptions::new().create_new(true).write(true))?;
        let staged = Staged {
            dir: &self.dir,
            path: temp,
        };
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        for n in 0..=9999 {
            budget.check()?;
            let suffix = if n == 0 {
                String::new()
            } else {
                format!("_v{n}")
            };
            let path = format!("{name}{suffix}.{extension}");
            match self.dir.hard_link(&staged.path, &self.dir, &path) {
                Ok(()) => return Ok(self.root().join(path)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        bail!("Too many exports with the same name")
    }

    pub fn commit(&self, changes: &[Change], budget: &Budget) -> Result<()> {
        budget.check()?;
        if changes.is_empty() {
            return Ok(());
        }
        let _lock = crate::ExclusiveLock::open_or_busy(
            self.cache_dir()?.join("edits.lock"),
            "Another edit is in progress, retry with a fresh snapshot",
        )?;
        let mut seen = BTreeSet::new();
        let mut total = 0u64;
        let mut plan = Vec::new();
        for change in changes {
            budget.check()?;
            let path = self.relative(&change.path)?;
            ensure!(path != Path::new("."), "Cannot replace the project root");
            ensure!(
                seen.insert(path.clone()),
                "Duplicate edit for {}",
                path.display()
            );
            self.check_parent(&path)?;
            let before = self.snapshot(&path)?;
            ensure!(
                before == change.before,
                "Edit conflict: {} changed",
                slash(&path)
            );
            if before == change.after {
                continue;
            }
            let bytes = change.after.as_ref().map_or(0, String::len) as u64;
            ensure!(bytes <= MAX_FILE_BYTES, "Edited file is too large");
            total += bytes + before.as_ref().map_or(0, String::len) as u64;
            ensure!(total <= 128 * 1024 * 1024, "Edit batch exceeds 128 MiB");
            let permissions = if before.is_some() {
                let perm = self.dir.metadata(&path)?.permissions();
                ensure!(!perm.readonly(), "Read-only file: {}", slash(&path));
                Some(perm)
            } else {
                None
            };
            plan.push((change, path, permissions));
        }
        let mut created_dirs = vec![];
        for (i, (change, path, perms)) in plan.iter().enumerate() {
            let result = budget
                .check()
                .and_then(|_| self.ensure_parent(path, &mut created_dirs))
                .and_then(|_| {
                    self.install(
                        path,
                        change.before.as_deref(),
                        change.after.as_deref(),
                        perms.clone(),
                    )
                });
            if let Err(cause) = result {
                let mut conflicts = Vec::new();
                for (prev, original, mode) in plan[..i].iter().rev() {
                    if let Err(e) = self.install(
                        original,
                        prev.after.as_deref(),
                        prev.before.as_deref(),
                        mode.clone(),
                    ) {
                        conflicts.push(format!("{}: {e:#}", slash(original)));
                    }
                }
                for dir in created_dirs.iter().rev() {
                    // Only empty directories that this batch created may be removed.
                    if let Err(e) = self.dir.remove_dir(dir)
                        && !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty)
                    {
                        conflicts.push(format!("{}: {e}", slash(dir)));
                    }
                }
                if !conflicts.is_empty() {
                    bail!(
                        "Edit failed: {cause:#}. Could not safely roll back: {}",
                        conflicts.join(", ")
                    );
                }
                return Err(cause).with_context(|| format!("Edit aborted at {}", path.display()));
            }
        }
        Ok(())
    }

    fn check_parent(&self, path: &Path) -> Result<()> {
        for dir in path
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            match self.dir.symlink_metadata(dir) {
                Ok(meta) => ensure!(
                    meta.is_dir(),
                    "Refusing non-directory or symlink: {}",
                    dir.display()
                ),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    fn ensure_parent(&self, path: &Path, created: &mut Vec<PathBuf>) -> Result<()> {
        let parents: Vec<_> = path
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        for parent in parents.into_iter().rev() {
            match self.dir.create_dir(parent) {
                Ok(()) => created.push(parent.to_owned()),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => ensure!(
                    self.dir.symlink_metadata(parent)?.is_dir(),
                    "Parent directory changed"
                ),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn install(
        &self,
        path: &Path,
        expected: Option<&str>,
        contents: Option<&str>,
        perms: Option<Permissions>,
    ) -> Result<()> {
        self.check_parent(path)?;
        let staged = if let Some(body) = contents {
            let temp = path.with_file_name(format!(".rivo-{}.tmp", Uuid::new_v4()));
            let mut file = self
                .dir
                .open_with(&temp, OpenOptions::new().create_new(true).write(true))?;
            let staged = Staged {
                dir: &self.dir,
                path: temp,
            };
            if let Some(permissions) = perms {
                file.set_permissions(permissions)?
            }
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
            Some(staged)
        } else {
            None
        };
        ensure!(
            self.snapshot(path)?.as_deref() == expected,
            "Concurrent edit detected in {}",
            path.display()
        );
        match staged {
            None => self.dir.remove_file(path)?,
            Some(temp) if expected.is_none() => self.dir.hard_link(&temp.path, &self.dir, path)?,
            Some(temp) => self.dir.rename(&temp.path, &self.dir, path)?,
        }
        Ok(())
    }
}

struct Staged<'a> {
    dir: &'a Dir,
    path: PathBuf,
}
impl Drop for Staged<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.dir.remove_file(&self.path)
            && e.kind() != ErrorKind::NotFound
        {
            eprintln!("Could not remove staging file {}: {e}", self.path.display());
        }
    }
}
