use crate::annotations::{arguments, entries, known, short};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Direction, Resolver, Snapshot, SymbolId};
use rivo_syntax::Expr;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn policies(db: &Snapshot, id: SymbolId, class: SymbolId) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    for (target, scope) in [(id, "method"), (class, "type")] {
        for a in &db.symbol(target).annotations {
            let name = short(&a.name);
            if !matches!(
                name,
                "Transactional"
                    | "PreAuthorize"
                    | "PostAuthorize"
                    | "PreFilter"
                    | "PostFilter"
                    | "Secured"
                    | "RolesAllowed"
                    | "Cacheable"
                    | "CachePut"
                    | "CacheEvict"
                    | "Caching"
                    | "Async"
                    | "Retryable"
                    | "Scheduled"
            ) || !known(
                db.unit(target.file),
                &a.name,
                &[
                    "org.springframework.",
                    "jakarta.transaction.",
                    "javax.transaction.",
                    "jakarta.annotation.security.",
                    "javax.annotation.security.",
                ],
            ) || !seen.insert(name)
            {
                continue;
            }
            let mut row = json!({"kind":name,"scope":scope,"line":a.at.line,"filePath":db.path(target.file),
                "attributes":arguments(a).map(|(k,_)|k).collect::<Vec<_>>()});
            if name == "Transactional" {
                let read_only = entries(a, &["readOnly"])
                    .next()
                    .and_then(|v| v.parse::<bool>().ok());
                row["readOnly"] = json!(read_only);
            }
            result.push(row);
        }
    }
    result
}

pub(super) fn limitations(db: &Snapshot, id: SymbolId, class: SymbolId) -> Vec<&'static str> {
    let mut limits = vec![];
    for flag in ["private", "static", "final"] {
        if db.symbol(id).has_flag(flag) {
            limits.push(flag);
        }
    }
    if db.symbol(class).has_flag("final") {
        limits.push("finalClass");
    }
    limits
}

pub(super) fn internal_calls(
    r: &mut Resolver<'_>,
    id: SymbolId,
    class: SymbolId,
    budget: &Budget,
) -> Result<(Vec<Value>, bool)> {
    let mut calls = vec![];
    for (caller, sites) in r.calls(id, Direction::Incoming, budget)? {
        let db = r.db;
        if db.owner_type(caller) != Some(class) {
            continue;
        }
        for site in sites {
            let reference = db.reference(site);
            if matches!(reference.receiver, Expr::Unqualified | Expr::This) {
                if calls.len() >= 100 {
                    return Ok((calls, true));
                }
                calls.push(
                    json!({"caller":db.signature(caller),"line":reference.at.line,
                    "column":reference.at.column,"filePath":db.path(site.file)}),
                );
            }
        }
    }
    Ok((calls, false))
}
