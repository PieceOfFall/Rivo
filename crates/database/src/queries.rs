use crate::{
    Connection, Database, Dbms,
    results::{self, DEFAULT_PAGE},
};
use anyhow::{Result, bail};
use rivo_core::Budget;
use rivo_db_core::{Request, Table};
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    pub connection_id: String,
    pub database_name: String,
    pub schema_name: String,
    pub query_text: String,
}

impl Query {
    pub(crate) fn request(&self, conn: &Connection, budget: Budget) -> Result<Request> {
        let mut req = Request {
            endpoint: conn.endpoint.clone(),
            login: conn.login.clone(),
            schema: self.schema_name.clone(),
            text: self.query_text.clone(),
            read_only: conn.read_only,
            budget,
        };
        req.validate()?;
        req.use_database(&self.database_name)?;
        Ok(req)
    }
}

pub(super) async fn driver(req: Request) -> Result<Table> {
    match req.endpoint.kind {
        Dbms::Mongo | Dbms::Redis => rivo_db_nosql::execute(&req).await,
        _ => rivo_db_sql::execute(req).await,
    }
}

impl Database {
    pub fn recent(&self, connection_id: &str) -> Result<Value> {
        self.catalog.resolve(connection_id, false)?;
        Ok(self.sessions.recent(connection_id))
    }
    pub fn cancel(&self, id: u64) -> Result<Value> {
        self.sessions.cancel(id)?;
        Ok("Query cancellation requested".into())
    }
    pub fn fetch(&self, id: &str, offset: i64, limit: Option<usize>) -> Value {
        self.results.fetch(id, offset, limit)
    }

    pub async fn execute(&self, query: Query, write: bool, budget: &Budget) -> Result<Value> {
        self.run(query, write, DEFAULT_PAGE, budget).await
    }

    pub(crate) async fn run(
        &self,
        query: Query,
        write: bool,
        page_size: usize,
        budget: &Budget,
    ) -> Result<Value> {
        let conn = self.catalog.resolve(&query.connection_id, write)?;
        let description = conn.login.redact(&query.query_text);
        let active = self.sessions.begin(conn.id.clone(), &description, budget)?;
        let result=async{
            let req=query.request(&conn,active.budget.clone())?;
            let permit=tokio::select! {
                permit=self.permits.clone().acquire_owned()=>permit?,
                _=active.budget.cancel.cancelled()=>bail!("Query cancelled"),
                _=tokio::time::sleep(active.budget.remaining())=>bail!("Query timed out"),
            };
            active.running();
            // If the caller disconnects, Active drops and cancels the worker.
            // The worker can still deliver a cancellation to the database.
            let table=tokio::spawn(async move {
                let _permit=permit;
                let guard=req.budget.clone();
                tokio::select!{
                    outcome=driver(req)=>outcome,
                    _=tokio::time::sleep(guard.remaining()+std::time::Duration::from_secs(3))=>bail!("Query timed out"),
                }
            }).await??;
            if !table.read_only {self.metadata.invalidate(&conn.id);}
            let source=if table.read_only{
                results::Origin::Query{query,revision:conn.revision.clone()}
            }else{
                results::Origin::Command
            };
            let set=self.results.store(table,source,page_size)?;
            set.page(0,None)
        }.await;
        match result {
            Ok(v) => {
                active.finish("SUCCESS");
                Ok(v)
            }
            Err(e) => {
                let cancelled = active.budget.cancel.is_cancelled();
                active.finish(if cancelled { "CANCELLED" } else { "ERROR" });
                let msg = if cancelled {
                    "Query cancelled".to_owned()
                } else {
                    conn.login
                        .redact(&format!("{e:#}"))
                        .chars()
                        .take(4096)
                        .collect()
                };
                Ok(results::failure("", &msg))
            }
        }
    }
}
