use anyhow::{Result, ensure};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::Path,
};

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq, Copy)]
pub enum BuildSystem {
    Maven,
    Gradle,
    Idea,
    #[default]
    Plain,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub dependency_type: String,
    pub source: String,
}
impl Dependency {
    pub(crate) fn new(
        name: impl Into<String>,
        version: Option<String>,
        scope: impl Into<String>,
        source: &str,
    ) -> Self {
        Self {
            name: name.into(),
            version: version.filter(|s| !s.is_empty() && !s.contains("$")),
            dependency_type: scope.into(),
            source: source.to_string(),
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Module {
    #[serde(skip)]
    pub idea: crate::idea::Layout,
    pub name: String,
    pub dir: String,
    pub build_file: String,
    pub module_type: String,
    pub group: Option<String>,
    pub version: Option<String>,
    pub packaging: String,
    pub java_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test_java_version: Option<String>,
    pub kotlin_configured: bool,
    pub sources: Vec<String>,
    pub tests: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resources: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub test_resources: Vec<String>,
    pub dependencies: Vec<Dependency>,
    pub requires: Vec<String>,
}
impl Module {
    pub fn new(name: &str, dir: &str, file: &str) -> Self {
        let roots = |kind: &str| {
            ["java", "kotlin"]
                .iter()
                .map(|lang| {
                    let dir = if dir == "." {
                        String::new()
                    } else {
                        format!("{dir}/")
                    };
                    format!("{dir}src/{kind}/{lang}")
                })
                .collect()
        };
        Self {
            idea: Default::default(),
            name: name.into(),
            dir: dir.into(),
            build_file: file.into(),
            module_type: "JAVA_MODULE".into(),
            group: None,
            version: None,
            packaging: "jar".into(),
            java_version: None,
            test_java_version: None,
            kotlin_configured: false,
            sources: roots("main"),
            tests: roots("test"),
            resources: Vec::new(),
            test_resources: Vec::new(),
            dependencies: vec![],
            requires: vec![],
        }
    }
    pub fn java_version_for(&self, path: &Path) -> Option<&str> {
        if self.is_test_path(path)
            && let Some(level) = self.test_java_version.as_deref()
        {
            return Some(level);
        }
        self.java_version.as_deref()
    }
    pub fn is_test_path(&self, path: &Path) -> bool {
        if self.idea.explicit_sources
            && let Some(tests) = self.idea_source_set(path)
        {
            return tests;
        }
        self.tests
            .iter()
            .chain(&self.test_resources)
            .any(|t| path.starts_with(t))
            || path.components().any(|c| c.as_os_str() == "test")
    }
}
#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProjectModel {
    pub system: BuildSystem,
    pub modules: Vec<Module>,
    pub warnings: Vec<String>,
}
impl ProjectModel {
    pub fn module_for(&self, path: &Path) -> Option<&Module> {
        if self.system == BuildSystem::Idea {
            let mut best = None;
            let mut winner = None;
            for m in &self.modules {
                let Some(rank) = m.ownership(path) else {
                    continue;
                };
                if best.is_none_or(|score| rank > score) {
                    best = Some(rank);
                    winner = Some(m);
                } else if best == Some(rank) {
                    winner = None;
                }
            }
            return winner;
        }
        self.modules
            .iter()
            .filter(|m| m.dir == "." || path.starts_with(&m.dir))
            .max_by_key(|m| if m.dir == "." { 0 } else { m.dir.len() })
    }
    pub fn dependencies(&self) -> BTreeSet<&Dependency> {
        self.modules
            .iter()
            .flat_map(|m| m.dependencies.iter())
            .collect()
    }
    pub fn by_name(&self, name: &str) -> Result<&Module> {
        let mut matches = self.modules.iter().filter(|m| m.name == name);
        let first = matches.next();
        ensure!(matches.next().is_none(), "Ambiguous module: {name}");
        first.ok_or_else(|| anyhow::anyhow!("Unknown module: {name}"))
    }
    pub fn transitive(&self, name: &str, reverse: bool) -> Result<BTreeSet<String>> {
        self.by_name(name)?;
        let mut closure = BTreeSet::new();
        let mut queue = VecDeque::from([name.to_owned()]);
        while let Some(next) = queue.pop_front() {
            if !closure.insert(next.clone()) {
                continue;
            }
            if reverse {
                queue.extend(
                    self.modules
                        .iter()
                        .filter(|m| m.requires.contains(&next))
                        .map(|m| m.name.clone()),
                );
            } else if let Ok(m) = self.by_name(&next) {
                queue.extend(m.requires.iter().cloned());
            }
        }
        closure.remove(name);
        Ok(closure)
    }
    pub(crate) fn link(&mut self) {
        let by_ga: BTreeMap<_, _> = self
            .modules
            .iter()
            .filter_map(|m| {
                Some((
                    format!("{}:{}", m.group.as_ref()?, m.name),
                    (m.name.clone(), m.version.clone()),
                ))
            })
            .collect();
        for module in &mut self.modules {
            module.dependencies.retain(|dep| {
                if let Some((name, version)) = by_ga.get(&dep.name)
                    && (dep.version.is_none() || *version == dep.version)
                {
                    module.requires.push(name.clone());
                    false
                } else {
                    true
                }
            });
            module.requires.sort();
            module.requires.dedup();
            module.dependencies.sort();
            module.dependencies.dedup();
        }
    }
}
