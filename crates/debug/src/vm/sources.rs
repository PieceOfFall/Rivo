//! A launch pins a compact source map, not the entire project index.
use crate::breakpoints::source;
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use std::{collections::BTreeMap, path::Path, sync::Arc};

#[derive(PartialEq, Eq)]
struct File {
    path: String,
    hash: [u8; 32],
    uri: String,
}

pub(crate) struct Sources {
    project: Project,
    paths: BTreeMap<String, Vec<String>>,
    uris: BTreeMap<String, Option<Arc<File>>>,
}

impl Sources {
    pub fn build(p: &Project, snapshot: &Snapshot, budget: &Budget) -> Result<Self> {
        let mut sources = Self {
            project: p.clone(),
            paths: BTreeMap::new(),
            uris: BTreeMap::new(),
        };
        for file in &snapshot.files {
            budget.check()?;
            let unit = &file.unit;
            let mut types = unit
                .symbols
                .iter()
                .enumerate()
                .filter(|(_, symbol)| symbol.kind.is_type() && symbol.owner.is_none())
                .map(|(n, _)| unit.fqn(n))
                .collect::<Vec<_>>();
            let kotlin = file.path.ends_with(".kt");
            if (kotlin || types.is_empty())
                && let Some(stem) = Path::new(&file.path).file_stem().and_then(|s| s.to_str())
            {
                let prefix = if unit.package.is_empty() {
                    String::new()
                } else {
                    format!("{}.", unit.package)
                };
                types.push(format!("{prefix}{stem}{}", if kotlin { "Kt" } else { "" }));
            }
            let uri = Arc::new(File {
                path: file.path.clone(),
                hash: file.unit.hash,
                uri: source::uri(p, &file.path)?,
            });
            for name in &types {
                sources
                    .uris
                    .entry(name.clone())
                    .and_modify(|u| {
                        if u.as_ref() != Some(&uri) {
                            *u = None
                        }
                    })
                    .or_insert_with(|| Some(uri.clone()));
            }
            sources.paths.insert(file.path.clone(), types);
        }
        Ok(sources)
    }
    pub fn names(&self, path: &str) -> Result<&[String]> {
        self.paths
            .get(path)
            .map(Vec::as_slice)
            .with_context(|| format!("Source file '{path}' was not in the project at launch"))
    }
    fn lookup(&self, name: &str) -> Option<&File> {
        self.uris
            .get(name)
            .or_else(|| name.split_once('$').and_then(|(top, _)| self.uris.get(top)))?
            .as_deref()
    }

    pub fn uri(&self, name: &str) -> Option<String> {
        Some(self.lookup(name)?.uri.clone())
    }

    /// Automatic watches only apply when the current source text is still
    /// the revision indexed for this launch. Missing source never hides locals.
    pub fn java_text(&self, name: &str) -> Option<String> {
        let file = self.lookup(name)?;
        if !file.path.ends_with(".java") {
            return None;
        }
        let bytes = self.project.bytes(&file.path, 2 << 20).ok()?;
        if blake3::hash(&bytes).as_bytes() != &file.hash {
            return None;
        }
        String::from_utf8(bytes).ok()
    }
}
