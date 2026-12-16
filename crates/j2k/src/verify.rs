use crate::batch::Batch;
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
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

fn schedule(scheduled: &mut BTreeSet<u32>, file: u32) -> Result<bool> {
    let fresh = scheduled.insert(file);
    ensure!(
        scheduled.len() <= 2048,
        "Too many source dependencies to verify in one conversion"
    );
    Ok(fresh)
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
    let mut scheduled = BTreeSet::new();
    let mut resolver = Resolver::new(db);
    for edit in &batch.changes {
        budget.check()?;
        if edit.before.is_some() {
            let file = db.file(&rivo_core::slash(&edit.path))?;
            schedule(&mut scheduled, file)?;
            changed.insert(file);
            if edit.after.is_none() {
                // A caller can be unchanged and still lose its JVM signature
                // or a Kotlin synthetic property. Check it even when external
                // edits were explicitly disabled.
                for (index, symbol) in db.unit(file).symbols.iter().enumerate() {
                    if !symbol.kind.is_type() || symbol.owner.is_some() {
                        continue;
                    }
                    let id = SymbolId {
                        file,
                        local: index as u32,
                    };
                    let uses = resolver.usages(id.into(), budget)?;
                    for r in uses.references.into_iter().chain(uses.ambiguous) {
                        schedule(&mut scheduled, r.file)?;
                    }
                }
            }
        }
        if let Some(text) = &edit.after {
            save(&edit.path, text)?;
        }
    }
    // Include source dependencies by resolved reference, without running a
    // wrapper or giving a project-specified annotation processor control.
    let mut queue = scheduled.iter().copied().collect::<VecDeque<_>>();
    while let Some(file) = queue.pop_front() {
        budget.check()?;
        if !changed.contains(&file) {
            let src = &db.files[file as usize];
            save(Path::new(&src.path), &src.checked_text(p)?)?;
        }
        for local in 0..db.unit(file).refs.len() {
            if local % 128 == 0 {
                budget.check()?
            }
            if let Some(d) = resolver.definition(RefId {
                file,
                local: local as u32,
            }) && schedule(&mut scheduled, d.symbol.file)?
            {
                queue.push_back(d.symbol.file);
            }
        }
    }
    let classpath = rivo_toolchain::classpath_dirs(p, model, true)?;
    Ok(Some(Stage {
        root,
        classpath,
        _dir: dir,
    }))
}
