use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
};
use anyhow::Result;
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("trace_mapstruct","Trace explicit and implicit MapStruct source and target properties back to Java fields, methods and parameters. No code generation or expression evaluation.")
        .opt("symbolFqn",string(),"A mapper, mapping method or mapped property declaration.")
        .opt("offset",int(),"Skip matching mappings.")
        .opt("limit",int(),"Page size from 1 to 200, default 50.")
        .opt("timeout",int(),"Time limit in milliseconds.").enhanced(),query);
}
fn query(i: Invocation) -> Result<Value> {
    let db = i.workspace.index.snapshot(&i.budget)?;
    let model = i.workspace.mapstruct.resolve(&db, &i.budget)?;
    let target = i.args["symbolFqn"]
        .as_str()
        .map(|s| db.lookup(s))
        .transpose()?;
    model.query(
        &db,
        target,
        number(&i.args, "offset", 0)?,
        number(&i.args, "limit", 50)?,
        &i.budget,
    )
}
