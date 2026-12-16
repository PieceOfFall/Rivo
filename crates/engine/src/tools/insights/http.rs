use super::{Invocation, Registry};
use crate::{
    number,
    schema::{boolean, int, string, tool},
};
use anyhow::{Result, ensure};
use rivo_framework::persistence::Statements;
use rivo_framework::spring::{Route, Spring, advice::AdviceIndex};
use rivo_java::{Resolver, Snapshot};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn register(r: &mut Registry) {
    r.blocking(
        tool("trace_http_endpoint","Find Spring MVC routes and trace source calls through injected implementations to Feign clients and MyBatis or annotated SQL. No requests or SQL are executed.")
            .opt("path",string(),"Request path, optionally a concrete instance of a template.")
            .opt("httpMethod",string(),"HTTP method, e.g. GET.")
            .opt("symbolFqn",string(),"Restrict to a handler or its declaration on an interface.")
            .opt("depth",int(),"Call depth, 0 to 12. Zero lists routes.")
            .opt("offset",int(),"Number of matching routes to skip.")
            .opt("limit",int(),"Page size from 1 through 100.")
            .opt("maxNodes",int(),"Maximum call nodes per route, default 100.")
            .opt("includeAdvice",boolean(),"Show static Spring advice matches and policies along the call path.")
            .opt("includeSql",boolean(),"Read annotated SQL and mapper XML. Defaults to true.")
            .opt("maxSqlChars",int(),"Limit each SQL template to this many characters.")
            .opt("timeout",int(),"Time limit in milliseconds.")
            .enhanced(),
        trace
    );
}

fn trace(i: Invocation) -> Result<Value> {
    let args = &i.args;
    let page = number(args, "limit", 20)?;
    let offset = number(args, "offset", 0)?;
    let path = args["path"].as_str();
    let method = args["httpMethod"].as_str();
    let symbol = args["symbolFqn"].as_str();
    let depth = number(
        args,
        "depth",
        if path.is_some() || symbol.is_some() {
            6
        } else {
            0
        },
    )?;
    ensure!(
        (1..=100).contains(&page),
        "Invalid trace or pagination limit"
    );
    ensure!(
        path.is_none_or(|s| s.starts_with('/') && s.len() <= 4096),
        "Expected an HTTP path starting with /"
    );
    let db = i.workspace.index.snapshot(&i.budget)?;
    let model = i.workspace.spring.resolve(&db, &i.budget)?;
    let handler = symbol.map(|s| db.lookup(s)).transpose()?;
    let (matches, less_specific) = model.matching_routes(method, path, handler, &i.budget)?;
    let total = matches.len();
    let selected = matches.into_iter().skip(offset).take(page);
    let mut output = render(&i, &db, &model, selected, depth)?;
    let next = offset.saturating_add(output["items"].as_array().unwrap().len());
    output["total"] = json!(total);
    output["lessSpecificMatches"] = json!(less_specific);
    if next < total {
        output["nextOffset"] = json!(next);
    }
    Ok(output)
}

/// Both direct HTTP and Gateway traces collect mapper SQL just once for
/// the selected page, using the same source snapshot and call graph budget.
pub(super) fn render<'a>(
    i: &Invocation,
    db: &Snapshot,
    model: &Spring,
    selected: impl IntoIterator<Item = &'a Route>,
    depth: usize,
) -> Result<Value> {
    let args = &i.args;
    let nodes = number(args, "maxNodes", 100)?;
    let chars = number(args, "maxSqlChars", 4000)?;
    ensure!(
        depth <= 12 && (1..=1000).contains(&nodes) && (1..=64000).contains(&chars),
        "Invalid trace or pagination limit"
    );
    let mut r = Resolver::new(db);
    let mut symbols = BTreeSet::new();
    let mut traces = Vec::new();
    let mut available = 2500usize;
    for route in selected {
        let graph = model.trace(
            &mut r,
            route.handler,
            depth,
            nodes.min(available).max(1),
            &i.budget,
        )?;
        available = available.saturating_sub(graph.visited.len());
        symbols.extend(graph.visited.iter().copied());
        traces.push((route, graph));
    }
    let statements = if depth != 0 && args["includeSql"].as_bool().unwrap_or(true) {
        Statements::collect(&i.workspace.project, db, &symbols, chars, &i.budget)?
    } else {
        Default::default()
    };
    let advice = (args["includeAdvice"] == true)
        .then(|| AdviceIndex::collect(db, &i.budget))
        .transpose()?;
    let mut items = vec![];
    let mut bytes = 0;
    for (route, graph) in traces {
        let mut item = route.describe(db);
        let sql = graph
            .visited
            .iter()
            .filter_map(|id| statements.by_method.get(id))
            .flatten()
            .collect::<Vec<_>>();
        if let Some(index) = &advice {
            let mut match_bytes = bytes;
            let mut matches = vec![];
            for id in &graph.visited {
                i.budget.check()?;
                if let Some(candidate) = index.for_method(&r, *id, None) {
                    match_bytes += serde_json::to_vec(&candidate)?.len();
                    ensure!(
                        match_bytes <= 4 * 1024 * 1024,
                        "Advice results exceed 4 MiB. Reduce depth or maxNodes"
                    );
                    matches.push(candidate);
                }
            }
            item["interceptors"] = Value::Array(matches);
        }
        item["calls"] = Value::Array(graph.edges);
        item["clients"] = Value::Array(graph.clients);
        item["sql"] = json!(sql);
        item["truncated"] = json!(graph.truncated || statements.truncated);
        bytes += serde_json::to_vec(&item)?.len();
        if bytes > 4 * 1024 * 1024 {
            ensure!(
                !items.is_empty(),
                "Trace exceeds 4 MiB. Reduce depth, maxNodes or maxSqlChars"
            );
            break;
        }
        items.push(item);
    }
    let mut output = json!({"items":items,"warnings":statements.warnings});
    if let Some(index) = advice {
        output["unsupportedAdvice"] = Value::Array(index.unsupported);
    }
    Ok(output)
}
