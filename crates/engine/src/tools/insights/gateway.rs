use super::{Invocation, Registry, http};
use crate::{
    number,
    schema::{boolean, int, string, tool},
};
use anyhow::{Result, ensure};
use rivo_framework::spring::gateway::{self, Request};
use rivo_project::ProjectModel;
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn register(r: &mut Registry) {
    r.blocking(
        tool("trace_gateway_route","Inspect Spring Cloud Gateway routes, simulate supported path filters and follow declared local service names into HTTP handlers and SQL. No requests or SQL are executed.")
        .opt("path",string(),"Request path starting with /. Omit to list route definitions.")
        .opt("httpMethod",string(),"HTTP method such as GET or POST.")
        .opt("host",string(),"Request hostname without a port.")
        .opt("routeId",string(),"Exact Gateway route identifier.")
        .opt("gatewayModule",string(),"Limit results to this Gateway module.")
        .opt("profile",string(),"Comma-separated active Spring profile names.")
        .opt("depth",int(),"Call depth per handler from 0 to 12. Default 6 for a request.")
        .opt("maxNodes",int(),"Call graph node limit per handler. Default 100.")
        .opt("includeSql",boolean(),"Collect MyBatis and annotated SQL. Default true.")
        .opt("maxSqlChars",int(),"Limit each SQL template to this many characters.")
        .opt("includeAdvice",boolean(),"Report static Spring advice matches.")
        .opt("offset",int(),"Skip matching routes.")
        .opt("limit",int(),"Page size from 1 to 100. Default 20.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),trace
    );
}

fn trace(i: Invocation) -> Result<Value> {
    let args = &i.args;
    let project = &i.workspace.project;
    let db = i.workspace.index.snapshot(&i.budget)?;
    let model = ProjectModel::discover(project, &i.budget)?;
    let owner = |path: &str| model.module_for(Path::new(path)).map(|m| m.name.clone());
    let method = args["httpMethod"].as_str();
    let path = args["path"].as_str();
    let depth = number(args, "depth", if path.is_some() { 6 } else { 0 })?;
    ensure!(depth <= 12, "depth must be in 0..=12");
    let mut report = gateway::trace(
        project,
        &db,
        &owner,
        Request {
            path,
            method,
            host: args["host"].as_str(),
            route_id: args["routeId"].as_str(),
            module: args["gatewayModule"].as_str(),
            profile: args["profile"].as_str(),
            offset: number(args, "offset", 0)?,
            limit: number(args, "limit", 20)?,
        },
        &i.budget,
    )?;
    if path.is_none() {
        return Ok(report);
    }
    let spring = i.workspace.spring.resolve(&db, &i.budget)?;
    let items = report["items"].as_array_mut().unwrap();
    let mut pages = Vec::new();
    let mut selected = Vec::new();
    for (index, item) in items.iter_mut().enumerate() {
        i.budget.check()?;
        let (Some(target), Some(path)) =
            (item["targetModule"].as_str(), item["handlerPath"].as_str())
        else {
            continue;
        };
        let (handlers, skipped) =
            spring.matching_routes_in(method, Some(path), &i.budget, |r| {
                owner(db.path(r.handler.file)).as_deref() == Some(target)
            })?;
        if handlers.is_empty() {
            item["resolution"] = json!("handlerNotFound");
            continue;
        }
        item["lessSpecificMatches"] = json!(skipped);
        pages.push((index, handlers.len()));
        selected.extend(handlers);
        ensure!(
            selected.len() <= 100,
            "Too many Gateway handlers. Specify a routeId or reduce limit"
        );
    }
    if pages.is_empty() {
        return Ok(report);
    }
    let n = selected.len();
    let mut render = http::render(&i, &db, &spring, selected, depth)?;
    let handlers = render["items"].as_array_mut().unwrap();
    ensure!(
        n == handlers.len(),
        "Gateway handler output exceeds limits. Reduce depth or limit"
    );
    let mut all = handlers.drain(..);
    for (idx, count) in pages {
        items[idx]["handlers"] = Value::Array(all.by_ref().take(count).collect());
    }
    drop(all);
    if let Some(warnings) = render["warnings"].as_array_mut() {
        report["warnings"].as_array_mut().unwrap().append(warnings);
    }
    if render["unsupportedAdvice"].is_array() {
        report["unsupportedAdvice"] = render["unsupportedAdvice"].take();
    }
    ensure!(
        serde_json::to_vec(&report)?.len() <= 4 << 20,
        "Gateway results exceed 4 MiB. Reduce depth or limit"
    );
    Ok(report)
}
