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

    pub fn contains_class(&self, fqn: &str) -> bool {
        self.active().is_some_and(|idx| idx.locate(fqn).is_some())
    }

    /// Compute IDEA's `GlobalSearchScope.moduleWithDependentsScope` directory
    /// prefixes for a file in a multi-module project (`None` for single-module).
    pub fn module_with_dependents_dirs(&self, containing_path: &str) -> Option<Vec<String>> {
        if self.model.modules.len() <= 1 {
            return None;
        }
        let owner = self.model.module_for(Path::new(containing_path))?;
        if owner.dir.is_empty() {
            return None;
        }
        let mut included = self.model.transitive(&owner.name, true).unwrap_or_default();
        included.insert(owner.name.clone());
        let dirs: Vec<String> = self
            .model
            .modules
            .iter()
            .filter(|m| included.contains(&m.name) && !m.dir.is_empty())
            .map(|m| format!("{}/", m.dir.trim_end_matches('/')))
            .collect();
        (!dirs.is_empty()).then_some(dirs)
    }

    /// Read JVMS 4.7.22 `AnnotationDefault` values for a compiled `@interface`
    /// on the active module's classpath.
    pub fn annotation_defaults(&self, fqn: &str, budget: &Budget) -> Result<Vec<(String, String)>> {
        let Some(index) = self.active() else {
            return Ok(Vec::new());
        };
        let Some(loc) = index.locate(fqn) else {
            return Ok(Vec::new());
        };
        if !loc.binary() {
            return Ok(Vec::new());
        }
        let bytes = index.archives.content(&loc, budget)?;
        let Ok((_, members, details)) = crate::classfile::view::parse(&bytes) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (member, info) in members.iter().zip(&details.members) {
            if let Some(raw) = info.annotation_default
                && let Ok(val) = details.display_default(raw)
            {
                out.push((member.name.to_owned(), val));
            }
        }
        Ok(out)
    }

    /// Check whether `package-info.class` in the same archive root as `type_fqn`
    /// carries a container non-null annotation such as JSpecify `@NullMarked` or
    /// Spring `@NonNullApi`, returning the presentable annotation simple name.
    pub fn package_nullability(&self, type_fqn: &str, budget: &Budget) -> Result<Option<String>> {
        let Some(index) = self.active() else {
            return Ok(None);
        };
        let Some(loc) = index.locate(type_fqn) else {
            return Ok(None);
        };
        if !loc.binary() {
            return Ok(None);
        }
        let pkg_entry = match loc.entry.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/package-info.class"),
            None => "package-info.class".into(),
        };
        let pkg_loc = crate::archive::Location {
            root: loc.root,
            entry: pkg_entry,
        };
        let Ok(bytes) = index.archives.content(&pkg_loc, budget) else {
            return Ok(None);
        };
        let Ok((_, _, details)) = crate::classfile::view::parse(&bytes) else {
            return Ok(None);
        };
        let mut expanded = 0usize;
        let Ok(attrs) = details.presentation(None, rivo_syntax::Kind::Class, 0, &mut expanded)
        else {
            return Ok(None);
        };
        for attr in attrs.declarations(None) {
            match attr.name.as_str() {
                "org.jspecify.annotations.NullMarked" => return Ok(Some("NullMarked".into())),
                "org.springframework.lang.NonNullApi" => return Ok(Some("NonNullApi".into())),
                "javax.annotation.ParametersAreNonnullByDefault" => {
                    return Ok(Some("ParametersAreNonnullByDefault".into()));
                }
                _ => {}
            }
        }
        Ok(None)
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
