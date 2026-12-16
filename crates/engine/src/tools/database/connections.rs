use super::{Invocation, Registry, connection, db_tool};
use crate::schema::{boolean, string};
use anyhow::Result;
use rivo_database::Dbms;
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(db_tool("list_database_connections","Return configured project data sources with effective read-only flags and redacted URLs."),
      |i|i.workspace.database.catalog.list(i.database_write));
    let create=db_tool("create_database_connection","Configure a PostgreSQL, MySQL, Oracle, MongoDB or Redis connection. Supply an explicit host and port. Prefer external credentials.")
        .req("name",string(),"Unique data source name.");
    let edit = connection(db_tool(
        "edit_database_connection",
        "Change an existing connection's driver and URL, preserving its id and name.",
    ));
    for spec in [create, edit] {
        r.asynchronous(
            spec.req("dbms", string(), "Database driver name.")
                .req(
                    "url",
                    string(),
                    "JDBC URL, MongoDB or Redis connection URI. Inline passwords are transient.",
                )
                .req(
                    "needToCheckDs",
                    boolean(),
                    "Test after saving the connection.",
                ),
            configure,
        );
    }
    r.asynchronous(
        db_tool(
            "test_database_connection",
            "Authenticate and verify the selected database server.",
        )
        .req("id", string(), "Existing data source id."),
        |i| async move {
            i.workspace
                .database
                .diagnose(crate::string(&i.args, "id")?, true, &i.budget)
                .await
        },
    );
}

async fn configure(i: Invocation) -> Result<Value> {
    let w = i.workspace.clone();
    let check = i.args["needToCheckDs"] == true;
    let id = tokio::task::spawn_blocking(move || {
        let a = &i.args;
        w.database.catalog.configure(
            a["name"].as_str(),
            a["connectionId"].as_str(),
            Dbms::parse(crate::string(a, "dbms")?)?,
            crate::string(a, "url")?,
        )
    })
    .await??;
    i.workspace.database.diagnose(&id, check, &i.budget).await
}
