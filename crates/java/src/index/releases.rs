//! Resolve the Java API level where a call is compiled. Project discovery
//! reads descriptors once per scan. Incremental source edits and speculative
//! overlays keep the same immutable release map as the surrounding snapshot.
use super::Snapshot;
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_project::{Module, ProjectModel, java_major};
use std::{collections::HashMap, path::Path, sync::Arc};

impl Snapshot {
    pub fn release(&self, file: u32) -> Option<u16> {
        self.releases.get(file as usize).copied().flatten()
    }

    pub(super) fn refresh_releases(&mut self, project: &Project, budget: &Budget) -> Result<()> {
        let model = match ProjectModel::discover(project, budget) {
            Ok(model) => model,
            Err(error) => {
                budget.check()?;
                self.stats
                    .warnings
                    .push(format!("Java release unavailable: {error}"));
                ProjectModel::default()
            }
        };
        let levels = self.file_releases(&model, budget)?;
        if levels != self.releases {
            // A descriptor-only change can select a different overload even
            // when the syntax and every source hash are unchanged.
            self.resolution = Default::default();
            self.releases = levels;
        }
        Ok(())
    }

    fn file_releases(
        &mut self,
        model: &ProjectModel,
        budget: &Budget,
    ) -> Result<Arc<[Option<u16>]>> {
        let mut modules = HashMap::new();
        for m in &model.modules {
            let dir = if m.dir == "." { "" } else { &m.dir };
            modules.insert(Path::new(dir), m);
        }
        let mut levels = Vec::with_capacity(self.files.len());
        let descriptors = self.files.iter().any(|f| {
            matches!(
                f.path.rsplit('/').next(),
                Some("package-info.java" | "module-info.java")
            )
        });
        let mut seen = std::collections::HashSet::new();
        let mut containers = HashMap::new();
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
            if descriptors
                && let Some(dir) = path.parent()
                && seen.insert(dir)
            {
                let ids = self.descriptor_ids(path, dir, module, budget)?;
                if !ids.is_empty() {
                    containers.insert(dir.to_string_lossy().into_owned(), ids.into_boxed_slice());
                }
            }
            levels.push(
                module
                    .and_then(|m| m.java_version_for(path))
                    .and_then(java_major),
            );
        }
        self.containers = Arc::new(containers);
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

impl Snapshot {
    /// Descriptor file ids, never the annotation answers. A package-info edit
    /// can reuse this map even when it adds the first annotation in a package.
    pub(crate) fn source_containers(&self, file: u32) -> impl Iterator<Item = u32> + '_ {
        let dir = self.path(file).rsplit_once('/').map_or("", |(p, _)| p);
        self.containers
            .get(dir)
            .into_iter()
            .flatten()
            .copied()
            .filter(move |&id| {
                let unit = self.unit(id);
                unit.module.is_some() || unit.package == self.unit(file).package
            })
    }

    fn descriptor_ids(
        &self,
        path: &Path,
        dir: &Path,
        module: Option<&Module>,
        budget: &Budget,
    ) -> Result<Vec<u32>> {
        let mut ids = Vec::new();
        let mut add_package = |dir: &Path| {
            if let Some(id) = dir
                .join("package-info.java")
                .to_str()
                .and_then(|p| self.paths.get(p))
                && !ids.contains(id)
            {
                ids.push(*id);
            }
        };
        add_package(dir);
        let Some(m) = module else { return Ok(ids) };
        let roots = || m.sources.iter().chain(&m.tests);
        let Some(root) = roots()
            .filter(|s| dir.starts_with(root_path(s)))
            .max_by_key(|s| root_path(s).as_os_str().len())
        else {
            return Ok(ids);
        };
        // JavaPsiAnnotationUtil.processPackageAnnotations addresses equivalent
        // directories by package, including the configured root prefix.
        let prefix = |s: &str| m.idea.package_prefixes.get(s).map_or("", String::as_str);
        let relative = dir
            .strip_prefix(root_path(root))?
            .to_string_lossy()
            .replace('/', ".");
        let package = match (prefix(root), relative.as_str()) {
            ("", name) | (name, "") => name,
            (a, b) => &format!("{a}.{b}"),
        };
        for (n, other) in roots().enumerate() {
            if n % 128 == 0 {
                budget.check()?;
            }
            if root == other {
                continue;
            }
            let relative = match prefix(other) {
                "" => package,
                p if p == package => "",
                p => {
                    let Some(rest) = package.strip_prefix(p).and_then(|s| s.strip_prefix('.'))
                    else {
                        continue;
                    };
                    rest
                }
            };
            add_package(&root_path(other).join(relative.replace('.', "/")));
        }
        if let Some(module) = self.module_descriptor_in(m, path) {
            ids.push(module);
        }
        Ok(ids)
    }

    /// Named modules use different descriptors for test and production roots.
    pub fn module_descriptor_in(&self, module: &Module, path: &Path) -> Option<u32> {
        let roots = if module.is_test_path(path) {
            &module.tests
        } else {
            &module.sources
        };
        let mut ids = roots.iter().filter_map(|s| {
            let file = root_path(s).join("module-info.java");
            self.paths.get(file.to_str()?).copied()
        });
        let first = ids.next()?;
        ids.all(|id| id == first).then_some(first)
    }
}

fn root_path(root: &str) -> &Path {
    Path::new(if root == "." { "" } else { root })
}
