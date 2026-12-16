//! Only the Gradle bridge knows Gradle's JVM types. Keep the file order
//! intact, especially when a project provides multiple output directories.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Compile,
    Runtime,
    TestCompile,
    Test,
}

#[derive(Deserialize, Serialize)]
pub struct Entry {
    pub file: PathBuf,
    pub name: Option<String>,
    pub version: Option<String>,
    pub project: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Module {
    pub name: String,
    pub path: String,
    pub dir: PathBuf,
    pub release: Option<u16>,
    pub test_release: Option<u16>,
    pub test_outputs: Vec<PathBuf>,
    pub sources: Vec<PathBuf>,
    pub tests: Vec<PathBuf>,
    pub outputs: Vec<PathBuf>,
    pub paths: BTreeMap<Scope, Vec<Entry>>,
}
impl Module {
    pub fn key(&self) -> &str {
        if self.path == ":" {
            &self.name
        } else {
            self.path.trim_start_matches(':')
        }
    }

    pub fn entries(&self, scope: Scope) -> Result<&[Entry]> {
        self.paths
            .get(&scope)
            .map(Vec::as_slice)
            .context("Source set unavailable in this Gradle project")
    }
}

#[derive(Deserialize, Serialize)]
pub struct Model {
    pub version: String,
    pub modules: Vec<Module>,
}

impl Model {
    pub fn named(&self, name: &str) -> Result<&Module> {
        let mut selected = self
            .modules
            .iter()
            .filter(|m| m.key() == name || m.path == name);
        let first = selected.next().context("No matching Gradle JVM module")?;
        ensure!(selected.next().is_none(), "Ambiguous Gradle project name");
        Ok(first)
    }

    pub fn source_set(&self, path: &Path) -> Result<(&Module, bool)> {
        let mut matches = self
            .modules
            .iter()
            .flat_map(|m| [(m, false), (m, true)])
            .filter(|(m, test)| {
                let roots = if *test { &m.tests } else { &m.sources };
                roots.iter().any(|dir| path.starts_with(dir))
            });
        let first = matches
            .next()
            .context("The file is outside the imported Gradle source sets")?;
        ensure!(matches.next().is_none(), "Ambiguous Gradle source set");
        Ok(first)
    }

    pub(super) fn validate(&self, p: &Project, roots: &Roots, budget: &Budget) -> Result<()> {
        ensure!(
            self.modules.len() <= 4096 && !self.modules.is_empty(),
            "Expected Gradle JVM source sets"
        );
        let mut projects = BTreeSet::new();
        let mut count = 0;
        for module in &self.modules {
            budget.check()?;
            ensure!(
                module.path.starts_with(':') && projects.insert(&module.path),
                "Invalid Gradle project path"
            );
            for dir in std::iter::once(&module.dir)
                .chain(&module.sources)
                .chain(&module.tests)
                .chain(&module.outputs)
                .chain(&module.test_outputs)
            {
                ensure!(dir.is_absolute(), "Expected an absolute Gradle directory");
                p.relative(dir)?;
            }
            for entry in module.paths.values().flatten() {
                count += 1;
                ensure!(count <= 131072, "Too many Gradle classpath entries");
                ensure!(
                    entry.file.is_absolute() && roots.owner(&entry.file).is_some(),
                    "Gradle entries must be under the project or an approved local dependency cache"
                );
                ensure!(
                    entry.name.is_some() == entry.version.is_some(),
                    "Missing Gradle artifact coordinate"
                );
            }
        }
        Ok(())
    }
}

/// A cached export alone cannot grant access to an arbitrary external path.
pub struct Roots(Vec<Project>);

impl Roots {
    pub fn new(p: &Project) -> Self {
        let mut roots = vec![p.clone()];
        if let Some(repo) = crate::maven::repository() {
            roots.push(repo);
        }
        let home = std::env::var_os("GRADLE_USER_HOME")
            .map(PathBuf::from)
            .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().join(".gradle")));
        if let Some(home) = home
            && let Ok(cache) = Project::open(home.join("caches/modules-2/files-2.1"))
        {
            roots.push(cache);
        }
        Self(roots)
    }
    pub fn owner(&self, path: &Path) -> Option<&Project> {
        self.0
            .iter()
            .find(|root| path.starts_with(root.root()) && root.relative(path).is_ok())
    }
}
