use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

pub(super) fn register(r: &mut Registry) {
    r.blocking(
        tool("find_spring_beans","Find source-level Spring beans and injection candidates. Includes factories, component stereotypes, repositories and scanned MyBatis mappers. Profile and conditional activation are not evaluated.")
            .opt("name",string(),"Exact bean name or alias.")
            .opt("type",string(),"Declared type or assignable source interface, preferably qualified.")
            .opt("offset",int(),"Zero-based offset.")
            .opt("limit",int(),"Page size from 1 to 200, default 50.")
            .opt("timeout",int(),"Time limit in milliseconds.")
            .enhanced(),
        beans
    );
}

fn beans(i: Invocation) -> Result<Value> {
    let limit = number(&i.args, "limit", 50)?;
    let offset = number(&i.args, "offset", 0)?;
    ensure!((1..=200).contains(&limit), "limit must be in 1..=200");
    let db = i.workspace.index.snapshot(&i.budget)?;
    let spring = i.workspace.spring.resolve(&db, &i.budget)?;
    let name = i.args["name"].as_str();
    let ty = i.args["type"].as_str();
    let mut total = 0;
    let mut beans = vec![];
    for bean in &spring.beans {
        if name.is_some_and(|n| !bean.named(n)) || ty.is_some_and(|t| !bean.has_type(t)) {
            continue;
        }
        if total >= offset && beans.len() < limit {
            beans.push(bean);
        }
        total += 1;
    }
    let mut out =
        json!({"beans":beans,"total":total,"resolution":"source","conditionsEvaluated":false});
    if offset.saturating_add(limit) < total {
        out["nextOffset"] = json!(offset + limit);
    }
    Ok(out)
}
