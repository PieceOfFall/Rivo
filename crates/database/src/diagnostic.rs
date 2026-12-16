use crate::{Connection, Database, Dbms};
use anyhow::{Context, Result, bail};
use rivo_core::Budget;
use serde_json::{Value, json};
use std::time::Duration;

async fn probe(c: &Connection) -> Result<String> {
    match c.endpoint.kind {
        Dbms::Redis | Dbms::Mongo => rivo_db_nosql::version(&c.endpoint, &c.login).await,
        _ => rivo_db_sql::version(&c.endpoint, &c.login).await,
    }
}

impl Database {
    pub async fn diagnose(&self, id: &str, check: bool, budget: &Budget) -> Result<Value> {
        let info = format!("ConnectionId: {id}");
        if !check {
            return Ok(
                json!({"hasProblems":"UNSURE","connectionInfo":info,"summary":"Connection test was skipped (needToCheckDs=false). Run `test_database_connection` if you want to verify this connection."}),
            );
        }
        let c = self.catalog.resolve(id, false)?;
        let duration = budget.remaining().min(Duration::from_secs(12));
        let version = tokio::select! {
            _=budget.cancel.cancelled()=>bail!("Request cancelled"),
            result=tokio::time::timeout(duration, probe(&c))=>result.context("Connection timed out").and_then(|v|v),
        };
        budget.check()?;
        match version {
            Ok(v) => Ok(
                json!({"hasProblems":"NO","connectionInfo":info,"summary":format!("Connected to {} {} ({})",c.endpoint.kind.name(),v,c.name)}),
            ),
            Err(err) => {
                let msg = c
                    .login
                    .redact(&format!("{err:#}"))
                    .chars()
                    .take(1000)
                    .collect::<String>();
                Ok(json!({"hasProblems":"YES","connectionInfo":info,"summary":msg}))
            }
        }
    }
}
