//! Resolve requested inputs before invoking a compiler. IDEA resource roots
//! are visible directly on the runtime classpath, including edits made after
//! a successful build. Data files do not require a Java compiler invocation.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, slash};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

pub(super) fn sources(p: &Project, paths: &[String], budget: &Budget) -> Result<Vec<String>> {
    ensure!(paths.len() <= 60_000, "Too many selected files");
    let mut selected = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    let mut consider = |file: PathBuf| -> Result<()> {
        budget.check()?;
        if file.extension().is_some_and(|s| s == "java" || s == "kt") {
            selected.insert(slash(&file));
            ensure!(selected.len() <= 60_000, "Too many selected sources");
        } else {
            // There is no compile task for a plain resource. Still check that
            // it is a readable regular file within the project capability.
            p.open_regular(file, u64::MAX)?;
        }
        Ok(())
    };
    for name in paths {
        budget.check()?;
        let path = p.resolve_uri(name)?;
        if p.require_file(&path).is_ok() {
            consider(path)?;
            continue;
        }
        let dir = p.subproject(name).map_err(|err| {
            if err
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                anyhow::anyhow!("File not found: {}", p.root().join(&path).display())
            } else {
                err
            }
        })?;
        dirs.insert(dir.root().strip_prefix(p.root())?.to_owned());
    }
    let mut covered = None::<PathBuf>;
    for dir in dirs {
        if covered.as_ref().is_some_and(|root| dir.starts_with(root)) {
            continue;
        }
        let subtree = p.subproject(if dir == Path::new("") {
            "."
        } else {
            dir.to_str().context("Invalid project path")?
        })?;
        for entry in subtree.walk(false) {
            budget.check()?;
            let entry = entry?;
            if entry.file_type().is_some_and(|t| t.is_file()) {
                consider(p.relative(entry.path())?)?;
            }
        }
        covered = Some(dir);
    }
    Ok(selected.into_iter().collect())
}

pub(super) fn files(
    p: &Project,
    req: &crate::BuildRequest,
    budget: &Budget,
) -> Result<Vec<PathBuf>> {
    let files = if !req.files_to_rebuild.is_empty() {
        req.files_to_rebuild
            .iter()
            .map(|name| p.resolve_uri(name))
            .collect::<Result<Vec<_>>>()?
    } else {
        p.files(false, budget)?
            .into_iter()
            .filter(|path| path.extension().is_some_and(|s| s == "java" || s == "kt"))
            .collect()
    };
    ensure!(files.len() <= 60_000, "Too many sources to compile");
    Ok(files)
}
