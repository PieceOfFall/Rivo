//! Ordered IDEA source sets for per-module compilation and launches.
//! Never put a sibling module on the classpath merely because it exists.
mod libraries;
use crate::{
    commands, output_dir,
    paths::{Paths, SourceSet},
};
use anyhow::{Context, Result, ensure};
pub use libraries::{AnalysisLibrary, Location, ResolvedLibrary, analysis_libraries, libraries};
use rivo_core::{Budget, Project};
use rivo_project::{BuildSystem, ProjectModel};
use std::{
    collections::{BTreeSet, VecDeque},
    path::{Path, PathBuf},
};

pub fn isolated(model: &ProjectModel) -> bool {
    model.system == BuildSystem::Idea
        && (model.modules.len() > 1
            || model.modules.iter().any(|m| {
                !m.idea.dependencies.is_empty()
                    || !m.idea.libraries.is_empty()
                    || !m.idea.excluded.is_empty()
                    || (m.idea.explicit_sources && !m.tests.is_empty())
            }))
}

pub(crate) fn relative(set: &SourceSet) -> PathBuf {
    let id = blake3::hash(set.module.as_bytes()).to_hex();
    Path::new("modules")
        .join(id.as_str())
        .join(if set.tests { "test" } else { "main" })
}

pub fn output(project: &Project, module: &str, tests: bool) -> Result<PathBuf> {
    Ok(output_dir(project)?.join(relative(&SourceSet {
        module: module.to_owned(),
        tests,
    })))
}

fn visible(
    model: &ProjectModel,
    root: &SourceSet,
    runtime: bool,
    budget: &Budget,
) -> Result<Vec<SourceSet>> {
    let mut sets = vec![];
    if root.tests {
        sets.push(root.clone());
    }
    let mut seen = BTreeSet::from([root.module.as_str()]);
    let mut queue = VecDeque::from([root.module.as_str()]);
    while let Some(name) = queue.pop_front() {
        budget.check()?;
        let module = model.by_name(name)?;
        sets.push(SourceSet {
            module: name.to_owned(),
            tests: false,
        });
        for edge in &module.idea.dependencies {
            let direct = name == root.module;
            if !direct && !runtime && !edge.exported {
                continue;
            }
            if !edge.scope.included(direct && root.tests, runtime) {
                continue;
            }
            if seen.insert(&edge.name) {
                queue.push_back(&edge.name);
            }
        }
        ensure!(sets.len() <= 4096, "Too many IDEA module dependencies");
    }
    Ok(sets)
}

/// Production modules reachable from a source set, in the same compile
/// scope used for class paths and exported library dependencies.
pub fn compile_modules(
    model: &ProjectModel,
    module: &str,
    tests: bool,
    budget: &Budget,
) -> Result<BTreeSet<String>> {
    let root = SourceSet {
        module: module.to_owned(),
        tests,
    };
    Ok(visible(model, &root, false, budget)?
        .into_iter()
        .map(|s| s.module)
        .collect())
}

pub(crate) fn compile_paths(
    p: &Project,
    model: &ProjectModel,
    root: &SourceSet,
    selected: bool,
    budget: &Budget,
) -> Result<Paths> {
    let sets = visible(model, root, false, budget)?;
    let mut entries = vec![];
    let mut sources = vec![];
    if selected {
        let base = output_dir(p)?;
        for set in &sets {
            let out = base.join(relative(set));
            if out.is_dir() {
                entries.push(out);
            }
            let m = model.by_name(&set.module)?;
            for dir in if set.tests { &m.tests } else { &m.sources } {
                budget.check()?;
                if p.root().join(dir).is_dir() {
                    sources.push(p.subproject(dir)?.root().to_owned());
                }
            }
        }
    }
    let resolved = libraries(p, model, Some(&root.module), root.tests, false, budget)?;
    let complete = resolved.iter().all(|l| l.available);
    libraries::append(&mut entries, resolved);
    ensure!(
        sources.len() <= 16384 && entries.len() <= 16384,
        "Too many IDEA source roots"
    );
    Ok(Paths {
        entries,
        complete,
        sources,
        sets,
    })
}

