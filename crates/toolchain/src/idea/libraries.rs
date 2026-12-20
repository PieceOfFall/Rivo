//! Resolve the same local library roots for classpaths, documentation and
//! dependency reports. The wire format never contains an absolute cache path.
use super::visible;
use crate::{maven, paths::SourceSet};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project, slash};
use rivo_project::{
    ProjectModel,
    idea::{LibraryRoot, Scope},
};
use serde::{Serialize, Serializer};
use std::{collections::HashSet, path::PathBuf};

pub struct Location {
    pub owner: Project,
    pub relative: PathBuf,
    pub directory: bool,
    maven: bool,
}

impl Location {
    fn file(&self) -> PathBuf {
        self.owner.root().join(&self.relative)
    }
}
impl Serialize for Location {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let path = slash(&self.relative);
        if self.maven {
            serializer.serialize_str(&format!("$MAVEN_REPOSITORY$/{path}"))
        } else {
            serializer.serialize_str(&path)
        }
    }
}

#[derive(Serialize)]
pub struct ResolvedLibrary {
    pub module: String,
    pub name: String,
    pub scope: Scope,
    pub exported: bool,
    pub available: bool,
    pub classes: Vec<Location>,
    pub sources: Vec<Location>,
}

struct Resolver<'a> {
    project: &'a Project,
    maven: Option<Project>,
    visited: usize,
    budget: &'a Budget,
}

impl Resolver<'_> {
    fn expand(&mut self, specification: &LibraryRoot, dest: &mut Vec<Location>) -> Result<bool> {
        self.budget.check()?;
        let Some(owner) = (if specification.maven {
            self.maven.as_ref()
        } else {
            Some(self.project)
        }) else {
            return Ok(false);
        };
        let path = &specification.relative;
        let item = |relative: PathBuf, directory: bool| Location {
            owner: owner.clone(),
            relative,
            directory,
            maven: specification.maven,
        };
        let archive = |p: &std::path::Path| p.extension().is_some_and(|s| s == "jar" || s == "zip");
        self.visited += 1;
        ensure!(self.visited <= 65_536, "Too many IDEA library roots");
        if specification.archives.is_none() && archive(path) {
            if owner.stamp(path, 512 << 20).is_err() {
                return Ok(false);
            }
            dest.push(item(path.clone(), false));
            return Ok(true);
        }
        let Ok(dir) = owner.subproject(&slash(path)) else {
            return Ok(false);
        };
        let safe = dir.root().strip_prefix(owner.root())?.to_owned();
        let Some(recursive) = specification.archives else {
            dest.push(item(safe, true));
            return Ok(true);
        };
        let before = dest.len();
        let mut stack = vec![safe];
        while let Some(dir) = stack.pop() {
            self.budget.check()?;
            self.visited += 1;
            ensure!(
                self.visited <= 65_536,
                "Too many IDEA library subdirectories"
            );
            for jar in owner.direct_files(&dir, self.budget)? {
                if archive(&jar) && owner.stamp(&jar, 512 << 20).is_ok() {
                    ensure!(dest.len() < 4096, "Too many archives in IDEA library");
                    dest.push(item(jar, false));
                }
            }
            if recursive {
                stack.extend(owner.direct_dirs(&dir, self.budget)?.into_iter().rev());
                ensure!(stack.len() <= 4096, "Too many IDEA archive directories");
            }
        }
        Ok(dest.len() > before)
    }
}

