//! Trusted project compilation and JVM toolchain discovery. Native analysis
//! never starts a compiler implicitly.
pub mod artifacts;
pub mod chrome;
pub mod commands;
mod diagnostics;
pub mod doctor;
pub mod gradle;
pub mod idea;
pub mod jdk;
pub mod maven;
mod native;
mod paths;

pub use diagnostics::Problem;
pub use native::verify_sources;

use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_process::{Output, run};
use rivo_project::{BuildSystem, ProjectModel};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const OUTPUT_CAP: usize = 4 * 1024 * 1024;

#[derive(Default, Deserialize, Debug, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct BuildRequest {
    pub rebuild: bool,
    pub files_to_rebuild: Vec<String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub is_success: bool,
    pub problems: Vec<Problem>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub timed_out: bool,
}
impl Report {
    pub fn from_output(project: &Project, out: &Output) -> Self {
        Self {
            is_success: out.success(),
            problems: Problem::parse(project, out),
            timed_out: out.timed_out,
        }
    }
}

pub fn output_dir(project: &Project) -> Result<PathBuf> {
    Ok(project.cache_dir()?.join("jvm").join("classes"))
}

fn build_lock(project: &Project) -> Result<rivo_core::ExclusiveLock> {
    rivo_core::ExclusiveLock::open_or_busy(
        project.cache_dir()?.join("build.lock"),
        "A build is already active for this project",
    )
}

pub async fn build(
    project: &Project,
    model: &ProjectModel,
    request: &BuildRequest,
    budget: &Budget,
) -> Result<Report> {
    budget.check()?;
    let _lock = build_lock(project)?;
    if !request.files_to_rebuild.is_empty()
        || matches!(model.system, BuildSystem::Plain | BuildSystem::Idea)
    {
        return native::compile(project, model, request, budget).await;
    }
    let cmd = match model.system {
        BuildSystem::Maven => {
            let mut cmd = commands::maven(project)?;
            if request.rebuild {
                cmd.arg("clean");
            }
            cmd.args(["-DskipTests", "test-compile"]);
            cmd
        }
        BuildSystem::Gradle => {
            let mut cmd = commands::gradle(project)?;
            if request.rebuild {
                cmd.arg("clean");
            }
            cmd.arg("testClasses");
            cmd
        }
        _ => unreachable!("Plain sources use native compilation"),
    };
    let output = run(cmd, budget, OUTPUT_CAP).await?;
    Ok(Report::from_output(project, &output))
}

pub fn classpath_dirs(
    project: &Project,
    model: &ProjectModel,
    tests: bool,
) -> Result<Vec<PathBuf>> {
    let mut entries = vec![];
    if idea::isolated(model) {
        for m in &model.modules {
            if tests {
                entries.push(idea::output(project, &m.name, true)?);
            }
            entries.push(idea::output(project, &m.name, false)?);
        }
        return Ok(entries);
    }
    if matches!(model.system, BuildSystem::Plain | BuildSystem::Idea) {
        entries.push(output_dir(project)?);
    }
    for m in &model.modules {
        let root = project.root().join(&m.dir);
        for child in [
            "target/test-classes",
            "target/classes",
            "build/classes/java/test",
            "build/classes/kotlin/test",
            "build/resources/test",
            "build/classes/java/main",
            "build/classes/kotlin/main",
            "build/resources/main",
            "src/main/resources",
            "src/test/resources",
            "bin",
        ] {
            if !tests && child.contains("test") {
                continue;
            }
            let dir = root.join(child);
            if dir.is_dir() {
                entries.push(dir);
            }
        }
        let lib = root.join("lib");
        if lib.is_dir() {
            for entry in std::fs::read_dir(lib)?.take(4096) {
                let path = entry?.path();
                if path.extension().is_some_and(|s| s == "jar") && path.is_file() {
                    entries.push(path);
                }
            }
        }
    }
    ensure!(entries.len() <= 16_384, "Too many classpath entries");
    Ok(entries)
}
