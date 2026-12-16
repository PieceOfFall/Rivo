//! Resolve the Java API level where a call is compiled. Project discovery
//! reads descriptors once per scan. Incremental source edits and speculative
//! overlays keep the same immutable release map as the surrounding snapshot.
use super::Snapshot;
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_project::{ProjectModel, java_major};
use std::{collections::HashMap, path::Path, sync::Arc};

impl Snapshot {
    pub fn release(&self, file: u32) -> Option<u16> {
        self.releases.get(file as usize).copied().flatten()
    }

    pub(super) fn refresh_releases(&mut self, project: &Project, budget: &Budget) -> Result<()> {
        let levels = match ProjectModel::discover(project, budget) {
            Ok(model) => self.file_releases(&model, budget)?,
            Err(error) => {
                budget.check()?;
                self.stats
                    .warnings
                    .push(format!("Java release unavailable: {error}"));
                Arc::default()
            }
        };
        if levels != self.releases {
            // A descriptor-only change can select a different overload even
            // when the syntax and every source hash are unchanged.
            self.resolution = Default::default();
            self.releases = levels;
        }
        Ok(())
    }

    fn file_releases(&self, model: &ProjectModel, budget: &Budget) -> Result<Arc<[Option<u16>]>> {
        let mut modules = HashMap::new();
        for m in &model.modules {
            let dir = if m.dir == "." { "" } else { &m.dir };
            modules.insert(Path::new(dir), m);
        }
        let mut levels = Vec::with_capacity(self.files.len());
        for (index, source) in self.files.iter().enumerate() {
            if index % 128 == 0 {
                budget.check()?;
            }
            let path = Path::new(&source.path);
            let module = if model.system == rivo_project::BuildSystem::Idea {
                model.module_for(path)
            } else {
                path.ancestors().find_map(|p| modules.get(p)).copied()
            };
            levels.push(
                module
                    .and_then(|m| m.java_version_for(path))
                    .and_then(java_major),
            );
        }
        Ok(levels.into())
    }
}

pub(super) fn descriptor(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    matches!(name, "pom.xml" | "gradle.properties" | "libs.versions.toml")
        || name.ends_with(".iml")
        || name.ends_with(".gradle")
        || name.ends_with(".gradle.kts")
        || (path.starts_with(".idea")
            && matches!(name, "misc.xml" | "modules.xml" | "compiler.xml"))
}
