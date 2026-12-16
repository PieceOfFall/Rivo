use crate::batch::Batch;
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot};
use rivo_project::ProjectModel;
use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

pub(super) struct Stage {
    root: Project,
    classpath: Vec<PathBuf>,
    _dir: tempfile::TempDir,
}

impl Stage {
    pub async fn check(self, model: &ProjectModel, budget: &Budget) -> Result<()> {
        let report =
            rivo_toolchain::verify_sources(&self.root, model, self.classpath, budget).await?;
        budget.check()?;
        if !report.is_success {
            let details = report
                .problems
                .iter()
                .filter(|p| p.kind == "ERROR")
                .take(8)
                .map(|p| {
                    format!(
                        "{}:{} {}",
                        p.file.as_deref().unwrap_or("compiler"),
                        p.line.unwrap_or_default(),
                        p.message
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            anyhow::bail!("Converted sources did not compile. No files changed.\n{details}");
        }
        Ok(())
    }
}

pub(super) fn stage(
    p: &Project,
    model: &ProjectModel,
    db: &Snapshot,
    batch: &Batch,
    budget: &Budget,
) -> Result<Option<Stage>> {
    if batch.changes.is_empty() {
        return Ok(None);
    }
    let dir = tempfile::Builder::new().prefix("rivo-j2k-").tempdir()?;
    let root = Project::open(dir.path())?;
    let mut size = 0;
    let mut save = |path: &Path, source: &str| -> Result<()> {
        size += source.len();
        ensure!(
            size <= 64 * 1024 * 1024,
            "Conversion verification exceeds 64 MiB"
        );
        let path = root.root().join(root.relative(path)?);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, source)?;
        Ok(())
    };
    let mut changed = BTreeSet::new();
    let mut queue = VecDeque::new();
    for edit in &batch.changes {
        budget.check()?;
        if edit.before.is_some() {
            let file = db.file(&rivo_core::slash(&edit.path))?;
            queue.push_back(file);
            changed.insert(file);
        }
        if let Some(text) = &edit.after {
            save(&edit.path, text)?;
        }
    }
    // Include source dependencies by resolved reference, without running a
    // wrapper or giving a project-specified annotation processor control.
    let mut resolver = Resolver::new(db);
    let mut seen = BTreeSet::new();
    while let Some(file) = queue.pop_front() {
        budget.check()?;
        if !seen.insert(file) {
            continue;
        }
        ensure!(
            seen.len() <= 2048,
            "Too many source dependencies to verify in one conversion"
        );
        if !changed.contains(&file) {
            let src = &db.files[file as usize];
            save(Path::new(&src.path), &src.checked_text(p)?)?;
        }
        let mut next = BTreeSet::new();
        for local in 0..db.unit(file).refs.len() {
            if local % 128 == 0 {
                budget.check()?
            }
            if let Some(d) = resolver.definition(RefId {
                file,
                local: local as u32,
            }) && !seen.contains(&d.symbol.file)
            {
                next.insert(d.symbol.file);
            }
        }
        queue.extend(next);
    }
    let classpath = rivo_toolchain::classpath_dirs(p, model, true)?;
    Ok(Some(Stage {
        root,
        classpath,
        _dir: dir,
    }))
}
