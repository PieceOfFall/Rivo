use super::{Registry, db_tool};
use crate::schema::{boolean, choices, string, strings};
use serde_json::{Value, json};

fn target() -> Value {
    json!({"type":"object","required":["connectionId","databaseName","schemaName","tableName"],
        "properties":{"connectionId":string(),"databaseName":string(),"schemaName":string(),"tableName":string()}})
}

fn mappings() -> Value {
    let nullable = json!({"type":["string","null"]});
    let mismatch = json!({"type":["object","null"],"required":["kind","level"],"properties":{
        "kind":choices(&["TYPE_NOT_CONVERTIBLE","UNMAPPED_TARGET_COLUMN","MAPPED_TO_NONEXISTENT_TARGET"]),
        "level":choices(&["BLOCKER","WARNING"]),"sourceType":nullable,"targetType":nullable,"targetColumn":nullable
    }});
    json!({"type":"array","items":{"type":"object","required":[],"properties":{
        "sourceColumn":nullable,"targetColumn":nullable,"inferredTargetType":nullable,"mismatch":mismatch
    }}})
}

fn options() -> Value {
    json!({"type":"object","required":["insertInconvertibleAsNull","disableConstraintsAndLockTable"],
        "properties":{"insertInconvertibleAsNull":boolean(),"disableConstraintsAndLockTable":boolean()}})
}

pub(super) fn register(r: &mut Registry) {
    r.asynchronous(
        db_tool("import_data","Import an inspected file or re-run a read-only query into an introspected SQL table. Requires explicit database write access. Successful rows are committed even when other rows fail. Check rowsFailed before retrying.")
            .req("resultSetId",string(),"Source id from a file inspection or query.")
            .req("target",target(),"An existing table in a previously introspected namespace.")
            .req("columnMappings",mappings(),"Pair every included source column with a destination column.")
            .opt("excludedSourceColumns",strings(),"Explicitly omitted source columns.")
            .opt("options",options(),"Both flags default to false. Disabling constraints is unavailable."),
        |i| async move {
            i.workspace.database.import(serde_json::from_value(i.args)?,i.database_write,&i.budget).await
        }
    );
}
