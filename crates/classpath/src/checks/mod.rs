//! Read-only Java compilation context. The project snapshot stays available
//! to search and refactoring unchanged, including during a multi-file check.
mod directory;
pub(super) mod index;
pub(super) use index::Cache;
mod paths;
mod scope;

use crate::Libraries;
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use rivo_project::ProjectModel;
use rivo_syntax::Lang;
use rivo_toolchain::gradle;
use std::{path::Path, sync::Arc};

/// One request may cross module and main/test boundaries. Remember only its
/// last source set, including an empty one, to amortize classpath discovery.
pub struct CheckClasspath {
    libraries: Libraries,
    model: ProjectModel,
    imported: Option<gradle::Model>,
    last: Option<Selection>,
}

struct Selection {
    module: String,
    tests: bool,
    catalog: Option<Arc<index::Index>>,
}

impl Libraries {
    pub fn check_classpath(&self, project: &Project, budget: &Budget) -> Result<CheckClasspath> {
        let (model, imported) = gradle::workspace(project, budget)?;
        Ok(CheckClasspath {
            libraries: self.clone(),
            model,
            imported,
            last: None,
        })
    }
}

impl CheckClasspath {
    pub(super) fn active(&self) -> Option<&index::Index> {
        self.last.as_ref()?.catalog.as_deref()
    }

    pub fn model(&self) -> &ProjectModel {
        &self.model
    }

    pub fn for_file(
        &mut self,
        project: &Project,
        db: &Arc<Snapshot>,
        file: u32,
        budget: &Budget,
    ) -> Result<Arc<Snapshot>> {
        let unit = db.unit(file);
        if unit.lang != Lang::Java || !unit.diagnostics.is_empty() {
            return Ok(db.clone());
        }
        let Some(index) = self.for_path(project, Path::new(db.path(file)), budget)? else {
            return Ok(db.clone());
        };
        scope::overlay(&index, project, db, file, budget)
    }

    pub(super) fn for_path(
        &mut self,
        project: &Project,
        path: &Path,
        budget: &Budget,
    ) -> Result<Option<Arc<index::Index>>> {
        let Some(module) = self.model.module_for(path) else {
            return Ok(None);
        };
        let tests = if let Some(imported) = &self.imported {
            let Ok((selected, tests)) = imported.source_set(&project.root().join(path)) else {
                return Ok(None);
            };
            if selected.key() != module.name {
                return Ok(None);
            }
            tests
        } else {
            module.is_test_path(path)
        };
        if !self
            .last
            .as_ref()
            .is_some_and(|s| s.module == module.name && s.tests == tests)
        {
            let roots = self.roots(project, module, tests, budget)?;
            let catalog = if roots.is_empty() {
                None
            } else {
                Some(self.libraries.compile_index(roots, budget)?)
            };
            self.last = Some(Selection {
                module: module.name.clone(),
                tests,
                catalog,
            });
        }
        Ok(self.last.as_ref().and_then(|s| s.catalog.clone()))
    }
}
