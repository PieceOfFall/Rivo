//! Walk the workspace during sync, then hash the recorded build files and
//! look for new scripts in their directories and the JVM project roots.
//! Ordinary Java and Kotlin package trees are not walked on a cache hit.
use super::Model;
use anyhow::{Result, ensure};
use rivo_core::{Budget, MAX_FILE_BYTES, Project};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

fn logic(path: &Path) -> bool {
    path.starts_with("buildSrc") || path.starts_with("build-logic")
}

fn relevant(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|s| s.to_str()),
        Some(
            "gradle.properties"
                | "local.properties"
                | "gradle.lockfile"
                | "gradle-wrapper.properties"
                | "gradle-wrapper.jar"
                | "gradlew"
                | "gradlew.bat"
        )
    ) || path.to_string_lossy().ends_with(".gradle.kts")
        || path.extension().is_some_and(|s| {
            s == "gradle" || s == "toml" || s == "lockfile" || s == "pom" || s == "module"
        })
        || logic(path)
}

pub(super) fn scan(p: &Project, budget: &Budget) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in p.walk_build_inputs() {
        budget.check()?;
        let entry = entry?;
        if entry.file_type().is_some_and(|ty| ty.is_file()) {
            let path = entry.path().strip_prefix(p.root())?;
            if relevant(path) {
                ensure!(files.len() < 16384, "Too many Gradle build inputs");
                files.push(path.to_owned());
            }
        }
    }
    Ok(files)
}

pub(super) fn digest(p: &Project, files: &[PathBuf], budget: &Budget) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    hash.update(p.root().as_os_str().as_encoded_bytes());
    hash.update(&[0]);
    if let Some(sdk) = crate::jdk::java_home() {
        hash.update(sdk.as_os_str().as_encoded_bytes());
    }
    let mut size = 0;
    for path in files {
        budget.check()?;
        let content = p.bytes(path, MAX_FILE_BYTES)?;
        size += content.len();
        ensure!(size <= 64 << 20, "Gradle build inputs exceed 64 MiB");
        hash.update(&[0]);
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update(blake3::hash(&content).as_bytes());
    }
    Ok(hash.finalize().to_hex().to_string())
}

pub(super) fn current(
    p: &Project,
    model: &Model,
    known: &[PathBuf],
    expected: &str,
    budget: &Budget,
) -> Result<bool> {
    if known.len() > 16384
        || known.iter().any(|f| !relevant(f))
        || digest(p, known, budget)? != expected
    {
        return Ok(false);
    }
    let paths = known.iter().map(PathBuf::as_path).collect::<BTreeSet<_>>();
    let mut dirs = BTreeSet::from([PathBuf::from(".")]);
    for module in &model.modules {
        dirs.insert(p.relative(&module.dir)?);
    }
    for path in known {
        if !logic(path)
            && let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty())
        {
            dirs.insert(dir.to_path_buf());
        }
    }
    for dir in dirs {
        budget.check()?;
        if p.direct_files(&dir, budget)?
            .into_iter()
            .any(|path| relevant(&path) && !paths.contains(path.as_path()))
        {
            return Ok(false);
        }
    }
    for name in ["gradle", "buildSrc", "build-logic"] {
        if let Ok(sub) = p.subproject(name) {
            for entry in sub.walk_build_inputs() {
                budget.check()?;
                let entry = entry?;
                if !entry.file_type().is_some_and(|ty| ty.is_file()) {
                    continue;
                }
                let path = Path::new(name).join(entry.path().strip_prefix(sub.root())?);
                if relevant(&path) && !paths.contains(path.as_path()) {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}
