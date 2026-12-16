use crate::{
    Connection, Database, Dbms, Query, queries,
    results::{self, DEFAULT_PAGE, Origin},
};
use anyhow::{Result, bail, ensure};
use rivo_core::Budget;
use rivo_db_core::Request;
use rivo_db_sql::cross::Source;
use serde_json::Value;

fn request(c: &Connection, s: Source, budget: &Budget) -> Result<Request> {
    let (database, schema) = match s.path.as_deref() {
        Some(path) => match path.split_once('.') {
            Some((database, schema)) => {
                ensure!(!schema.contains('.'), "Invalid database.schema path");
                (database, schema)
            }
            None if matches!(c.endpoint.kind, Dbms::Redis | Dbms::Mongo) => (path, ""),
            None => ("", path),
        },
        None => ("", ""),
    };
    ensure!(c.read_only, "Cross-database inputs must be read-only");
    Query {
        connection_id: c.id.clone(),
        database_name: database.into(),
        schema_name: schema.into(),
        query_text: s.text,
    }
    .request(c, budget.clone())
}

impl Database {
    pub async fn cross_query(&self, text: String, budget: &Budget) -> Value {
        match self.join_sources(text, budget).await {
            Ok(page) => page,
            Err(e) => results::failure("", &e.to_string().chars().take(4096).collect::<String>()),
        }
    }

    async fn join_sources(&self, text: String, budget: &Budget) -> Result<Value> {
        let _permit = tokio::select! {
            permit=self.permits.acquire()=>permit?,
            _=budget.cancel.cancelled()=>bail!("Query cancelled"),
            _=tokio::time::sleep(budget.remaining())=>bail!("Query timed out"),
        };
        let (text, plan) = tokio::task::spawn_blocking(move || {
            rivo_db_sql::cross::plan(&text).map(|plan| (text, plan))
        })
        .await??;
        let requests = plan
            .sources
            .into_iter()
            .map(|s| {
                let c = self.catalog.read_by_name(&s.connection)?;
                request(&c, s, budget)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut total = 0;
        let mut tables = Vec::new();
        for req in requests {
            budget.check()?;
            let login = req.login.clone();
            let table = queries::driver(req)
                .await
                .map_err(|e| anyhow::anyhow!("{}", login.redact(&format!("{e:#}"))))?;
            ensure!(table.read_only, "Source was not read-only");
            total += table.bytes();
            ensure!(
                total <= 32 * 1024 * 1024,
                "Cross-query inputs exceed 32 MiB"
            );
            tables.push(table);
        }
        let table = rivo_data::duckdb::join(tables, &plan.outer, budget).await?;
        let set = self
            .results
            .store(table, Origin::Cross { text }, DEFAULT_PAGE)?;
        set.page(0, None)
    }
}
