use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
};
use anyhow::Result;
use rivo_framework::spring::config::{self, Query};
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("trace_spring_config","Locate Spring Boot configuration keys, profile-specific declarations and Java or Kotlin consumers. Returns source locations without setting values or runtime environment data.")
        .opt("key",string(),"Exact key using relaxed property spelling.")
        .opt("prefix",string(),"Property subtree to inspect.")
        .opt("symbolFqn",string(),"Only keys referenced by this source member or type.")
        .opt("profile",string(),"Comma-separated active profiles to compare against source declarations.")
        .opt("offset",int(),"Skip matching keys.")
        .opt("limit",int(),"Page size from 1 to 200, default 50.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),trace);
}
fn trace(i: Invocation) -> Result<Value> {
    let a = &i.args;
    let query = Query {
        key: a["key"].as_str(),
        prefix: a["prefix"].as_str(),
        symbol: a["symbolFqn"].as_str(),
        profile: a["profile"].as_str(),
        limit: number(a, "limit", 50)?,
        offset: number(a, "offset", 0)?,
    };
    let db = i.workspace.index.snapshot(&i.budget)?;
    config::trace(&i.workspace.project, &db, query, &i.budget)
}
