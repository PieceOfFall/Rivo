//! Recover Spring Data method-name predicates. Do not fabricate executable SQL.
use super::fields::{Fields, members};
use crate::java_beans::decapitalize;
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Snapshot, SymbolId};
use rivo_syntax::Kind;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SUBJECTS: [&str; 10] = [
    "find", "read", "get", "query", "search", "stream", "count", "exists", "delete", "remove",
];
const OPERATORS: &[&str] = &[
    "IsNotNull",
    "NotNull",
    "IsNull",
    "Null",
    "GreaterThanEqual",
    "LessThanEqual",
    "GreaterThan",
    "LessThan",
    "Between",
    "Before",
    "After",
    "StartingWith",
    "StartsWith",
    "EndingWith",
    "EndsWith",
    "NotContaining",
    "NotContains",
    "Containing",
    "Contains",
    "NotLike",
    "Like",
    "NotIn",
    "In",
    "IsNotEmpty",
    "IsEmpty",
    "IsTrue",
    "True",
    "IsFalse",
    "False",
    "IsNot",
    "Not",
    "Equals",
    "Is",
];

fn clauses(mut text: &str) -> Vec<(Option<&'static str>, &str)> {
    let mut parts = vec![];
    let mut join = None;
    while !text.is_empty() {
        let Some((pos, keyword)) = text.char_indices().skip(1).find_map(|(i, _)| {
            ["And", "Or"]
                .into_iter()
                .find(|word| {
                    text[i..]
                        .strip_prefix(word)
                        .and_then(|rest| rest.chars().next())
                        .is_some_and(char::is_uppercase)
                })
                .map(|w| (i, w))
        }) else {
            parts.push((join, text));
            break;
        };
        parts.push((join, &text[..pos]));
        join = Some(keyword);
        text = &text[pos + keyword.len()..];
    }
    parts
}

fn ordering(
    mut order: &str,
    fields: &BTreeMap<&str, &Value>,
    unresolved: &mut Vec<String>,
) -> Vec<Value> {
    let mut out = vec![];
    while !order.is_empty() {
        let (part, direction) = order
            .char_indices()
            .skip(1)
            .find_map(|(i, _)| {
                ["Asc", "Desc"]
                    .into_iter()
                    .find(|d| {
                        order[i..].strip_prefix(d).is_some_and(|rest| {
                            rest.is_empty() || rest.chars().next().is_some_and(char::is_uppercase)
                        })
                    })
                    .map(|d| (&order[..i], d))
            })
            .unwrap_or((order, ""));
        let name = decapitalize(part);
        if let Some(field) = fields.get(name.as_str()) {
            out.push(json!({"property":name,"column":field["column"],"direction":if direction=="Desc"{"DESC"}else{"ASC"}}));
        } else {
            unresolved.push(part.to_owned());
        }
        order = &order[part.len() + direction.len()..];
    }
    out
}

pub(super) fn queries(
    db: &Snapshot,
    repo: SymbolId,
    source: &Fields,
    budget: &Budget,
) -> Result<Vec<Value>> {
    let fields = source
        .columns
        .iter()
        .chain(&source.relations)
        .filter_map(|field| Some((field["property"].as_str()?, field)))
        .collect::<BTreeMap<_, _>>();
    let mut result = Vec::new();
    for (id, s) in members(db, repo) {
        budget.check()?;
        if s.kind != Kind::Method
            || s.has_flag("static")
            || s.has_flag("default")
            || s.annotated("Query").is_some()
            || s.annotated("NativeQuery").is_some()
        {
            continue;
        }
        let Some((subject, condition)) = s.name.split_once("By") else {
            continue;
        };
        let Some(operation) = SUBJECTS.into_iter().find(|v| {
            subject.strip_prefix(v).is_some_and(|rest| {
                rest.is_empty() || rest.chars().next().is_some_and(char::is_uppercase)
            })
        }) else {
            continue;
        };
        if condition.is_empty() {
            continue;
        }
        ensure!(
            condition.len() <= 4096 && result.len() < 1024,
            "Too many derived predicates"
        );
        let (filter, order) = condition.split_once("OrderBy").unwrap_or((condition, ""));
        let all_ignore = filter
            .strip_suffix("AllIgnoreCase")
            .or_else(|| filter.strip_suffix("AllIgnoringCase"));
        let mut predicates = Vec::new();
        let mut unresolved = vec![];
        for (join, term) in clauses(all_ignore.unwrap_or(filter)) {
            let ignore = term
                .strip_suffix("IgnoreCase")
                .or_else(|| term.strip_suffix("IgnoringCase"));
            let core = ignore.unwrap_or(term);
            let (property, operator) = OPERATORS
                .iter()
                .find_map(|op| {
                    let name = core.strip_suffix(op).filter(|n| !n.is_empty())?;
                    Some((name, *op))
                })
                .unwrap_or((core, "Equals"));
            let name = decapitalize(property);
            let Some(field) = fields.get(name.as_str()) else {
                unresolved.push(term.to_owned());
                continue;
            };
            predicates.push(
                json!({"property":name,"column":field["column"],"operator":operator,
                "join":join,"ignoreCase":ignore.is_some()||all_ignore.is_some()}),
            );
        }
        let order = ordering(order, &fields, &mut unresolved);
        result.push(
            json!({"symbol":db.signature(id),"line":s.at.line,"operation":operation,
            "subject":subject,"predicates":predicates,"orderBy":order,"unresolved":unresolved}),
        );
    }
    Ok(result)
}
