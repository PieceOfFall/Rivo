//! Resolve exact dependency coordinates without running Maven or Gradle.
use anyhow::{Result, ensure};
use directories::BaseDirs;
use rivo_core::{Budget, Project};
use rivo_project::ProjectModel;
use rivo_toolchain::commands::java_home;
use std::{
    collections::HashSet,
    env,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Standard,
    Test,
    SdkSources,
    SdkJar,
    Jmod(String),
    Image,
}

#[derive(Clone)]
pub(super) struct Root {
    pub owner: Project,
    pub path: PathBuf,
    pub kind: Kind,
    pub stamp: rivo_core::FileStamp,
}

impl Root {
    pub(super) fn sdk(&self) -> bool {
        matches!(
            self.kind,
            Kind::SdkSources | Kind::SdkJar | Kind::Jmod(_) | Kind::Image
        )
    }
}

pub(super) const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Roots {
    items: Vec<Root>,
    seen: HashSet<PathBuf>,
}

impl Roots {
    pub(super) fn into_items(self) -> Vec<Root> {
        self.items
    }
    pub(super) fn add(
        &mut self,
        owner: &Project,
        path: impl AsRef<Path>,
        kind: Kind,
    ) -> Result<()> {
        let path = owner.root().join(owner.relative(path)?);
        if !self.seen.insert(path.clone()) {
            return Ok(());
        }
        let Ok(stamp) = owner.stamp(&path, MAX_ARCHIVE) else {
            return Ok(());
        };
        self.items.push(Root {
            owner: owner.clone(),
            path,
            kind,
            stamp,
        });
        ensure!(self.items.len() <= 4096, "Too many dependency archives");
        Ok(())
    }
    fn sdk(&mut self, budget: &Budget) -> Result<()> {
        let Some(home) = java_home() else {
            return Ok(());
        };
        let sdk = Project::open(home)?;
        for name in ["lib/src.zip", "src.zip"] {
            self.add(&sdk, name, Kind::SdkSources)?;
        }
        if sdk.root().join("jre/lib/rt.jar").is_file() {
            self.legacy_runtime(&sdk, budget, false)
        } else {
            self.modules(&sdk, budget)
        }
    }

    /// Java 8 splits the bootstrap and extension classes across archives.
    /// SDK tools can supply callers, but are not application dependencies.
    pub(super) fn legacy_runtime(
        &mut self,
        sdk: &Project,
        budget: &Budget,
        include_tools: bool,
    ) -> Result<()> {
        self.add(sdk, "jre/lib/rt.jar", Kind::SdkJar)?;
        if include_tools {
            for jar in ["lib/tools.jar", "lib/jconsole.jar"] {
                self.add(sdk, jar, Kind::Standard)?;
            }
        }
        for dir in ["jre/lib", "jre/lib/ext"] {
            for path in sdk.direct_files(dir, budget)? {
                if path.extension().is_some_and(|s| s == "jar") {
                    self.add(sdk, path, Kind::SdkJar)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn modules(&mut self, sdk: &Project, budget: &Budget) -> Result<()> {
        let modules = sdk.direct_files("jmods", budget)?;
        if !modules.iter().any(|p| p.ends_with("java.base.jmod")) {
            return self.add(sdk, "lib/modules", Kind::Image);
        }
        for path in modules {
            if path.extension().is_some_and(|s| s == "jmod") {
                let module = path.file_stem().unwrap().to_string_lossy().into_owned();
                self.add(sdk, path, Kind::Jmod(module))?;
            }
        }
        Ok(())
    }
    fn dependencies(
        &mut self,
        project: &Project,
        model: &ProjectModel,
        cache: &mut crate::maven::Cache,
        budget: &Budget,
    ) -> Result<()> {
        if model.system == rivo_project::BuildSystem::Maven
            && let Some(repo) = crate::maven_repository()
        {
            return crate::maven::discover(self, project, model, &repo, cache, budget);
        }
        *cache = Default::default();
        if model.system == rivo_project::BuildSystem::Gradle
            && let Some(imported) = rivo_toolchain::gradle::load(project, budget)?
        {
            return crate::gradle::discover(self, project, &imported, budget);
        }
        if model.system == rivo_project::BuildSystem::Idea {
            let libs = rivo_toolchain::idea::libraries(project, model, None, true, true, budget)?;
            for tests in [false, true] {
                for library in &libs {
                    let test_only = library.scope == rivo_project::idea::Scope::Test;
                    if test_only != tests {
                        continue;
                    }
                    for location in library.sources.iter().chain(&library.classes) {
                        budget.check()?;
                        if !location.directory {
                            self.add(
                                &location.owner,
                                &location.relative,
                                if tests { Kind::Test } else { Kind::Standard },
                            )?;
                        }
                    }
                }
            }
            return Ok(());
        }
        let Some(base) = BaseDirs::new() else {
            return Ok(());
        };
        let maven = env::var_os("RIVO_MAVEN_REPO")
            .map(PathBuf::from)
            .unwrap_or_else(|| base.home_dir().join(".m2/repository"));
        let gradle = env::var_os("GRADLE_USER_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| base.home_dir().join(".gradle"))
            .join("caches/modules-2/files-2.1");
        let maven = Project::open(maven).ok();
        let gradle = Project::open(gradle).ok();
        for dep in model.dependencies() {
            budget.check()?;
            let (Some((group, name)), Some(version)) =
                (dep.name.split_once(':'), dep.version.as_deref())
            else {
                continue;
            };
            if ![group, name, version].iter().all(|s| valid(s)) {
                continue;
            }
            let jars = [
                format!("{name}-{version}-sources.jar"),
                format!("{name}-{version}.jar"),
            ];
            if let Some(repo) = &maven {
                let dir = PathBuf::from(group.replace('.', "/"))
                    .join(name)
                    .join(version);
                for jar in &jars {
                    self.add(repo, dir.join(jar), Kind::Standard)?;
                }
            }
            if let Some(repo) = &gradle {
                let dir = PathBuf::from(group).join(name).join(version);
                // Gradle stores each artifact in a SHA-1 directory.
                for hash in repo.direct_dirs(&dir, budget)?.into_iter().take(64) {
                    if hash
                        .file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit()))
                    {
                        for jar in &jars {
                            self.add(repo, hash.join(jar), Kind::Standard)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
fn valid(segment: &str) -> bool {
    segment.len() <= 200
        && segment.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+'))
        })
}

pub(super) fn discover(
    project: &Project,
    cache: &mut crate::maven::Cache,
    budget: &Budget,
) -> Result<Vec<Root>> {
    let model = ProjectModel::discover(project, budget)?;
    let mut roots = Roots::default();
    for module in &model.modules {
        for name in ["lib", "libs", "target/dependency", "build/libs"] {
            let dir = Path::new(&module.dir).join(name);
            for path in project.direct_files(dir, budget)? {
                if path.extension().is_some_and(|s| s == "jar" || s == "zip") {
                    roots.add(project, path, Kind::Standard)?;
                }
            }
        }
    }
    roots.dependencies(project, &model, cache, budget)?;
    roots.sdk(budget)?;
    Ok(roots.into_items())
}
