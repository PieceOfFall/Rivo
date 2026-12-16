//! Classpaths shared by selected compilation and trusted application launches.
//! Read local metadata without invoking any project build logic.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::{
    ProjectModel,
    maven::{self, Classpath},
};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

/// The same repository boundary is used for archive navigation and compilation.
pub fn repository() -> Option<Project> {
    let root = std::env::var_os("RIVO_MAVEN_REPO")
        .map(PathBuf::from)
        .or_else(|| {
            directories::BaseDirs::new().map(|base| base.home_dir().join(".m2/repository"))
        })?;
    Project::open(root).ok()
}

pub use crate::paths::Paths;
use crate::paths::SourceSet;

fn directory(project: &Project, name: &Path) -> Option<PathBuf> {
    project
        .subproject(name.to_str()?)
        .ok()
        .map(|p| p.root().to_owned())
}

pub fn paths(
    project: &Project,
    model: &ProjectModel,
    module: &str,
    scope: Classpath,
    budget: &Budget,
) -> Result<Paths> {
    let root = model.by_name(module)?;
    let repository = repository();
    let graph = maven::resolve(
        project,
        model,
        repository.as_ref(),
        Some(module),
        scope,
        budget,
    )?;
    let mut complete = !graph.incomplete;
    let mut entries = Vec::new();
    let mut sources = Vec::new();
    let mut sets = Vec::new();
    let mut add = |m: &rivo_project::Module, tests: bool| {
        sets.push(SourceSet {
            module: m.name.clone(),
            tests,
        });
        let base = Path::new(&m.dir);
        let out = if tests {
            "target/test-classes"
        } else {
            "target/classes"
        };
        let resources = if tests {
            "src/test/resources"
        } else {
            "src/main/resources"
        };
        entries.extend(directory(project, &base.join(out)));
        entries.extend(directory(project, &base.join(resources)));
        for src in if tests { &m.tests } else { &m.sources } {
            sources.extend(directory(project, Path::new(src)));
        }
        let generated = if tests {
            "target/generated-test-sources/test-annotations"
        } else {
            "target/generated-sources/annotations"
        };
        sources.extend(directory(project, &base.join(generated)));
    };
    if scope == Classpath::Test {
        add(root, true);
    }
    add(root, false);
    let by_file = model
        .modules
        .iter()
        .map(|m| (Path::new(&m.build_file), m))
        .collect::<BTreeMap<_, _>>();
    for sibling in graph.reactor_outputs {
        budget.check()?;
        let other = by_file
            .get(sibling.build_file.as_path())
            .context("Unknown Maven reactor output")?;
        add(other, sibling.tests);
    }
    if let Some(repo) = repository {
        for artifact in graph.artifacts {
            budget.check()?;
            if let Some(path) = artifact.archive(false)
                && artifact.jar_available
            {
                repo.require_file(&path)?;
                entries.push(repo.root().join(path));
            } else {
                complete = false;
            }
        }
    }
    ensure!(
        entries.len() <= 16_384 && sources.len() <= 16_384,
        "Maven classpath exceeds limit"
    );
    let mut seen = HashSet::new();
    entries.retain(|p| seen.insert(p.clone()));
    seen.clear();
    sources.retain(|p| seen.insert(p.clone()));
    Ok(Paths {
        entries,
        sources,
        sets,
        complete,
    })
}
