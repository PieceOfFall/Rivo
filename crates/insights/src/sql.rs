//! Reach SQL through a method or reverse a table lookup to HTTP handlers.
use crate::impact;
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_framework::{
    persistence::{
        Statements, describe,
        mapping::{Mappings, matches_table},
    },
    spring::Spring,
};
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub struct Query<'a> {
    pub symbol: Option<&'a str>,
    pub table: Option<&'a str>,
    pub depth: usize,
    pub limit: usize,
    pub offset: usize,
    pub chars: usize,
    pub include_endpoints: bool,
}

fn matches(item: &Value, table: &str) -> bool {
    item["tables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|name| matches_table(name, table))
}

fn candidates(db: &Snapshot, budget: &Budget) -> Result<BTreeSet<SymbolId>> {
    let mut ids = BTreeSet::new();
    for id in db.symbols() {
        budget.check()?;
        let s = db.symbol(id);
        if s.kind != Kind::Method {
            continue;
        }
        if !s.annotations.is_empty()
            || s.has_flag("abstract")
            || db
                .owner_type(id)
                .is_some_and(|c| db.symbol(c).kind == Kind::Interface)
        {
            ids.insert(id);
            ensure!(
                ids.len() <= 100_000,
                "Narrow the SQL search to a source symbol"
            );
        }
    }
    Ok(ids)
}

pub fn trace(
    p: &Project,
    db: &Snapshot,
    spring: &Spring,
    q: Query<'_>,
    budget: &Budget,
) -> Result<Value> {
    ensure!(
        q.symbol.is_some() || q.table.is_some(),
        "Pass symbolFqn or table"
    );
    ensure!(
        q.table
            .is_none_or(|v| !v.trim().is_empty() && v.len() <= 512),
        "Invalid table name"
    );
    ensure!(
        q.depth <= 12 && (1..=100).contains(&q.limit) && (1..=64_000).contains(&q.chars),
        "Invalid SQL query limits"
    );
    let mut calls = vec![];
    let mut truncated = false;
    let ids = if let Some(name) = q.symbol {
        let root = db.lookup(name)?;
        let mut graph = spring.trace(&mut Resolver::new(db), root, q.depth, 500, budget)?;
        if db.symbol(root).kind.is_type() {
            for (local, member) in db.unit(root.file).symbols.iter().enumerate() {
                if member.kind == Kind::Method && member.owner == Some(root.local) {
                    graph.visited.insert(SymbolId {
                        file: root.file,
                        local: local as u32,
                    });
                }
            }
        }
        calls = graph.edges;
        truncated |= graph.truncated;
        graph.visited
    } else {
        candidates(db, budget)?
    };
    let rows = Statements::collect(p, db, &ids, 64_000, budget)?;
    truncated |= rows.truncated;
    let mut total = 0;
    let mut items = vec![];
    let mut bytes = 0;
    let mut filled = false;
    let mut mappings = None;
    for (id, statements) in rows.by_method {
        for mut item in statements {
            budget.check()?;
            describe(&mut item);
            if item["language"] == "jpql" {
                if mappings.is_none() {
                    mappings = Some(Mappings::collect(db, budget)?);
                }
                if let Some(m) = &mappings {
                    m.resolve_jpql(&mut item);
                }
            }
            if q.table.is_some_and(|name| !matches(&item, name)) {
                continue;
            }
            total += 1;
            if total <= q.offset || items.len() == q.limit || filled {
                continue;
            }
            item["declaration"] = db.describe(id);
            if q.include_endpoints {
                let (endpoints, partial) = impact::endpoints(db, spring, id, budget)?;
                item["endpoints"] = Value::Array(endpoints);
                item["endpointsTruncated"] = json!(partial);
            }
            let sql = item["text"].as_str().unwrap_or("");
            if let Some((i, _)) = sql.char_indices().nth(q.chars) {
                item["text"] = json!(&sql[..i]);
                item["truncated"] = json!(true);
            }
            bytes += serde_json::to_vec(&item)?.len();
            if bytes > 3 * 1024 * 1024 {
                ensure!(!items.is_empty(), "Reduce the SQL output size");
                filled = true;
            } else {
                items.push(item);
            }
        }
    }
    let next = q.offset.saturating_add(items.len());
    let out = json!({"total":total,"items":items,"calls":calls,"warnings":rows.warnings,
        "truncated":truncated,"nextOffset":(next<total).then_some(next)});
    ensure!(
        serde_json::to_vec(&out)?.len() <= 4 * 1024 * 1024,
        "Reduce the SQL output size"
    );
    Ok(out)
}
