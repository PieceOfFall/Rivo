use super::{Registry, connection, db_tool};
use crate::{
    number,
    schema::{Tool, int, string},
};

pub(super) fn namespace(tool: Tool) -> Tool {
    connection(tool)
        .req(
            "databaseName",
            string(),
            "Catalog or database. Pass an empty string to use the connection default.",
        )
        .req(
            "schemaName",
            string(),
            "Schema or empty string for the default namespace.",
        )
}

pub(super) fn register(r: &mut Registry) {
    r.asynchronous(
        db_tool("execute_cross_db_query","Join read-only queries from multiple connections with DuckDB. Use dg_cross('name', 'query', search_path := 'database.schema') in FROM or JOIN. The third argument is optional.")
            .req("queryText",string(),"A single DuckDB query using connection names and literal inner queries."),
        |i|async move {
            Ok(i.workspace.database.cross_query(crate::string(&i.args,"queryText")?.to_owned(), &i.budget).await)
        }
    );
    r.asynchronous(namespace(db_tool("execute_sql_query","Execute one SQL statement, Redis command or MongoDB JSON command. Returns CSV with a project-local result id."))
        .req("queryText",string(),"SQL, a Redis argument vector or command line, or a MongoDB command document."),
        |i|async move {
            i.workspace.database.execute(serde_json::from_value(i.args)?,i.database_write,&i.budget).await
        });
    r.blocking(
        db_tool(
            "fetch_query_result",
            "Read a cached page without rerunning the query.",
        )
        .req("resultSetId", string(), "Result id from a previous query.")
        .req("offset", int(), "Zero-based row offset.")
        .opt("pageSize", int(), "Number of rows to return, up to 10000."),
        |i| {
            let page = if i.args["pageSize"].is_null() {
                None
            } else if i.enhanced {
                Some(number(&i.args, "pageSize", 0)?)
            } else {
                let size = i.args["pageSize"].as_i64().unwrap_or(0);
                anyhow::ensure!(
                    (1..=1000).contains(&size),
                    "pageSize must be in range 1..1000"
                );
                Some(size as usize)
            };
            Ok(i.workspace.database.fetch(
                crate::string(&i.args, "resultSetId")?,
                i.args["offset"]
                    .as_i64()
                    .ok_or_else(|| anyhow::anyhow!("Expected an integer offset"))?,
                page,
            ))
        },
    );
    r.blocking(
        connection(db_tool(
            "list_recent_sql_queries",
            "Show active and recent queries for one connection.",
        )),
        |i| {
            i.workspace
                .database
                .recent(crate::string(&i.args, "connectionId")?)
        },
    );
    r.blocking(
        db_tool(
            "cancel_sql_query",
            "Request cancellation of a running query in this project.",
        )
        .req(
            "sessionId",
            int(),
            "Session number from list_recent_sql_queries.",
        ),
        |i| {
            i.workspace
                .database
                .cancel(number(&i.args, "sessionId", 0)? as u64)
        },
    );
}
