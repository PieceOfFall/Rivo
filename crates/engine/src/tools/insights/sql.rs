use super::{Invocation, Registry};
use crate::{
    number,
    schema::{boolean, int, string, tool},
};
use anyhow::Result;
use rivo_insights::sql::{self, Query};
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("trace_sql","Trace source calls to mapped SQL or find statements by physical table. No database access.")
        .opt("symbolFqn",string(),"Start at a method or type. Pass a signature for overloads.")
        .opt("table",string(),"Exact unqualified or schema-qualified table, compared case-insensitively.")
        .opt("includeEndpoints",boolean(),"Trace each matched mapper method back to HTTP handlers.")
        .opt("depth",int(),"Call depth from the symbol. Default 6, maximum 12.")
        .opt("limit",int(),"Maximum returned statements. Default 20, maximum 100.")
        .opt("offset",int(),"Skip matching statements.")
        .opt("maxSqlChars",int(),"Character budget per displayed statement. Default 4000, maximum 64000.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),trace);
}
fn trace(i: Invocation) -> Result<Value> {
    let a = &i.args;
    let query = Query {
        symbol: a["symbolFqn"].as_str(),
        table: a["table"].as_str(),
        depth: number(a, "depth", 6)?,
        limit: number(a, "limit", 20)?,
        offset: number(a, "offset", 0)?,
        chars: number(a, "maxSqlChars", 4000)?,
        include_endpoints: a["includeEndpoints"] == true,
    };
    let db = i.workspace.index.snapshot(&i.budget)?;
    let spring = i.workspace.spring.resolve(&db, &i.budget)?;
    sql::trace(&i.workspace.project, &db, &spring, query, &i.budget)
}
