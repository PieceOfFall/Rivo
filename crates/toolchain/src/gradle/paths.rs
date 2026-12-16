//! Match Gradle's compiler classpath. For unbuilt project dependencies,
//! include the exported source roots in javac's source path.
use super::{Model, Scope};
use crate::paths::{Paths, SourceSet};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use std::collections::BTreeSet;

impl Model {
    pub(crate) fn compile_paths(&self, set: &SourceSet, budget: &Budget) -> Result<Paths> {
        let root = self.named(&set.module)?;
        let mut sources = root.sources.clone();
        let mut entries = Vec::new();
        let mut sets = BTreeSet::new();
        let scope = if set.tests {
            sources.extend(root.tests.iter().cloned());
            sets.insert(SourceSet {
                module: set.module.clone(),
                tests: false,
            });
            Scope::TestCompile
        } else {
            Scope::Compile
        };
        for entry in root.entries(scope)? {
            budget.check()?;
            if entry.file.is_dir() || entry.file.is_file() {
                entries.push(entry.file.clone());
            }
            if let Some(project) = &entry.project {
                let module = self.named(project)?;
                let tests = module
                    .test_outputs
                    .iter()
                    .any(|dir| entry.file.starts_with(dir));
                if sets.insert(SourceSet {
                    module: module.key().into(),
                    tests,
                }) {
                    sources.extend(module.sources.iter().cloned());
                    if tests {
                        sources.extend(module.tests.iter().cloned());
                    }
                }
            }
        }
        ensure!(
            entries.len() <= 16384 && sources.len() <= 16384,
            "Gradle classpath exceeds limit"
        );
        sources.retain(|p| p.is_dir());
        Ok(Paths {
            entries,
            sources,
            sets: sets.into_iter().collect(),
            complete: true,
        })
    }
}
