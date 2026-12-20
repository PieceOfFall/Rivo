//! Quick documentation starts in the declaration's file scope. Keep the
//! ordered compile path request-local and lazy. Inspection lookup can
//! still search the wider catalog to diagnose an inaccessible reference.
use crate::{Libraries, checks::CheckClasspath};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use std::{cell::OnceCell, path::Path};

pub(super) struct Scope<'a> {
    libraries: &'a Libraries,
    project: &'a Project,
    db: &'a Snapshot,
    file: u32,
    budget: &'a Budget,
    selected: OnceCell<Option<CheckClasspath>>,
}

impl<'a> Scope<'a> {
    pub fn new(
        libraries: &'a Libraries,
        project: &'a Project,
        db: &'a Snapshot,
        file: u32,
        budget: &'a Budget,
    ) -> Self {
        Self {
            libraries,
            project,
            db,
            file,
            budget,
            selected: OnceCell::new(),
        }
    }

    fn path(&self) -> Option<&CheckClasspath> {
        self.selected
            .get_or_init(|| {
                let mut cp = self
                    .libraries
                    .check_classpath(self.project, self.budget)
                    .ok()?;
                cp.for_path(
                    self.project,
                    Path::new(self.db.path(self.file)),
                    self.budget,
                )
                .ok()?;
                Some(cp)
            })
            .as_ref()
    }

    pub fn index(&self) -> Option<&crate::checks::index::Index> {
        self.path()?.active()
    }

    pub fn source_visible(&self, other: u32) -> anyhow::Result<bool> {
        self.budget.check()?;
        if self.file == other {
            return Ok(true);
        }
        let Some(cp) = self.path() else {
            return Ok(false);
        };
        cp.source_visible(self.db, self.file, other, self.budget)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index().and_then(|idx| idx.locate(name)).is_some()
    }
}
