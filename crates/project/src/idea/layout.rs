//! Declarative source and dependency scopes from an IDEA module descriptor.
use crate::Module;
use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct Layout {
    /// OrderEntry indices preserve interleaving without duplicating definitions.
    pub order: Vec<OrderEntry>,
    pub external: bool,
    pub content: Vec<String>,
    pub excluded: Vec<String>,
    pub explicit_sources: bool,
    pub package_prefixes: std::collections::HashMap<String, String>,
    pub libraries: Vec<super::LibraryEntry>,
    pub dependencies: Vec<ModuleEdge>,
}

#[derive(Debug, Clone, Copy)]
pub enum OrderEntry {
    Module(usize),
    Library(usize),
}

#[derive(Debug, Clone)]
pub struct ModuleEdge {
    pub name: String,
    pub scope: Scope,
    pub exported: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Scope {
    Compile,
    Runtime,
    Provided,
    Test,
}

impl Scope {
    pub(super) fn parse(scope: Option<&str>) -> anyhow::Result<Self> {
        match scope {
            None | Some("COMPILE") => Ok(Self::Compile),
            Some("RUNTIME") => Ok(Self::Runtime),
            Some("PROVIDED") => Ok(Self::Provided),
            Some("TEST") => Ok(Self::Test),
            _ => anyhow::bail!("Unknown IDEA dependency scope"),
        }
    }

    pub fn included(self, tests: bool, runtime: bool) -> bool {
        match self {
            Self::Compile => true,
            Self::Runtime => runtime,
            Self::Provided => !runtime || tests,
            Self::Test => tests,
        }
    }
}

fn prefix(path: &Path, root: &str) -> bool {
    root == "." || path.starts_with(root)
}

impl Module {
    fn excluded(&self, file: &Path) -> bool {
        self.idea.excluded.iter().any(|r| prefix(file, r))
    }

    /// A source folder may be outside the directory containing the IML.
    /// Nested explicit roots take precedence over their surrounding module.
    pub(crate) fn ownership(&self, path: &Path) -> Option<(bool, usize)> {
        if self.excluded(path) {
            return None;
        }
        let folders = self
            .sources
            .iter()
            .chain(&self.tests)
            .chain(&self.resources)
            .chain(&self.test_resources);
        let weight = |s: &String| if s == "." { 0 } else { s.len() };
        if let Some(depth) = folders.filter(|r| prefix(path, r)).map(weight).max() {
            return Some((true, depth));
        }
        if self.idea.content.is_empty() {
            prefix(path, &self.dir).then(|| (false, weight(&self.dir)))
        } else {
            self.idea
                .content
                .iter()
                .filter(|r| prefix(path, r))
                .map(weight)
                .max()
                .map(|v| (false, v))
        }
    }

    /// The boolean distinguishes test sources from production sources.
    /// Only modules without explicit source folders use layout conventions.
    pub fn idea_source_set(&self, file: &Path) -> Option<bool> {
        if self.excluded(file) {
            return None;
        }
        if !self.idea.explicit_sources {
            return self.ownership(file).map(|_| self.is_test_path(file));
        }
        let mut best = None;
        for (tests, roots) in [(false, &self.sources), (true, &self.tests)] {
            for root in roots.iter().filter(|s| prefix(file, s)) {
                let depth = if root == "." { 0 } else { root.len() };
                if best.is_none_or(|(n, _)| depth > n) {
                    best = Some((depth, tests));
                }
            }
        }
        best.map(|(_, tests)| tests)
    }
}