pub fn runtime(
    project: &Project,
    model: &ProjectModel,
    module: &str,
    tests: bool,
    budget: &Budget,
) -> Result<Vec<PathBuf>> {
    let root = SourceSet {
        module: module.to_owned(),
        tests,
    };
    let mut entries = Vec::new();
    let base = output_dir(project)?;
    for set in visible(model, &root, true, budget)? {
        let m = model.by_name(&set.module)?;
        let out = base.join(relative(&set));
        if out.is_dir() {
            entries.push(out);
        }
        let resources = if set.tests {
            &m.test_resources
        } else {
            &m.resources
        };
        for path in resources {
            budget.check()?;
            if project.root().join(path).is_dir() {
                entries.push(project.subproject(path)?.root().to_owned());
            }
        }
        ensure!(entries.len() <= 16384, "Too many IDEA classpath entries");
    }
    libraries::append(
        &mut entries,
        libraries(project, model, Some(module), tests, true, budget)?,
    );
    entries.extend(commands::kotlin_libs());
    ensure!(entries.len() <= 16384, "Too many IDEA runtime dependencies");
    Ok(entries)
}

/// Locate an entry point by classfile after a successful build. Duplicate
/// names across modules need an explicit module in the run configuration.
pub fn owner(
    project: &Project,
    model: &ProjectModel,
    configured: Option<&str>,
    class: &str,
    tests: bool,
    budget: &Budget,
) -> Result<String> {
    if let Some(name) = configured.filter(|s| !s.is_empty()) {
        return Ok(model.by_name(name)?.name.clone());
    }
    ensure!(
        !class.contains(['/', '\\']) && !class.split('.').any(str::is_empty),
        "Invalid JVM class name"
    );
    let file = format!("{}.class", class.replace('.', "/"));
    let base = output_dir(project)?;
    let mut owner = None;
    for m in &model.modules {
        budget.check()?;
        let mut set = SourceSet {
            module: m.name.clone(),
            tests,
        };
        let exists = base.join(relative(&set)).join(&file).is_file();
        set.tests = false;
        if exists || tests && base.join(relative(&set)).join(&file).is_file() {
            ensure!(
                owner.is_none(),
                "Ambiguous entry point {class}. Specify a module"
            );
            owner = Some(m.name.clone());
        }
    }
    owner.with_context(|| format!("No IDEA module contains {class}"))
}

/// Compile a launch's production dependencies even if they are private to
/// another module. Visibility at each individual compile step is narrower.
pub(crate) fn build_sets(
    model: &ProjectModel,
    focus: Option<&SourceSet>,
    budget: &Budget,
) -> Result<BTreeSet<SourceSet>> {
    let mut sets = BTreeSet::new();
    let mut queue = VecDeque::new();
    if let Some(root) = focus {
        queue.push_back(root.clone());
    } else {
        for m in &model.modules {
            for tests in [false, true] {
                queue.push_back(SourceSet {
                    module: m.name.clone(),
                    tests,
                });
            }
        }
    }
    while let Some(set) = queue.pop_front() {
        budget.check()?;
        if !sets.insert(set.clone()) {
            continue;
        }
        ensure!(sets.len() <= 1024, "Too many IDEA source sets");
        let module = model.by_name(&set.module)?;
        if set.tests {
            queue.push_back(SourceSet {
                module: set.module.clone(),
                tests: false,
            });
        }
        for edge in &module.idea.dependencies {
            if edge.scope.included(set.tests, false) || edge.scope.included(set.tests, true) {
                queue.push_back(SourceSet {
                    module: edge.name.clone(),
                    tests: false,
                });
            }
        }
        ensure!(queue.len() <= 65536, "Too many IDEA module edges");
    }
    Ok(sets)
}

/// Compile a single application or test and the modules required to run it.
pub async fn build_for(
    project: &Project,
    model: &ProjectModel,
    module: &str,
    tests: bool,
    budget: &Budget,
) -> Result<crate::Report> {
    ensure!(isolated(model), "Expected an IDEA module graph");
    budget.check()?;
    let _lock = crate::build_lock(project)?;
    let focus = SourceSet {
        module: module.to_owned(),
        tests,
    };
    crate::native::scoped::compile(project, model, &Default::default(), Some(focus), budget).await
}
