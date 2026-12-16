//! Declarative project metadata. Discovery only reads project files, never
//! evaluates Gradle scripts, runs a wrapper or contacts a dependency server.
mod gradle;
pub mod idea;
pub mod maven;
mod model;
pub use model::{BuildSystem, Dependency, Module, ProjectModel};

use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use roxmltree::{Document, ParsingOptions};

/// Java language or runtime release, accepting legacy levels such as 1.8.
pub fn java_major(level: &str) -> Option<u16> {
    let s = level.trim().trim_start_matches("1.");
    s.split(['.', '_', '-', '+']).next()?.parse().ok()
}

fn xml(text: &str) -> Result<Document<'_>> {
    Ok(Document::parse_with_options(
        text,
        ParsingOptions {
            nodes_limit: 200_000,
            ..Default::default()
        },
    )?)
}

impl ProjectModel {
    pub fn discover(p: &Project, budget: &Budget) -> Result<Self> {
        budget.check()?;
        let root = p
            .root()
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("project");
        let mut project = Self::default();
        if let Some(text) = p.snapshot("pom.xml")? {
            project.system = BuildSystem::Maven;
            maven::discover(p, text, &mut project, budget).context("Cannot read Maven project")?;
        } else if gradle::detect(p) {
            project.system = BuildSystem::Gradle;
            gradle::discover(p, root, &mut project, budget)
                .context("Cannot read Gradle project")?;
        } else if let Some(config) = p.snapshot(".idea/modules.xml")? {
            project.system = BuildSystem::Idea;
            idea::discover(p, &config, &mut project, budget).context("Cannot read IDEA project")?;
        }
        if project.modules.is_empty() {
            project.modules.push(Module::new(root, ".", ""));
        }
        if matches!(project.system, BuildSystem::Idea | BuildSystem::Plain)
            && project.modules.iter().any(|m| m.java_version.is_none())
        {
            idea::inherit_levels(p, &mut project, budget)?;
        }
        project.link();
        Ok(project)
    }
}
