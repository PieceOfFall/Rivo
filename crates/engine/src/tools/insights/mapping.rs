use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
};
use anyhow::Result;
use rivo_framework::persistence::mapping::{Filter, Mappings};
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("find_persistence_mappings","Find declared JPA and MyBatis-Plus tables, columns, joins and repository interfaces. Null column and table names depend on a naming strategy.")
        .opt("entity",string(),"Class name, qualified name or JPQL entity name.")
        .opt("table",string(),"Declared table name, optionally qualified by schema.")
        .opt("column",string(),"Declared column or join column name.")
        .opt("offset",int(),"Skip matching entities.")
        .opt("limit",int(),"Page size from 1 to 100. Default 20.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),query);
}
fn query(i: Invocation) -> Result<Value> {
    let a = &i.args;
    let filter = Filter {
        entity: a["entity"].as_str(),
        table: a["table"].as_str(),
        column: a["column"].as_str(),
        offset: number(a, "offset", 0)?,
        limit: number(a, "limit", 20)?,
    };
    let db = i.workspace.index.snapshot(&i.budget)?;
    Mappings::collect(&db, &i.budget)?.query(&db, filter, &i.budget)
}
