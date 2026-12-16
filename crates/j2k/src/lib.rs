//! A staged migration. Parse, resolve callers and compile proposed sources
//! before replacing any file. Project build scripts are never evaluated.
mod batch;
mod callers;
mod emit;
mod hierarchy;
mod verify;

use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, slash};
use rivo_java::Index;
use rivo_project::ProjectModel;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashSet, path::Path, sync::Arc};

#[derive(Deserialize)]
pub struct Request {
    pub file_paths: Vec<String>,
    pub fix_external_usages: Option<bool>,
}

impl Request {
    fn validate(&self, p: &Project, model: &ProjectModel, budget: &Budget) -> Result<Vec<String>> {
        ensure!(!self.file_paths.is_empty(), "No file paths provided.");
        ensure!(
            self.file_paths.len() <= 256,
            "Choose up to 256 sources at once"
        );
        let mut paths = Vec::new();
        let mut seen = HashSet::new();
        let mut module: Option<&rivo_project::Module> = None;
        for raw in &self.file_paths {
            budget.check()?;
            let rel = p.resolve_uri(raw)?;
            let name = slash(&rel);
            ensure!(p.snapshot(&rel)?.is_some(), "File not found: {name}");
            ensure!(
                rel.extension().is_some_and(|s| s == "java"),
                "Not a Java file: {name}"
            );
            let owner = model
                .module_for(Path::new(&rel))
                .context("File does not belong to a module")?;
            ensure!(
                module.is_none_or(|m| std::ptr::eq(m, owner)),
                "All files must belong to the same module."
            );
            module = Some(owner);
            if seen.insert(name.clone()) {
                paths.push(name)
            }
        }
        let owner = module.context("Missing module")?;
        ensure!(
            owner.kotlin_configured,
            "Kotlin is not configured in module '{}', so the converted code would not compile. Configure Kotlin for the module first, then run the conversion again.",
            owner.name
        );
        Ok(paths)
    }
}

pub async fn convert(
    project: Project,
    index: Arc<Index>,
    request: Request,
    budget: Budget,
) -> Result<Value> {
    let _lock = rivo_core::ExclusiveLock::open_or_busy(
        project.cache_dir()?.join("conversion.lock"),
        "Another conversion is already active in this project",
    )?;
    let (p, idx, b) = (project.clone(), index.clone(), budget.clone());
    let (pending, model, stage) = tokio::task::spawn_blocking(move || {
        let model = ProjectModel::discover(&p, &b)?;
        let paths = request.validate(&p, &model, &b)?;
        // A caller can create files and request conversion before the watcher
        // delivers its events. Reconcile all potential callers before planning.
        let snapshot = idx.refresh(&b)?;
        let pending = batch::plan(
            &p,
            &snapshot,
            paths,
            request.fix_external_usages.unwrap_or(true),
            &b,
        )?;
        let stage = verify::stage(&p, &model, &snapshot, &pending, &b)?;
        Ok::<_, anyhow::Error>((pending, model, stage))
    })
    .await??;
    if let Some(stage) = stage {
        stage.check(&model, &budget).await?;
        tokio::task::spawn_blocking(move || {
            project.commit(&pending.changes, &budget)?;
            index.rescan();
            Ok::<_, anyhow::Error>(pending.report())
        })
        .await?
    } else {
        Ok(pending.report())
    }
}
