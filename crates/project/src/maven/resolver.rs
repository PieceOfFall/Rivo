//! Read every distinct descriptor at most once per operation. Neither
//! malformed imports nor missing parents trigger network resolution.
use super::{
    coordinates::{file, segment},
    descriptors::Descriptor,
    graph::{self, Classpath, Resolution},
};
use crate::{BuildSystem, ProjectModel, xml};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Location {
    Reactor(PathBuf),
    Local(PathBuf),
}

impl Location {
    pub(super) fn parts<'a>(
        &self,
        project: &'a Project,
        repo: Option<&'a Project>,
    ) -> Option<(&'a Project, &Path)> {
        Some(match self {
            Self::Reactor(file) => (project, file),
            Self::Local(file) => (repo?, file),
        })
    }
}

pub(super) const MAX_POM: u64 = 4 << 20;
#[derive(Clone, PartialEq, Eq)]
pub(super) enum Stamp {
    Project(Option<[u8; 32]>),
    Local(Option<rivo_core::FileStamp>),
}

impl Location {
    pub fn stamp(&self, project: &Project, repo: Option<&Project>) -> Stamp {
        match self {
            Self::Reactor(path) => Stamp::Project(project.content_hash(path, MAX_POM).ok()),
            Self::Local(path) => Stamp::Local(repo.and_then(|r| r.stamp(path, MAX_POM).ok())),
        }
    }
}

pub(super) struct Resolver<'a> {
    pub project: &'a Project,
    pub repository: Option<&'a Project>,
    pub budget: &'a Budget,
    pub reactor: BTreeMap<String, PathBuf>,
    pub result: Resolution,
    descriptors: BTreeMap<Location, Option<Arc<Descriptor>>>,
    active: BTreeSet<Location>,
    bytes: usize,
    pub declarations: usize,
    pub records: usize,
    pub work: usize,
}

impl Resolver<'_> {
    pub fn warn(&mut self, message: impl Into<String>) {
        self.result.incomplete = true;
        if self.result.warnings.len() < 128 {
            self.result.warnings.insert(message.into());
        }
    }

    pub fn lookup(&mut self, name: &str, version: &str) -> Result<Option<Arc<Descriptor>>> {
        if !segment(version) {
            self.warn(format!("Non-exact or unresolved version for {name}"));
            return Ok(None);
        }
        let gav = format!("{name}:{version}");
        let Some(relative) = file(name, version, None, "pom") else {
            self.warn("Invalid dependency coordinate");
            return Ok(None);
        };
        let location = self
            .reactor
            .get(&gav)
            .cloned()
            .map(Location::Reactor)
            .unwrap_or(Location::Local(relative));
        self.read(location, &gav)
    }

    pub fn read(&mut self, location: Location, label: &str) -> Result<Option<Arc<Descriptor>>> {
        self.budget.check()?;
        if let Some(hit) = self.descriptors.get(&location) {
            return Ok(hit.clone());
        }
        if self.active.contains(&location) || self.active.len() >= 32 {
            self.warn(format!("Cyclic or too deep parent or BOM chain at {label}"));
            return Ok(None);
        }
        ensure!(
            self.result.inputs.len() < 4096,
            "Too many Maven descriptors"
        );
        let Some((owner, path)) = location.parts(self.project, self.repository) else {
            self.warn(format!("No Maven repository configured for {label}"));
            return Ok(None);
        };
        self.result.inputs.insert(
            location.clone(),
            location.stamp(self.project, self.repository),
        );
        self.active.insert(location.clone());
        let descriptor = if let Some(text) = owner
            .bytes(path, MAX_POM)
            .ok()
            .and_then(|v| String::from_utf8(v).ok())
        {
            self.bytes += text.len();
            ensure!(self.bytes <= 64 << 20, "Maven descriptors exceed 64 MiB");
            match xml(&text) {
                Ok(doc) if doc.root_element().has_tag_name("project") => {
                    let descriptor = Descriptor::parse(self, doc.root_element(), label)?;
                    if matches!(location, Location::Local(_)) && descriptor.gav != label {
                        self.warn(format!("POM coordinate mismatch at {label}"));
                        None
                    } else {
                        Some(Arc::new(descriptor))
                    }
                }
                _ => {
                    self.warn(format!("Invalid local POM for {label}"));
                    None
                }
            }
        } else {
            self.warn(format!("Local POM unavailable for {label}"));
            None
        };
        self.active.remove(&location);
        self.descriptors.insert(location, descriptor.clone());
        Ok(descriptor)
    }
}

/// Resolve one reactor module or the union of module classpaths against
/// fixed coordinates in a local repository. Never invokes Maven or wrappers.
pub fn resolve(
    project: &Project,
    model: &ProjectModel,
    repository: Option<&Project>,
    module: Option<&str>,
    scope: Classpath,
    budget: &Budget,
) -> Result<Resolution> {
    ensure!(
        model.system == BuildSystem::Maven,
        "Local dependency resolution requires a Maven project"
    );
    if let Some(name) = module {
        model.by_name(name)?;
    }
    let mut resolver = Resolver {
        project,
        repository,
        budget,
        reactor: BTreeMap::new(),
        result: Resolution::default(),
        descriptors: BTreeMap::new(),
        active: BTreeSet::new(),
        bytes: 0,
        declarations: 0,
        records: 0,
        work: 0,
    };
    for m in &model.modules {
        if let (Some(group), Some(version)) = (&m.group, &m.version) {
            let gav = format!("{group}:{}:{version}", m.name);
            ensure!(
                resolver
                    .reactor
                    .insert(gav, m.build_file.clone().into())
                    .is_none(),
                "Duplicate Maven module coordinate"
            );
        }
    }
    for m in &model.modules {
        budget.check()?;
        if module.is_some_and(|name| name != m.name) {
            continue;
        }
        if let Some(root) =
            resolver.read(Location::Reactor(m.build_file.clone().into()), &m.name)?
        {
            graph::resolve(&mut resolver, root, &m.name, scope)?;
        }
    }
    Ok(resolver.result)
}
