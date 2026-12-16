use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
};
use anyhow::Result;
use rivo_framework::spring::advice::AdviceIndex;
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("trace_spring_advice","Match source-level AspectJ advice, Spring method policies and self-invocations. No dynamic pointcuts or proxy activation are assumed.")
        .opt("symbolFqn",string(),"Target type or overloaded method signature.")
        .opt("adviceFqn",string(),"Restrict to one advice method and find target candidates.")
        .opt("limit",int(),"Page size from 1 to 100, default 20.")
        .opt("offset",int(),"Skip matching methods.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),trace);
}
fn trace(i: Invocation) -> Result<Value> {
    let a = &i.args;
    let db = i.workspace.index.snapshot(&i.budget)?;
    AdviceIndex::collect(&db, &i.budget)?.query(
        &db,
        a["symbolFqn"].as_str(),
        a["adviceFqn"].as_str(),
        number(a, "limit", 20)?,
        number(a, "offset", 0)?,
        &i.budget,
    )
}
