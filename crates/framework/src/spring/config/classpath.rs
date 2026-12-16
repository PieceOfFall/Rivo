//! A project-local classpath for configuration imports. Never turn an
//! annotation or import value into a filesystem path or network request.
use super::resources::{Setting, resource};
use crate::{annotations::strings, spring::beans::spring};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project, slash};
use rivo_java::Snapshot;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) struct File {
    pub path: String,
    pub properties: bool,
    pub profile: Option<String>,
    pub source: &'static str,
}

#[derive(Default)]
pub(super) struct Sources {
    paths: BTreeMap<String, Vec<String>>,
    pending: VecDeque<File>,
    seen: BTreeSet<String>,
}

impl Sources {
    pub fn discover(p: &Project, db: &Snapshot, budget: &Budget) -> Result<Self> {
        let mut out = Self::default();
        let mut count = 0;
        for entry in p.walk(false) {
            budget.check()?;
            let entry = entry?;
            if !entry.file_type().is_some_and(|ty| ty.is_file())
                || !matches!(
                    entry.path().extension().and_then(|s| s.to_str()),
                    Some("properties" | "yaml" | "yml")
                )
            {
                continue;
            }
            count += 1;
            ensure!(count <= 50_000, "Too many project resources");
            let path = slash(entry.path().strip_prefix(p.root())?);
            let classpath = path
                .rsplit_once("/resources/")
                .map_or(path.as_str(), |(_, name)| name);
            out.paths
                .entry(classpath.to_owned())
                .or_default()
                .push(path.clone());
            if let Some((properties, profile)) = resource(entry.path()) {
                out.seen.insert(path.clone());
                out.pending.push_back(File {
                    path,
                    properties,
                    profile: profile.map(str::to_owned),
                    source: "SpringBoot",
                });
            }
        }
        for id in db.symbols() {
            if let Some(a) = db.symbol(id).annotated("PropertySource")
                && spring(db.unit(id.file), a)
            {
                budget.check()?;
                for name in strings(a, &["value"]) {
                    out.import(&name, "PropertySource");
                }
            }
        }
        Ok(out)
    }

    fn import(&mut self, raw: &str, source: &'static str) {
        let raw = raw.trim();
        let raw = raw.strip_prefix("optional:").unwrap_or(raw);
        let Some(path) = raw.strip_prefix("classpath:") else {
            return;
        };
        let key = path.trim_start_matches('/');
        if let Some(files) = self.paths.remove(key) {
            for path in files {
                if self.seen.insert(path.clone()) {
                    self.pending.push_back(File {
                        properties: path.ends_with(".properties"),
                        path,
                        profile: None,
                        source,
                    });
                }
            }
        }
    }

    pub fn enqueue(&mut self, settings: &[Setting]) {
        for entry in settings.iter().filter(|s| {
            s.key == "spring.config.import" || s.key.starts_with("spring.config.import[")
        }) {
            for name in entry.value.split(',') {
                self.import(name, "ConfigImport");
            }
        }
    }
    pub fn next(&mut self) -> Option<File> {
        self.pending.pop_front()
    }
}