pub fn libraries(
    p: &Project,
    model: &ProjectModel,
    module: Option<&str>,
    tests: bool,
    runtime: bool,
    budget: &Budget,
) -> Result<Vec<ResolvedLibrary>> {
    let modules = if let Some(name) = module {
        let root = SourceSet {
            module: name.to_owned(),
            tests,
        };
        visible(model, &root, runtime, budget)?
            .into_iter()
            .filter(|s| !s.tests)
            .map(|s| model.by_name(&s.module))
            .collect::<Result<Vec<_>>>()?
    } else {
        model.modules.iter().collect()
    };
    let mut resolver = Resolver {
        project: p,
        maven: None,
        visited: 0,
        budget,
    };
    let mut result = Vec::new();
    let mut paths = 0;
    for owner in modules {
        let direct = module.is_none_or(|name| name == owner.name);
        for entry in &owner.idea.libraries {
            budget.check()?;
            if !direct && !runtime && !entry.exported {
                continue;
            }
            if !entry.scope.included(direct && tests, runtime) {
                continue;
            }
            let def = &entry.definition;
            if resolver.maven.is_none() && def.classes.iter().chain(&def.sources).any(|r| r.maven) {
                resolver.maven = maven::repository();
            }
            let mut classes = Vec::new();
            let mut sources = Vec::new();
            let mut available = !def.incomplete;
            for root in &def.classes {
                available &= resolver.expand(root, &mut classes)?;
            }
            for root in &def.sources {
                resolver.expand(root, &mut sources)?;
            }
            paths += classes.len() + sources.len();
            ensure!(
                paths <= 16_384 && result.len() < 8192,
                "Too many resolved IDEA library entries"
            );
            result.push(ResolvedLibrary {
                module: owner.name.clone(),
                name: def.name.clone(),
                scope: entry.scope,
                exported: entry.exported,
                available,
                classes,
                sources,
            });
        }
    }
    Ok(result)
}

pub(super) fn append(entries: &mut Vec<PathBuf>, libraries: Vec<ResolvedLibrary>) {
    let mut seen: HashSet<_> = entries.iter().cloned().collect();
    for lib in libraries {
        for location in lib.classes {
            let path = location.file();
            if seen.insert(path.clone()) {
                entries.push(path);
            }
        }
    }
}

/// A library in the Java analysis scope. 'via' identifies the first direct
/// order entry. Project libraries retain the shared identity of their model
/// definition, independent of the paths of the archives inside the library.
pub struct AnalysisLibrary {
    pub definition: std::sync::Arc<rivo_project::idea::Library>,
    pub via: String,
    pub classes: Vec<Location>,
}

/// ModuleScopeUtil recursively traverses the declaration order. The runtime
/// search scope is broader than an execution classpath (it includes PROVIDED).
pub fn analysis_libraries(
    p: &Project,
    model: &ProjectModel,
    name: &str,
    tests: bool,
    runtime: bool,
    budget: &Budget,
) -> Result<Vec<AnalysisLibrary>> {
    use rivo_project::idea::OrderEntry;
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut resolver = Resolver {
        project: p,
        maven: None,
        visited: 0,
        budget,
    };
    let mut stack = vec![(model.by_name(name)?, 0, None::<&str>)];
    let mut paths = 0;
    while let Some((module, at, via)) = stack.pop() {
        budget.check()?;
        if at == 0 && !seen.insert(module.name.as_str()) {
            continue;
        }
        ensure!(seen.len() <= 4096, "Too many IDEA module dependencies");
        let Some(&slot) = module.idea.order.get(at) else {
            continue;
        };
        stack.push((module, at + 1, via));
        let visible = |scope: Scope, exported: bool| {
            (runtime || via.is_none() || exported)
                && match scope {
                    Scope::Test => tests,
                    Scope::Runtime => runtime,
                    Scope::Compile | Scope::Provided => true,
                }
        };
        match slot {
            OrderEntry::Module(n) => {
                let edge = &module.idea.dependencies[n];
                if visible(edge.scope, edge.exported) {
                    stack.push((
                        model.by_name(&edge.name)?,
                        0,
                        Some(via.unwrap_or(&edge.name)),
                    ));
                }
            }
            OrderEntry::Library(n) => {
                let entry = &module.idea.libraries[n];
                if !visible(entry.scope, entry.exported) {
                    continue;
                }
                let definition = &entry.definition;
                if resolver.maven.is_none() && definition.classes.iter().any(|r| r.maven) {
                    resolver.maven = maven::repository();
                }
                let mut classes = Vec::new();
                for root in &definition.classes {
                    resolver.expand(root, &mut classes)?;
                }
                paths += classes.len();
                ensure!(
                    paths <= 16_384 && result.len() < 8192,
                    "Too many resolved IDEA library entries"
                );
                if !classes.is_empty() {
                    result.push(AnalysisLibrary {
                        definition: definition.clone(),
                        via: via.unwrap_or(&definition.name).to_owned(),
                        classes,
                    });
                }
            }
        }
    }
    Ok(result)
}
