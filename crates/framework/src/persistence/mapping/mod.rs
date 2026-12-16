//! Source-declared persistence mappings. Naming strategies, schema defaults
//! and repository proxies can be supplied at runtime. Never guess their SQL.
mod derived;
mod fields;
mod repositories;

use crate::annotations::{first, known};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const JPA: &[&str] = &["javax.persistence.", "jakarta.persistence."];
const PLUS: &[&str] = &["com.baomidou.mybatisplus.annotation."];

pub struct Entity {
    id: SymbolId,
    name: String,
    table: Option<String>,
    plus: bool,
}

impl Entity {
    fn collect(db: &Snapshot, id: SymbolId) -> Option<Self> {
        let s = db.symbol(id);
        let unit = db.unit(id.file);
        let class =
            |key, scopes: &[&str]| s.annotated(key).filter(|a| known(unit, &a.name, scopes));
        let (name, table, plus) = if let Some(entity) = class("Entity", JPA) {
            (
                first(entity, &["name"]).unwrap_or_else(|| s.name.clone()),
                class("Table", JPA),
                false,
            )
        } else {
            let table = class("TableName", PLUS)?;
            (s.name.clone(), Some(table), true)
        };
        let table = table.and_then(|t| {
            let name = first(t, if plus { &["value"] } else { &["name"] })?;
            Some(if let Some(schema) = first(t, &["schema"]) {
                format!("{schema}.{name}")
            } else {
                name
            })
        });
        Some(Self {
            id,
            name,
            table,
            plus,
        })
    }
}

/// Resolve entity names only when unique across the snapshot. Even an entity
/// lacking an explicit table contributes to ambiguity.
pub struct Mappings {
    entities: Vec<Entity>,
    jpql: BTreeMap<String, Option<String>>,
}

pub struct Filter<'a> {
    pub entity: Option<&'a str>,
    pub table: Option<&'a str>,
    pub column: Option<&'a str>,
    pub offset: usize,
    pub limit: usize,
}

pub fn matches_table(name: &str, filter: &str) -> bool {
    name.eq_ignore_ascii_case(filter)
        || (!filter.contains('.')
            && name
                .rsplit('.')
                .next()
                .is_some_and(|short| short.eq_ignore_ascii_case(filter)))
}

impl Mappings {
    pub fn collect(db: &Snapshot, budget: &Budget) -> Result<Self> {
        let mut entities = vec![];
        let mut jpql = BTreeMap::new();
        for id in db.symbols() {
            let s = db.symbol(id);
            if !matches!(s.kind, Kind::Class | Kind::Record) || s.annotations.is_empty() {
                continue;
            }
            budget.check()?;
            if let Some(entity) = Entity::collect(db, id) {
                if !entity.plus {
                    for key in BTreeSet::from([entity.name.clone(), db.fqn(id)]) {
                        jpql.entry(key)
                            .and_modify(|t| *t = None)
                            .or_insert_with(|| entity.table.clone());
                    }
                }
                ensure!(entities.len() < 50_000, "Too many mapped entity classes");
                entities.push(entity);
            }
        }
        Ok(Self { entities, jpql })
    }

    pub fn resolve_jpql(&self, statement: &mut Value) {
        let Some(names) = statement["entities"].as_array() else {
            return;
        };
        let mut unresolved = vec![];
        let mut tables = BTreeSet::new();
        for name in names.iter().filter_map(Value::as_str) {
            if let Some(Some(table)) = self.jpql.get(name) {
                tables.insert(table);
            } else {
                unresolved.push(name.to_owned());
            }
        }
        statement["tables"] = json!(tables);
        statement["unresolvedEntities"] = json!(unresolved);
    }

    pub fn query(&self, db: &Snapshot, q: Filter<'_>, budget: &Budget) -> Result<Value> {
        ensure!((1..=100).contains(&q.limit), "limit must be in 1..=100");
        for term in [q.table, q.column, q.entity].into_iter().flatten() {
            ensure!(
                !term.trim().is_empty() && term.len() <= 512,
                "Invalid mapping filter"
            );
        }
        let r = Resolver::new(db);
        let repos = repositories::collect(db, &r, budget)?;
        let mut items = vec![];
        let mut total = 0;
        let mut bytes = 0;
        for entity in &self.entities {
            budget.check()?;
            let id = entity.id;
            if q.table
                .is_some_and(|n| !entity.table.as_ref().is_some_and(|t| matches_table(t, n)))
                || q.entity
                    .is_some_and(|n| entity.name != n && db.symbol(id).name != n && db.fqn(id) != n)
            {
                continue;
            }
            let fields = fields::collect(db, &r, entity, budget)?;
            if let Some(name) = q.column
                && !fields.matches(name)
            {
                continue;
            }
            total += 1;
            if total <= q.offset || items.len() >= q.limit || bytes >= 3 * 1024 * 1024 {
                continue;
            }
            let symbol = db.fqn(id);
            let mut repositories = Vec::new();
            for repo in repos.get(&symbol).into_iter().flatten() {
                budget.check()?;
                let mut row = db.describe(*repo);
                if !entity.plus {
                    row["derivedQueries"] =
                        Value::Array(derived::queries(db, *repo, &fields, budget)?);
                }
                repositories.push(row);
            }
            let item = json!({"symbol":symbol, "entity":entity.name, "filePath":db.path(id.file),
                "line":db.symbol(id).at.line, "framework":if entity.plus{"mybatis-plus"}else{"jpa"},
                "table":entity.table,"columns":fields.columns, "relations":fields.relations, "repositories":repositories});
            bytes += serde_json::to_vec(&item)?.len();
            if bytes > 3 * 1024 * 1024 {
                ensure!(!items.is_empty(), "Entity exceeds response size limit");
            } else {
                items.push(item);
            }
        }
        let next = q.offset.saturating_add(items.len());
        Ok(json!({"total":total, "items":items, "nextOffset":(next<total).then_some(next)}))
    }
}
