//! Overlay trusted, previously exported JVM source sets onto the read-only
//! build descriptor model. This does not start Gradle.
use super::{Model, load};
use anyhow::Result;
use rivo_core::{Budget, Project, slash};
use rivo_project::{BuildSystem, Module, ProjectModel};
use std::path::PathBuf;

pub fn workspace(p: &Project, budget: &Budget) -> Result<(ProjectModel, Option<Model>)> {
    let mut workspace = ProjectModel::discover(p, budget)?;
    if workspace.system != BuildSystem::Gradle {
        return Ok((workspace, None));
    }
    let Some(imported) = load(p, budget)? else {
        return Ok((workspace, None));
    };
    let relative = |path: &PathBuf| -> Result<String> { Ok(slash(&p.relative(path)?)) };
    for source in &imported.modules {
        budget.check()?;
        let dir = relative(&source.dir)?;
        let target = if let Some(module) = workspace
            .modules
            .iter_mut()
            .find(|m| m.name == source.key() || m.dir == dir)
        {
            module
        } else {
            workspace.modules.push(Module::new(source.key(), &dir, ""));
            workspace.modules.last_mut().unwrap()
        };
        target.name = source.key().to_owned();
        target.dir = dir;
        if let Some(release) = source.release {
            target.java_version = Some(release.to_string());
        }
        target.test_java_version = source
            .test_release
            .filter(|release| Some(*release) != source.release)
            .map(|v| v.to_string());
        target.sources = source.sources.iter().map(relative).collect::<Result<_>>()?;
        target.tests = source.tests.iter().map(relative).collect::<Result<_>>()?;
    }
    Ok((workspace, Some(imported)))
}
