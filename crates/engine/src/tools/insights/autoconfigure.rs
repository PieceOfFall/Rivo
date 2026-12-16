use super::{Invocation, Registry};
use crate::{
    number,
    schema::{boolean, int, string, tool},
};
use anyhow::Result;
use rivo_framework::spring::autoconfigure::{self, Query};
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("trace_spring_autoconfiguration","Explain static Spring Boot registrations, exclusions, ordering and condition evidence. Does not start the application or resolve dependencies online.")
        .opt("application",string(),"Fully qualified Spring Boot entry point for source exclusions and imports.")
        .opt("className",string(),"Exact qualified or simple auto-configuration class name.")
        .opt("requiresClass",string(),"Filter candidates by a required class name.")
        .opt("property",string(),"Only registrations conditioned on this configuration key.")
        .opt("profile",string(),"Comma-separated active Spring profiles for static property checks.")
        .opt("includeLibraries",boolean(),"Scan known local dependency archives. Default true.")
        .opt("offset",int(),"Skip matching registrations.")
        .opt("limit",int(),"Page size from 1 through 200, default 50.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),trace);
}

fn trace(i: Invocation) -> Result<Value> {
    let a = &i.args;
    let ws = &i.workspace;
    let budget = &i.budget;
    let query = Query {
        application: a["application"].as_str(),
        class_name: a["className"].as_str(),
        requires_class: a["requiresClass"].as_str(),
        property: a["property"].as_str(),
        profile: a["profile"].as_str(),
        limit: number(a, "limit", 50)?,
        offset: number(a, "offset", 0)?,
    };
    let db = ws.index.snapshot(budget)?;
    let mut registry = autoconfigure::Registry::default();
    let libraries = a["includeLibraries"]
        .as_bool()
        .unwrap_or(true)
        .then(|| {
            ws.libraries
                .metadata(&ws.project, autoconfigure::NAMES, budget)
        })
        .transpose()?;
    if let Some(libs) = &libraries {
        if libs.incomplete {
            registry.warn("Some dependency metadata could not be inspected");
        }
        for resource in &libs.entries {
            registry.add_resource(&resource.name, &resource.path, &resource.bytes, budget)?;
        }
    }
    let spring = ws.spring.resolve(&db, budget)?;
    registry.trace(
        &ws.project,
        &db,
        &spring,
        query,
        &|scope, name| {
            libraries
                .as_ref()
                .and_then(|libs| libs.class_name(scope, name))
        },
        budget,
    )
}
