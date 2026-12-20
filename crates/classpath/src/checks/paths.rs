//! Consult only already available compile-time artifacts. Never run a
//! project plugin, resolve online, or fall back to the global search path.
use super::CheckClasspath;
use crate::roots::{Kind, Root, Roots};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_project::{BuildSystem, Module, maven::Classpath};
use rivo_toolchain::{gradle, idea};
use std::path::Path;

impl CheckClasspath {
    pub(super) fn roots(
        &self,
        p: &Project,
        module: &Module,
        tests: bool,
        budget: &Budget,
    ) -> Result<Vec<Root>> {
        let mut roots = Roots::default();
        let name = &module.name;
        match self.model.system {
            BuildSystem::Plain => {
                for dir in ["lib", "libs"] {
                    for path in p.direct_files(Path::new(&module.dir).join(dir), budget)? {
                        budget.check()?;
                        if path.extension().is_some_and(|s| s == "jar" || s == "zip")
                            && !path.to_string_lossy().ends_with("-sources.jar")
                        {
                            roots.add(p, path, Kind::Standard)?;
                        }
                    }
                }
            }
            BuildSystem::Maven => {
                if let Some(repo) = crate::maven_repository() {
                    let scope = if tests {
                        Classpath::Test
                    } else {
                        Classpath::Compile
                    };
                    let graph = self
                        .libraries
                        .maven(p, &self.model, Some(name), scope, budget)?;
                    for item in &graph.artifacts {
                        budget.check()?;
                        if let Some(path) = item.archive(false) {
                            roots.add(&repo, path, Kind::Standard)?;
                        }
                    }
                }
            }
            BuildSystem::Idea => {
                for lib in idea::analysis_libraries(p, &self.model, name, tests, false, budget)? {
                    for entry in lib.classes {
                        budget.check()?;
                        if !entry.directory {
                            roots.add(&entry.owner, entry.relative, Kind::Standard)?;
                        }
                    }
                }
            }
            BuildSystem::Gradle => {
                if let Some(model) = &self.imported {
                    let repositories = gradle::Roots::new(p);
                    let scope = if tests {
                        gradle::Scope::TestCompile
                    } else {
                        gradle::Scope::Compile
                    };
                    for entry in model.named(name)?.paths.get(&scope).into_iter().flatten() {
                        budget.check()?;
                        if entry.project.is_none()
                            && entry
                                .file
                                .extension()
                                .is_some_and(|s| s == "jar" || s == "zip")
                            && let Some(owner) = repositories.owner(&entry.file)
                        {
                            roots.add(owner, &entry.file, Kind::Standard)?;
                        }
                    }
                }
            }
        }
        Ok(roots.into_items())
    }
}

/// Only sources attached to the selected binary are eligible. The same
/// class name in a different dependency must not contribute its comments.
impl CheckClasspath {
    pub(crate) fn attachments(
        &self,
        p: &Project,
        binary: &Root,
        budget: &Budget,
    ) -> Result<Vec<Root>> {
        let mut out = Roots::default();
        match self.model.system {
            BuildSystem::Idea => {
                let Some(selection) = self.last.as_ref() else {
                    return Ok(Vec::new());
                };
                for lib in idea::libraries(
                    p,
                    &self.model,
                    Some(&selection.module),
                    selection.tests,
                    false,
                    budget,
                )? {
                    if lib
                        .classes
                        .iter()
                        .any(|c| !c.directory && c.owner.root().join(&c.relative) == binary.path)
                    {
                        for src in lib.sources {
                            budget.check()?;
                            if !src.directory {
                                out.add(&src.owner, src.relative, Kind::Standard)?;
                            }
                        }
                        break;
                    }
                }
            }
            BuildSystem::Gradle => crate::gradle::sources(
                &mut out,
                &binary.owner,
                &binary.path,
                &Kind::Standard,
                budget,
            )?,
            BuildSystem::Plain | BuildSystem::Maven => {
                if let Some(stem) = binary.path.file_stem().and_then(|s| s.to_str()) {
                    out.add(
                        &binary.owner,
                        binary.path.with_file_name(format!("{stem}-sources.jar")),
                        Kind::Standard,
                    )?;
                }
            }
        }
        Ok(out.into_items())
    }
}
