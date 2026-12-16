//! Only explicit execution paths reach this adapter. The export is kept
//! separate from noisy or user-controlled build logs.
use super::{Model, Roots, cache, script};
use crate::{OUTPUT_CAP, commands};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};

pub async fn sync(project: &Project, offline: bool, budget: &Budget) -> Result<Model> {
    let _lock = crate::build_lock(project)?;
    export(project, offline, false, None, budget).await
}

pub async fn launch(project: &Project, module: Option<&str>, budget: &Budget) -> Result<Model> {
    let _lock = crate::build_lock(project)?;
    export(project, false, true, module, budget).await
}

/// The caller already holds the project build lock.
pub(crate) async fn for_compile(project: &Project, budget: &Budget) -> Result<Model> {
    let (p, b) = (project.clone(), budget.clone());
    if let Some(model) = tokio::task::spawn_blocking(move || cache::load(&p, &b)).await?? {
        return Ok(model);
    }
    export(project, false, false, None, budget).await
}

async fn export(
    project: &Project,
    offline: bool,
    launch: bool,
    module: Option<&str>,
    budget: &Budget,
) -> Result<Model> {
    budget.check()?;
    let before = if launch {
        None
    } else {
        let (p, b) = (project.clone(), budget.clone());
        Some(tokio::task::spawn_blocking(move || cache::input(&p, &b)).await??)
    };
    let temp = tempfile::Builder::new()
        .prefix("gradle-import-")
        .tempdir_in(project.cache_dir()?)?;
    let file = temp.path().join("source-sets.json");
    let mut command = commands::gradle(project)?;
    if let Some(name) = module {
        command.arg(format!("-Drivo.model.project={name}"));
    }
    if offline {
        command.arg("--offline");
    }
    if super::distribution_major(project)?.is_some_and(|v| v >= 7) {
        command.arg("--no-configuration-cache");
    }
    command
        .arg("--init-script")
        .arg(script(include_str!("../../gradle/source-sets.gradle"))?)
        .arg(format!("-Drivo.model.output={}", file.display()))
        .arg(format!("-Drivo.model.launch={launch}"))
        .arg(":rivoExportSourceSets");
    let output = rivo_process::run(command, budget, OUTPUT_CAP).await?;
    ensure!(!output.timed_out, "Gradle import timed out");
    ensure!(
        output.success(),
        "Gradle could not export JVM source sets (exit {:?}). Check the build, selected SDK and offline dependencies.",
        output.code
    );
    let (p, b) = (project.clone(), budget.clone());
    tokio::task::spawn_blocking(move || {
        b.check()?;
        let cache_dir = Project::open(temp.path())?;
        let data = cache_dir
            .bytes("source-sets.json", cache::MAX_MODEL)
            .context("Gradle did not produce a bounded source set model")?;
        let model: Model = serde_json::from_slice(&data).context("Invalid Gradle export")?;
        let roots = Roots::new(&p);
        model.validate(&p, &roots, &b)?;
        if let Some(before) = before {
            cache::publish(&p, model, &roots, before, &b)
        } else {
            Ok(model)
        }
    })
    .await?
}
