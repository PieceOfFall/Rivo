//! Resolve declarative Gateway routes without contacting the registry,
//! reading environment variables or executing predicates and user code.
mod configuration;
mod filters;
mod predicates;
mod service;

use super::config;
use anyhow::{Result, ensure};
use configuration::{Definition, Modules, Registry, Source};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use serde_json::{Value, json};

pub struct Request<'a> {
    pub route_id: Option<&'a str>,
    pub module: Option<&'a str>,
    pub path: Option<&'a str>,
    pub method: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub host: Option<&'a str>,
    pub offset: usize,
    pub limit: usize,
}

fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn decision(
    registry: &Registry<'_>,
    source: &Source,
    rule: &Definition,
    query: &Request<'_>,
    budget: &Budget,
) -> Result<Option<Value>> {
    let mut variables = predicates::Variables::new();
    let mut uncertain = rule.conditional;
    let mut predicates = Vec::new();
    for condition in rule.predicates.values() {
        budget.check()?;
        let checked = predicates::evaluate(condition, query, &mut variables)?;
        if checked == Some(false) {
            return Ok(None);
        }
        uncertain |= checked.is_none();
        predicates.push(json!({"name":condition.label(),"line":condition.line,"matched":checked}));
    }
    let app = &registry.apps[&source.module];
    let mut path = query
        .path
        .filter(|_| !app.default_unknown)
        .map(str::to_owned);
    let mut applied = Vec::new();
    // RouteDefinitionRouteLocator numbers the two lists independently
    // starting at one. A stable sort keeps defaults first at equal order.
    let mut sequence = app
        .defaults
        .values()
        .enumerate()
        .map(|(n, filter)| (n, true, filter))
        .chain(
            rule.filters
                .values()
                .enumerate()
                .map(|(n, filter)| (n, false, filter)),
        )
        .collect::<Vec<_>>();
    sequence.sort_by_key(|(n, ..)| *n);
    let mut prefixed = false;
    for (_, global, filter) in sequence {
        budget.check()?;
        let prefix = filter.name.eq_ignore_ascii_case("PrefixPath");
        let skip = prefix && prefixed;
        let next = if skip {
            path.clone()
        } else {
            path.as_deref()
                .and_then(|p| filters::apply(filter, p, &variables))
        };
        prefixed |= prefix && next.is_some();
        let mut state = json!({"name":filter.label(),"line":filter.line,"defaultFilter":global,"pathKnown":next.is_some()});
        if skip {
            state["skipped"] = true.into();
        }
        if let Some(file) = &filter.source {
            state["filePath"] = json!(file);
        }
        if next != path && next.is_some() {
            state["path"] = json!(next);
        }
        applied.push(state);
        path = next;
    }
    let status = if query.path.is_none() {
        "listed"
    } else if uncertain || path.is_none() {
        "conditional"
    } else {
        "match"
    };
    let mut item = json!({"routeId":rule.route_id,"gatewayModule":source.module,"filePath":source.path,
        "line":rule.line,"order":rule.order,"position":source.n,"status":status,"predicates":predicates,
        "filters":applied,"rewrittenPath":path,"handlers":[]});
    let resolution = service::resolve(registry, &rule.uri, path.as_deref(), &mut item);
    item["resolution"] = json!(resolution);
    Ok(Some(item))
}

pub fn trace(
    project: &Project,
    db: &Snapshot,
    modules: &Modules<'_>,
    mut query: Request<'_>,
    budget: &Budget,
) -> Result<Value> {
    ensure!((1..=100).contains(&query.limit), "limit must be in 1..=100");
    ensure!(
        query.route_id.is_none_or(id)
            && query.module.is_none_or(|s| !s.is_empty() && s.len() <= 512),
        "Invalid Gateway route ID or module"
    );
    ensure!(
        query.host.is_none_or(id)
            && query.method.is_none_or(|s| !s.is_empty()
                && s.len() <= 24
                && s.bytes().all(|b| b.is_ascii_alphabetic())),
        "Invalid HTTP host or method"
    );
    ensure!(
        query
            .profile
            .is_none_or(|p| p.len() <= 512 && p.split(',').all(|name| config::valid(name.trim()))),
        "Invalid Spring profile"
    );
    ensure!(
        query.path.is_none_or(|p| p.len() <= 4096
            && p.starts_with('/')
            && !p.contains(['\\', '\r', '\n', '\0'])),
        "Expected a request path starting with /"
    );
    query.path = query.path.and_then(|path| path.split(['?', '#']).next());
    let mut registry = Registry::new(modules);
    config::resources::collect(project, db, &mut registry, query.profile, budget)?;
    let mut rules = registry
        .rules
        .iter()
        .filter(|(key, row)| registry.select(key, row, &query))
        .collect::<Vec<_>>();
    rules.sort_by_key(|(source, rule)| (rule.order, *source));
    let mut items = Vec::new();
    let mut total = 0;
    let mut bytes = 0;
    for (source, rule) in rules {
        budget.check()?;
        if let Some(item) = decision(&registry, source, rule, &query, budget)? {
            total += 1;
            if total <= query.offset || items.len() >= query.limit {
                continue;
            }
            bytes += serde_json::to_vec(&item)?.len();
            ensure!(
                bytes <= 2 << 20,
                "Gateway route descriptions exceed 2 MiB. Reduce limit"
            );
            items.push(item);
        }
    }
    let next = query.offset.saturating_add(items.len());
    let mut report = json!({"items":items,"total":total,"warnings":registry.warnings});
    if next < total {
        report["nextOffset"] = json!(next);
    }
    Ok(report)
}
