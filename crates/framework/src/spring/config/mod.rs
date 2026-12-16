//! Track Spring configuration provenance. Values live in the input parser only.
//! No process environment, external locations or SpEL evaluation.
mod bindings;
mod classpath;
pub(super) mod properties;
pub(super) mod resources;
mod yaml;

use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub struct Query<'a> {
    pub key: Option<&'a str>,
    pub prefix: Option<&'a str>,
    pub symbol: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub limit: usize,
    pub offset: usize,
}

pub(super) fn canonical(key: &str) -> String {
    key.chars()
        .filter(|c| !matches!(c, '-' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn valid(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || ".-_[]".contains(c))
}

fn placeholders(value: &str) -> impl Iterator<Item = (&str, bool)> {
    value.split("${").skip(1).filter_map(|s| {
        let i = s.find([':', '}'])?;
        let key = s[..i].trim();
        valid(key).then_some((key, s.as_bytes()[i] == b':'))
    })
}

#[derive(Default)]
struct Row {
    key: String,
    definitions: Vec<Value>,
    references: Vec<Value>,
}

#[derive(Default)]
struct Index {
    rows: BTreeMap<String, Row>,
    warnings: Vec<String>,
    bytes: usize,
}
impl Index {
    fn add(&mut self, key: &str, location: Value, definition: bool) -> Result<()> {
        if !valid(key) {
            return Ok(());
        }
        self.bytes += key.len() + serde_json::to_vec(&location)?.len();
        ensure!(
            self.bytes <= 24 * 1024 * 1024 && self.rows.len() <= 100_000,
            "Too many Spring configuration entries"
        );
        let row = self.rows.entry(canonical(key)).or_default();
        if row.key.is_empty() || definition && row.definitions.is_empty() {
            row.key = key.to_owned();
        }
        if definition {
            row.definitions.push(location);
        } else {
            row.references.push(location);
        }
        Ok(())
    }

    fn warn(&mut self, path: &str) {
        if self.warnings.len() < 32 {
            self.warnings
                .push(format!("Unable to analyze configuration in {path}"));
        }
    }
}

fn status(row: &Row) -> &'static str {
    if row.definitions.is_empty() {
        if row.references.iter().all(|r| r["hasDefault"] == true) {
            "defaultAvailable"
        } else {
            "unresolved"
        }
    } else if row.definitions.iter().all(|v| v["active"] == false) {
        "inactive"
    } else {
        "declared"
    }
}

pub fn trace(p: &Project, db: &Snapshot, q: Query<'_>, budget: &Budget) -> Result<Value> {
    ensure!((1..=200).contains(&q.limit), "limit must be in 1..=200");
    for term in [q.key, q.prefix].into_iter().flatten() {
        ensure!(
            valid(term) && !canonical(term).is_empty(),
            "Invalid configuration key"
        );
    }
    ensure!(
        q.profile
            .is_none_or(|p| p.split(',').all(|s| valid(s.trim())) && p.len() <= 512),
        "Invalid profile"
    );
    let wanted = q.key.map(canonical);
    let prefix = q.prefix.map(canonical);
    let symbol = q
        .symbol
        .map(|s| db.lookup(s))
        .transpose()?
        .map(|id| (db.signature(id), db.symbol(id).kind.is_type()));
    let mut index = Index::default();
    resources::collect(p, db, &mut index, q.profile, budget)?;
    bindings::collect(db, &mut index, budget)?;
    let mut items = vec![];
    let mut total = 0;
    let mut bytes = 0;
    for (key, row) in index.rows {
        budget.check()?;
        if wanted.as_ref().is_some_and(|k| k != &key)
            || prefix.as_ref().is_some_and(|p| {
                !key.strip_prefix(p)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(['.', '[']))
            })
        {
            continue;
        }
        if let Some((sym, is_type)) = &symbol
            && !row.references.iter().any(|v| {
                v["symbol"].as_str().is_some_and(|s| {
                    s == sym
                        || *is_type
                            && s.strip_prefix(sym)
                                .is_some_and(|tail| tail.starts_with('.'))
                })
            })
        {
            continue;
        }
        total += 1;
        if total <= q.offset || items.len() >= q.limit || bytes >= 3 * 1024 * 1024 {
            continue;
        }
        let item = json!({"key":row.key,"status":status(&row),"definitions":row.definitions,"references":row.references});
        bytes += serde_json::to_vec(&item)?.len();
        if bytes > 3 * 1024 * 1024 {
            ensure!(
                !items.is_empty(),
                "Too many references to a single configuration key"
            );
        } else {
            items.push(item);
        }
    }
    let next = q.offset.saturating_add(items.len());
    Ok(
        json!({"items":items,"total":total,"nextOffset":(next<total).then_some(next),"warnings":index.warnings,
        "resolution":"source","valuesIncluded":false}),
    )
}
