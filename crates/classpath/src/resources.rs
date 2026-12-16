//! Selected META-INF resources from the same bounded, read-only catalog
//! used by library navigation. No class loading or build script execution.
use crate::{Libraries, archive::Location, catalog::Catalog};
use anyhow::{Result, ensure};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
struct Cached {
    data: HashMap<usize, Arc<[u8]>>,
    bytes: usize,
}

#[derive(Default)]
pub(super) struct Resources {
    paths: Vec<Location>,
    cache: Mutex<Cached>,
    bytes: usize,
    truncated: bool,
}
impl Resources {
    pub fn record(&mut self, root: usize, path: &str) {
        if path.ends_with('/') || path.starts_with("META-INF/versions/") {
            return;
        }
        if self.paths.len() >= 65_536 || self.bytes.saturating_add(path.len()) > 4 << 20 {
            self.truncated = true;
            return;
        }
        self.bytes += path.len();
        self.paths.push(Location {
            root,
            entry: path.to_owned(),
        });
    }
}

pub struct Resource {
    pub name: String,
    pub path: String,
    pub bytes: Arc<[u8]>,
}

pub struct Metadata {
    catalog: Arc<Catalog>,
    pub entries: Vec<Resource>,
    pub incomplete: bool,
}

impl Metadata {
    /// An unqualified source name must have exactly one candidate in scope.
    /// Literal metadata names already refer to their full binary type.
    pub fn class_name(&self, scope: Option<&rivo_syntax::Unit>, name: &str) -> Option<String> {
        let main = |class: &str| {
            self.catalog.get(class).is_some_and(|loc| {
                !matches!(
                    self.catalog.archives.roots[loc.root].kind,
                    crate::roots::Kind::Test
                )
            })
        };
        let Some(unit) = scope else {
            return main(name).then(|| name.into());
        };
        let mut choices = crate::documentation::qualify(&self.catalog, unit, name);
        choices.retain(|name| main(name));
        if choices.len() == 1 {
            choices.pop_first()
        } else {
            None
        }
    }
}

impl Catalog {
    fn resource(&self, id: usize, loc: &Location, budget: &Budget) -> Result<Arc<[u8]>> {
        if let Some(data) = self.resources.cache.lock().data.get(&id).cloned() {
            return Ok(data);
        }
        let data = Arc::<[u8]>::from(self.archives.content(loc, budget)?);
        budget.check()?;
        let mut cache = self.resources.cache.lock();
        if !cache.data.contains_key(&id)
            && cache.data.len() < 1024
            && cache.bytes + data.len() <= 2 << 20
        {
            cache.bytes += data.len();
            cache.data.insert(id, data.clone());
        }
        Ok(data)
    }
}

impl Libraries {
    pub fn metadata(&self, project: &Project, names: &[&str], budget: &Budget) -> Result<Metadata> {
        ensure!(names.len() <= 32, "Too many resource names");
        let catalog = self.index(project, budget)?;
        let mut incomplete = catalog.skipped != 0 || catalog.resources.truncated;
        let mut bytes = 0;
        let mut entries = Vec::new();
        for (id, loc) in catalog.resources.paths.iter().enumerate() {
            budget.check()?;
            let name = loc
                .entry
                .strip_prefix("BOOT-INF/classes/")
                .unwrap_or(&loc.entry);
            if !names.contains(&name) {
                continue;
            }
            ensure!(entries.len() < 1024, "Too many dependency resources");
            let Ok(data) = catalog.resource(id, loc, budget) else {
                budget.check()?;
                incomplete = true;
                continue;
            };
            bytes += data.len();
            ensure!(bytes <= 16 << 20, "Dependency metadata exceeds 16 MiB");
            entries.push(Resource {
                name: name.into(),
                path: catalog.archives.path(loc),
                bytes: data,
            });
        }
        Ok(Metadata {
            catalog,
            entries,
            incomplete,
        })
    }
}
