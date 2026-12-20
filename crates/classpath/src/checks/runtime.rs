//! JPS resolves a class in two ordered scopes. A directory index is shared
//! by archive stamp, but the library identity is local to the project model.
use super::{CheckClasspath, Selection, directory, index};
use crate::roots::{Kind, Roots};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::{
    BuildSystem,
    idea::{Library, Scope},
};
use rivo_toolchain::idea;
use std::{collections::HashMap, path::PathBuf, sync::Arc};

struct Binding {
    definition: Arc<Library>,
    via: String,
    path: PathBuf,
    classes: Arc<directory::Directory>,
}

impl Binding {
    fn same(&self, other: &Binding) -> bool {
        Arc::ptr_eq(&self.definition, &other.definition) && self.path == other.path
    }
}

pub struct RuntimeScope {
    compile: Vec<Binding>,
    runtime: Vec<Binding>,
}
impl RuntimeScope {
    /// Both resolutions must exist. A missing class at runtime is a
    /// different problem from the one reported by this inspection.
    pub fn different_origin(&self, fqn: &str) -> Option<&str> {
        let key = directory::key(fqn);
        let declares = |entry: &&Binding| entry.classes.get(key, fqn).is_some();
        let compiled = self.compile.iter().find(declares)?;
        let loaded = self.runtime.iter().find(declares)?;
        (!compiled.same(loaded)).then_some(loaded.via.as_str())
    }
}

struct Directories<'a> {
    project: &'a Project,
    path: &'a CheckClasspath,
    selected: &'a Selection,
    index: &'a index::Index,
    budget: &'a Budget,
}
impl Directories<'_> {
    fn bindings(&self, runtime: bool) -> Result<Vec<Binding>> {
        let libraries = idea::analysis_libraries(
            self.project,
            self.path.model(),
            &self.selected.module,
            self.selected.tests,
            runtime,
            self.budget,
        )?;
        let mut contexts = HashMap::new();
        let mut roots = Roots::default();
        for lib in libraries {
            for entry in lib.classes.into_iter().filter(|entry| !entry.directory) {
                self.budget.check()?;
                let path = entry.owner.root().join(&entry.relative);
                contexts
                    .entry(path)
                    .or_insert_with(|| (lib.definition.clone(), lib.via.clone()));
                roots.add(&entry.owner, entry.relative, Kind::Standard)?;
            }
        }
        let existing = self
            .index
            .archives
            .roots
            .iter()
            .zip(&self.index.directories)
            .map(|(root, dir)| (&root.path, (root, dir)))
            .collect::<HashMap<_, _>>();
        let mut out = Vec::new();
        let (mut bytes, mut count) = (0, 0);
        for root in roots.into_items() {
            self.budget.check()?;
            let classes = if let Some((original, dir)) = existing.get(&root.path) {
                ensure!(
                    original.stamp == root.stamp,
                    "Dependencies changed during inspection"
                );
                Arc::clone(dir)
            } else {
                if !runtime {
                    continue;
                }
                self.path
                    .libraries
                    .cached
                    .try_lock_for(self.budget.remaining())
                    .context("Indexing runtime dependencies timed out")?
                    .compile
                    .directory(&root, self.budget)?
            };
            bytes += classes.bytes();
            count += classes.len();
            ensure!(
                bytes <= directory::MAX_BYTES && count <= directory::MAX_CLASSES,
                "Inspection classpath exceeds limits"
            );
            if let Some((definition, via)) = contexts.remove(&root.path) {
                out.push(Binding {
                    definition,
                    via,
                    path: root.path,
                    classes,
                });
            }
        }
        Ok(out)
    }
}

impl CheckClasspath {
    pub fn runtime_scope(
        &self,
        project: &Project,
        budget: &Budget,
    ) -> Result<Option<&RuntimeScope>> {
        if !matches!(self.model.system, BuildSystem::Idea) {
            return Ok(None);
        }
        let (Some(selected), Some(index)) = (&self.last, self.active()) else {
            return Ok(None);
        };
        if selected.runtime.get().is_none() {
            let module = self.model.by_name(&selected.module)?;
            let may_differ = !module.idea.external
                && (!module.idea.dependencies.is_empty()
                    || module
                        .idea
                        .libraries
                        .iter()
                        .any(|e| e.scope == Scope::Runtime));
            let mut scope = None;
            if may_differ {
                let deps = Directories {
                    project,
                    path: self,
                    selected,
                    index,
                    budget,
                };
                let compile = deps.bindings(false)?;
                let runtime = deps.bindings(true)?;
                if !compile.iter().zip(&runtime).all(|(a, b)| a.same(b)) {
                    scope = Some(RuntimeScope { compile, runtime });
                }
            }
            let _ = selected.runtime.set(scope);
        }
        Ok(selected.runtime.get().and_then(Option::as_ref))
    }
}
