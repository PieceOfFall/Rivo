use super::{Invocation, Registry, connection, db_tool, queries::namespace};
use crate::{
    number,
    schema::{int, string},
};
use anyhow::Result;
use rivo_database::Inspect;
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(
        connection(db_tool(
            "list_schema_object_kinds",
            "List supported object kinds, including each machine-readable kind code.",
        )),
        |i| {
            i.workspace
                .database
                .kinds(crate::string(&i.args, "connectionId")?)
        },
    );
    r.asynchronous(
        connection(db_tool(
            "list_database_schemas",
            "Discover visible namespaces and their local introspection status.",
        )),
        inspect,
    );
    r.asynchronous(
        namespace(db_tool(
            "introspect_schema",
            "Load or refresh this project's bounded schema cache, including external changes.",
        )),
        inspect,
    );
    r.asynchronous(
        namespace(db_tool(
            "list_schema_objects",
            "List the objects of an introspected schema.",
        ))
        .opt("kind", string(), "Restrict to one kind code."),
        inspect,
    );
    r.asynchronous(
        namespace(db_tool(
            "get_database_object_description",
            "Describe columns, types, constraints and indexes for an introspected object.",
        ))
        .req(
            "kind",
            string(),
            "Kind code returned by list_schema_object_kinds.",
        )
        .req(
            "objectName",
            string(),
            "Object name as returned by list_schema_objects.",
        ),
        inspect,
    );
    r.asynchronous(
        namespace(db_tool(
            "preview_table_data",
            "Read a page of a table, view, collection or key after introspection.",
        ))
        .req("tableName", string(), "Unqualified object name.")
        .opt("maxRowCount", int(), "First page size, 1 through 1000."),
        inspect,
    );
}

async fn inspect(i: Invocation) -> Result<Value> {
    let op = match i.name {
        "list_database_schemas" => Inspect::List,
        "introspect_schema" => Inspect::Load,
        "list_schema_objects" => Inspect::Objects(i.args["kind"].as_str().map(str::to_owned)),
        "get_database_object_description" => Inspect::Definition(
            crate::string(&i.args, "kind")?.into(),
            crate::string(&i.args, "objectName")?.into(),
        ),
        "preview_table_data" => Inspect::Preview(
            crate::string(&i.args, "tableName")?.into(),
            number(&i.args, "maxRowCount", 500)?,
        ),
        _ => unreachable!(),
    };
    i.workspace
        .database
        .inspect(serde_json::from_value(i.args)?, op, &i.budget)
        .await
}
