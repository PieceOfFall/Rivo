use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
    string as param,
};
use anyhow::Result;
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("inspect_generated_members","List Lombok field accessors, withers and builder setters with source coordinates. Static projections only, no processors run.")
        .req("symbolFqn",string(),"Java class or field, preferably fully qualified.")
        .opt("offset",int(),"Zero-based member offset.")
        .opt("limit",int(),"Page size in 1..500. Default 100.")
        .opt("timeout",int(),"Time limit in milliseconds.").enhanced(),query);
}

fn query(i: Invocation) -> Result<Value> {
    let db = i.workspace.index.snapshot(&i.budget)?;
    let target = db.lookup(param(&i.args, "symbolFqn")?)?;
    db.generated_members(
        target,
        number(&i.args, "offset", 0)?,
        number(&i.args, "limit", 100)?,
        &i.budget,
    )
}
