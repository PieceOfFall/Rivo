//! Use the variants selected by Gradle, including transitives and file
//! dependencies. Scope test-only resources separately for framework analysis.
use crate::roots::{Kind, Roots};
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_toolchain::gradle::{self, Model, Scope};
use std::{collections::HashSet, path::Path};

pub(super) fn discover(
    roots: &mut Roots,
    project: &Project,
    model: &Model,
    budget: &Budget,
) -> Result<()> {
    let repositories = gradle::Roots::new(project);
    let mut seen = HashSet::new();
    for scope in [
        Scope::Compile,
        Scope::Runtime,
        Scope::TestCompile,
        Scope::Test,
    ] {
        let kind = if matches!(scope, Scope::Test | Scope::TestCompile) {
            Kind::Test
        } else {
            Kind::Standard
        };
        for module in &model.modules {
            for entry in module.paths.get(&scope).into_iter().flatten() {
                budget.check()?;
                let binary = &entry.file;
                if entry.project.is_some()
                    || binary.extension().is_none_or(|x| x != "jar")
                    || !seen.insert(binary)
                {
                    continue;
                }
                let owner = repositories
                    .owner(binary)
                    .context("Invalid Gradle library root")?;
                sources(roots, owner, binary, &kind, budget)?;
                roots.add(owner, binary, kind.clone())?;
            }
        }
    }
    Ok(())
}

fn sha1(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(super) fn sources(
    roots: &mut Roots,
    owner: &Project,
    binary: &Path,
    kind: &Kind,
    budget: &Budget,
) -> Result<()> {
    let Some(dir) = binary.parent() else {
        return Ok(());
    };
    let Some(stem) = binary.file_stem().and_then(|s| s.to_str()) else {
        return Ok(());
    };
    let name = format!("{stem}-sources.jar");
    roots.add(owner, dir.join(&name), kind.clone())?;
    // In files-2.1 binary and source archives occupy distinct checksum folders.
    if sha1(dir)
        && let Some(base) = dir.parent().filter(|p| p.starts_with(owner.root()))
    {
        for other in owner
            .direct_dirs(base, budget)?
            .into_iter()
            .filter(|d| sha1(d))
            .take(64)
        {
            roots.add(owner, other.join(&name), kind.clone())?;
        }
    }
    Ok(())
}
