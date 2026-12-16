use super::{Body, MAX_BATCH, Operation, Policy, hunks};
use crate::{Budget, Change, MAX_FILE_BYTES, Project, slash};
use anyhow::{Result, ensure};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(super) struct Batch {
    pub changes: Vec<Change>,
    pub errors: Vec<String>,
}

/// A path is read from disk once. Successful edits supersede the current
/// version. Earlier changes are never published while later hunks are pending.
#[derive(Default)]
struct Staged {
    files: BTreeMap<PathBuf, Change>,
    bytes: usize,
    processed: usize,
}

impl Batch {
    pub fn evaluate(
        project: &Project,
        operations: &[Operation<'_>],
        policy: Policy,
        budget: &Budget,
    ) -> Result<Self> {
        let mut staged = Staged::default();
        let mut errors = Vec::new();
        for operation in operations {
            budget.check()?;
            if let Some(failure) = staged.evaluate(project, operation, policy, budget)? {
                let path = operation
                    .from
                    .as_ref()
                    .or(operation.to.as_ref())
                    .expect("parsed path");
                ensure!(policy == Policy::Idea, "{}: {failure}", slash(path));
                errors.push(format!("{}: {failure}", slash(path)));
            }
        }
        budget.check()?;
        Ok(Self {
            changes: staged
                .files
                .into_values()
                .filter(|edit| edit.before != edit.after)
                .collect(),
            errors,
        })
    }
}

impl Staged {
    fn load(&mut self, p: &Project, path: &Path) -> Result<()> {
        if !self.files.contains_key(path) {
            let before = p.snapshot(path)?;
            self.bytes += 2 * before.as_ref().map_or(0, String::len);
            ensure!(self.bytes <= MAX_BATCH, "Patch batch is too large");
            self.files.insert(
                path.to_owned(),
                Change {
                    path: path.to_owned(),
                    after: before.clone(),
                    before,
                },
            );
        }
        Ok(())
    }

    fn update(&mut self, path: &Path, after: Option<String>) -> Result<()> {
        let edit = self.files.get_mut(path).expect("snapshot loaded");
        let size = after.as_ref().map_or(0, String::len);
        ensure!(size as u64 <= MAX_FILE_BYTES, "Edited file is too large");
        self.bytes -= edit.after.as_ref().map_or(0, String::len);
        self.bytes += size;
        ensure!(self.bytes <= MAX_BATCH, "Patch batch is too large");
        edit.after = after;
        Ok(())
    }

    fn evaluate(
        &mut self,
        project: &Project,
        op: &Operation<'_>,
        policy: Policy,
        budget: &Budget,
    ) -> Result<Option<String>> {
        let (source, dest) = (op.from.as_deref(), op.to.as_deref());
        if let Some(path) = source {
            self.load(project, path)?;
            if self.files[path].after.is_none() {
                return Ok(Some(format!("File not found: {}", slash(path))));
            }
        }
        if let Some(path) = dest
            && dest != source
        {
            self.load(project, path)?;
            if self.files[path].after.is_some() {
                return Ok(Some(format!("File already exists: {}", slash(path))));
            }
        }
        let before = source
            .and_then(|path| self.files[path].after.as_deref())
            .unwrap_or_default();
        self.processed += before.len();
        ensure!(self.processed <= MAX_BATCH, "Patch batch is too large");
        let updated = match &op.body {
            Body::Add(content) => content.clone(),
            Body::Delete => String::new(),
            Body::Edit(hunks) => {
                let Some(after) = hunks::apply(before, hunks, policy, budget)? else {
                    return Ok(Some("Hunk context not found".to_owned()));
                };
                ensure!(
                    dest.is_some() || after.is_empty(),
                    "Deletion must remove the entire file"
                );
                after
            }
        };
        if let Some(path) = source
            && dest != source
        {
            self.update(path, None)?;
        }
        if let Some(path) = dest {
            self.update(path, Some(updated))?;
        }
        Ok(None)
    }
}
