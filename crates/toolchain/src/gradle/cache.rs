//! Read-only callers can reuse a successful import. Editing build metadata
//! (even with preserved mtime) or replacing a cached JAR invalidates the view.
use super::{Model, Roots, inputs};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Write, path::PathBuf};

const FILE: &str = "gradle-source-sets-v1.json";
pub(super) const MAX_MODEL: u64 = 24 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Stored {
    input: String,
    build_files: Vec<PathBuf>,
    artifacts: String,
    model: Model,
}

pub(super) fn input(p: &Project, budget: &Budget) -> Result<String> {
    inputs::digest(p, &inputs::scan(p, budget)?, budget)
}

fn artifacts(model: &Model, roots: &Roots, budget: &Budget) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    let mut seen = BTreeSet::new();
    for e in model
        .modules
        .iter()
        .flat_map(|m| m.paths.values())
        .flatten()
    {
        if e.project.is_some()
            || e.file.extension().is_none_or(|x| x != "jar")
            || !seen.insert(&e.file)
        {
            continue;
        }
        budget.check()?;
        let p = roots
            .owner(&e.file)
            .context("Unapproved Gradle artifact location")?;
        let stamp = p.stamp(&e.file, 512 << 20)?;
        hash.update(e.file.as_os_str().as_encoded_bytes());
        hash.update(
            stamp
                .cache_key()
                .context("Missing artifact timestamp")?
                .as_bytes(),
        );
    }
    Ok(hash.finalize().to_hex().to_string())
}

pub(super) fn publish(
    p: &Project,
    model: Model,
    roots: &Roots,
    before: String,
    budget: &Budget,
) -> Result<Model> {
    let build_files = inputs::scan(p, budget)?;
    ensure!(
        before == inputs::digest(p, &build_files, budget)?,
        "Gradle build inputs changed during import. Run sync_gradle_project again"
    );
    let stored = Stored {
        input: before,
        build_files,
        artifacts: artifacts(&model, roots, budget)?,
        model,
    };
    let bytes = serde_json::to_vec(&stored)?;
    ensure!(
        bytes.len() as u64 <= MAX_MODEL,
        "Gradle model exceeds 24 MiB"
    );
    let dir = p.cache_dir()?;
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    file.write_all(&bytes)?;
    budget.check()?;
    file.persist(dir.join(FILE))?;
    Ok(stored.model)
}

pub fn load(p: &Project, budget: &Budget) -> Result<Option<Model>> {
    budget.check()?;
    let dir = p.cache_dir()?;
    if !dir.join(FILE).is_file() {
        return Ok(None);
    }
    let cache = Project::open(dir)?;
    let Ok(bytes) = cache.bytes(FILE, MAX_MODEL) else {
        return Ok(None);
    };
    let Ok(stored) = serde_json::from_slice::<Stored>(&bytes) else {
        return Ok(None);
    };
    let roots = Roots::new(p);
    if stored.model.validate(p, &roots, budget).is_err()
        || !inputs::current(p, &stored.model, &stored.build_files, &stored.input, budget)
            .unwrap_or(false)
        || artifacts(&stored.model, &roots, budget).ok().as_ref() != Some(&stored.artifacts)
    {
        budget.check()?;
        return Ok(None);
    }
    Ok(Some(stored.model))
}
