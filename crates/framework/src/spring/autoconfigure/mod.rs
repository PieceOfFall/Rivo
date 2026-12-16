//! Static Spring Boot auto-configuration evidence. Registrations, not
//! optimization metadata, define which classes belong in the candidate list.
mod conditions;
mod metadata;
mod properties;
use crate::spring::{Spring, config};
mod source;
use crate::annotations::short;
use anyhow::{Result, ensure};
pub use metadata::NAMES;
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub struct Query<'a> {
    pub application: Option<&'a str>,
    pub class_name: Option<&'a str>,
    pub requires_class: Option<&'a str>,
    pub property: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub limit: usize,
    pub offset: usize,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Origin {
    kind: &'static str,
    file_path: String,
    line: usize,
}
impl Origin {
    fn new(kind: &'static str, path: &str, line: usize) -> Self {
        Self {
            kind,
            file_path: path.into(),
            line,
        }
    }
}

#[derive(Default)]
struct Entry {
    origins: Vec<Origin>,
    before: BTreeSet<String>,
    after: BTreeSet<String>,
    order: Option<i32>,
    properties: Vec<properties::Property>,
    unknown: Vec<Origin>,
    conditions: BTreeMap<(&'static str, String), Origin>,
}

#[derive(Default)]
pub struct Registry {
    entries: BTreeMap<String, Entry>,
    exclusions: BTreeMap<String, Vec<Origin>>,
    replacements: BTreeMap<String, String>,
    warnings: BTreeSet<String>,
    records: usize,
    size: usize,
}

fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 512
        && name.split('.').all(|s| {
            !s.is_empty()
                && !s.starts_with(|c: char| c.is_ascii_digit())
                && s.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        })
}
fn matches(name: &str, query: &str) -> bool {
    name == query || short(name) == query
}
fn type_id(name: &str) -> String {
    name.replace('$', ".")
}

impl Registry {
    fn allocate(&mut self, path: &str) -> Result<()> {
        self.records += 1;
        self.size += path.len();
        ensure!(
            self.records <= 65_536 && self.size <= 16 << 20,
            "Too much auto-configuration metadata"
        );
        Ok(())
    }
    pub fn warn(&mut self, message: &str) {
        if self.warnings.len() < 32 {
            self.warnings.insert(message.into());
        }
    }
    fn register(&mut self, name: &str, origin: Origin, exclude: bool) -> Result<()> {
        if !valid(name) {
            self.warn("Skipped a non-literal or invalid class reference");
            return Ok(());
        }
        self.allocate(&origin.file_path)?;
        let key = type_id(name);
        if exclude {
            self.exclusions.entry(key).or_default().push(origin);
        } else {
            self.entries.entry(key).or_default().origins.push(origin);
        }
        Ok(())
    }
    pub fn trace(
        mut self,
        p: &Project,
        db: &Snapshot,
        spring: &Spring,
        query: Query<'_>,
        in_libraries: &source::Lookup<'_>,
        budget: &Budget,
    ) -> Result<Value> {
        ensure!((1..=200).contains(&query.limit), "limit must be in 1..=200");
        for name in [query.application, query.class_name, query.requires_class]
            .into_iter()
            .flatten()
        {
            ensure!(valid(name), "Invalid Java class name");
        }
        ensure!(
            query
                .profile
                .is_none_or(|p| p.len() <= 512 && p.split(',').all(|s| config::valid(s.trim()))),
            "Invalid profile"
        );
        ensure!(query.property.is_none_or(config::valid), "Invalid property");
        let property = query.property.map(config::canonical);
        self.project(p, budget)?;
        let scope = source::Scope {
            resolver: rivo_java::Resolver::new(db),
            library: in_libraries,
        };
        let application = self.source(db, query.application, &scope, budget)?;
        self.declarations(db, &scope, budget)?;
        let settings = properties::Settings::read(&mut self, p, db, query.profile, budget)?;
        let mut exclusions = BTreeMap::<String, Vec<Value>>::new();
        for (key, origins) in self.exclusions {
            budget.check()?;
            let name = self.replacements.get(&key).unwrap_or(&key);
            for origin in origins {
                let mut loc = serde_json::to_value(origin)?;
                if name != &key {
                    loc["replacedName"] = json!(key);
                }
                exclusions.entry(name.clone()).or_default().push(loc);
            }
        }
        let mut items = Vec::new();
        let mut total = 0;
        let mut bytes = 0;
        for (name, row) in self.entries {
            budget.check()?;
            if row.origins.is_empty()
                || query
                    .class_name
                    .is_some_and(|wanted| !matches(&name, wanted))
                || property.as_ref().is_some_and(|wanted| {
                    !row.properties
                        .iter()
                        .any(|rule| &config::canonical(&rule.key) == wanted)
                })
                || query.requires_class.is_some_and(|wanted| {
                    !row.conditions
                        .keys()
                        .any(|(kind, ty)| *kind == "ConditionalOnClass" && matches(ty, wanted))
                })
            {
                continue;
            }
            total += 1;
            if total <= query.offset || items.len() >= query.limit {
                continue;
            }
            let found = db.types_named(&name);
            let declaration = match found {
                [id] => Some(db.describe(*id)),
                _ => None,
            };
            let mut conditions = Vec::new();
            for ((kind, ty), origin) in row.conditions {
                budget.check()?;
                let known = !db.types_named(&ty).is_empty() || in_libraries(None, &ty).is_some();
                conditions.push(conditions::evidence(spring, kind, &ty, known, &origin));
            }
            conditions.extend(
                row.properties
                    .into_iter()
                    .map(|rule| settings.evidence(rule)),
            );
            conditions.extend(
                row.unknown
                    .into_iter()
                    .map(|origin| json!({"kind":origin.kind,"status":"unknown","origin":origin})),
            );
            let excluded = exclusions.remove(&name).unwrap_or_default();
            let decision = if !excluded.is_empty() {
                "excluded"
            } else if conditions.iter().any(|c| c["status"] == "notMatched") {
                "conditionsNotMet"
            } else if found.len() > 1 || conditions.iter().any(|c| c["status"] == "unknown") {
                "unknown"
            } else {
                "candidate"
            };
            let item = json!({"className":name,"declaration":declaration,"decision":decision,
                "origins":row.origins,"exclusions":excluded,"conditions":conditions,
                "before":row.before,"after":row.after,"order":row.order});
            bytes += serde_json::to_vec(&item)?.len();
            ensure!(bytes <= 4 << 20, "Reduce the auto-configuration page size");
            items.push(item);
        }
        let next = query.offset.saturating_add(items.len());
        Ok(
            json!({"application":application,"total":total,"items":items,
            "nextOffset":(next<total).then_some(next),"warnings":self.warnings,"staticAnalysis":true,"valuesIncluded":false}),
        )
    }
}
