//! Atomically publish a complete generation. A failed compiler, partial
//! copy or cancelled selection must leave the preceding generation intact.
use super::merge_outputs;
use crate::{idea, paths::SourceSet};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub(super) fn replace(work: &Path, stage: &Path, target: &Path, stamp: &str) -> Result<()> {
    fs::write(stage.join(".rivo-compiled"), stamp)?;
    let old = work.join("previous");
    if target.is_dir() {
        ensure!(
            target.join(".rivo-compiled").is_file(),
            "Unmanaged output in cache"
        );
        fs::rename(target, &old)?;
    }
    if let Err(error) = fs::rename(stage, target) {
        if old.exists() {
            fs::rename(old, target)?;
        }
        return Err(error.into());
    }
    Ok(())
}

fn inherit(from: &Path, to: &Path, skip: &BTreeSet<PathBuf>, budget: &Budget) -> Result<()> {
    let mut queue = vec![from.to_owned()];
    let mut count = 0;
    while let Some(dir) = queue.pop() {
        for entry in fs::read_dir(dir)? {
            budget.check()?;
            let entry = entry?;
            count += 1;
            ensure!(count <= 250_000, "Too many cached IDEA outputs");
            let path = entry.path();
            if skip.contains(&path) {
                continue;
            }
            let dest = to.join(path.strip_prefix(from)?);
            let ty = entry.file_type()?;
            if ty.is_dir() {
                fs::create_dir(&dest)?;
                queue.push(path);
            } else {
                ensure!(ty.is_file(), "Invalid cached compiler output");
                // The compiler has exited. We only replace these links by
                // renaming fresh files. We never write through a shared inode.
                if entry.file_name() == ".rivo-compiled" || fs::hard_link(&path, &dest).is_err() {
                    fs::copy(&path, &dest)?;
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum Mode<'a> {
    Workspace(&'a str),
    Launch,
    Selected,
}

pub(super) fn modules(
    work: &Path,
    target: &Path,
    outputs: BTreeMap<SourceSet, PathBuf>,
    mode: Mode<'_>,
    budget: &Budget,
) -> Result<()> {
    let mut skip = BTreeSet::new();
    if matches!(mode, Mode::Launch) {
        for (set, dir) in &outputs {
            if dir.starts_with(work) {
                skip.insert(target.join(idea::relative(set)));
            }
        }
        if skip.is_empty() {
            return Ok(());
        }
    }
    let next = work.join("classes");
    fs::create_dir(&next)?;
    if !matches!(mode, Mode::Workspace(_)) && target.join("modules").is_dir() {
        ensure!(
            target.join(".rivo-compiled").is_file(),
            "Unmanaged output in cache"
        );
        fs::create_dir(next.join("modules"))?;
        inherit(
            &target.join("modules"),
            &next.join("modules"),
            &skip,
            budget,
        )?;
    }
    for (set, dir) in outputs {
        budget.check()?;
        let dest = next.join(idea::relative(&set));
        if matches!(mode, Mode::Selected) {
            merge_outputs(&dir, &dest, budget)?;
        } else if dir.starts_with(work) {
            fs::create_dir_all(dest.parent().expect("Module output has a parent"))?;
            fs::rename(dir, dest)?;
        } else if matches!(mode, Mode::Workspace(_)) {
            // A fresh generation reuses only unchanged, still existing sets.
            fs::create_dir_all(&dest)?;
            inherit(&dir, &dest, &skip, budget)?;
        }
    }
    budget.check()?;
    let stamp = match mode {
        Mode::Workspace(full) => full,
        _ => "partial",
    };
    replace(work, &next, target, stamp)
}
