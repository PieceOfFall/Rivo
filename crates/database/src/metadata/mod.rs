mod cache;
use crate::{Connection, Database, Dbms, Query};
use anyhow::{Context, Result, bail, ensure};
pub(crate) use cache::Metadata;
use rivo_core::Budget;
use rivo_db_core::{Namespace, Request, Schema, identifier};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub connection_id: String,
    #[serde(default)]
    pub database_name: String,
    #[serde(default)]
    pub schema_name: String,
}

pub enum Inspect {
    List,
    Load,
    Objects(Option<String>),
    Definition(String, String),
    Preview(String, usize),
}

impl Scope {
    pub(crate) fn namespace(&self) -> Namespace {
        Namespace::new(&self.database_name, &self.schema_name)
    }
    pub(crate) fn query(&self, text: String) -> Query {
        Query {
            connection_id: self.connection_id.clone(),
            database_name: self.database_name.clone(),
            schema_name: self.schema_name.clone(),
            query_text: text,
        }
    }
}

fn info(ns: &Namespace, ready: bool) -> Value {
    json!({"databaseName":ns.database_name,"schemaName":ns.schema_name,"isIntrospected":ready})
}

async fn namespaces(req: &Request) -> Result<Vec<Namespace>> {
    match req.endpoint.kind {
        Dbms::Redis | Dbms::Mongo => rivo_db_nosql::catalog::namespaces(req).await,
        _ => rivo_db_sql::catalog::namespaces(req).await,
    }
}

pub(crate) async fn introspect(req: &Request) -> Result<Schema> {
    match req.endpoint.kind {
        Dbms::Redis | Dbms::Mongo => rivo_db_nosql::catalog::introspect(req).await,
        _ => rivo_db_sql::catalog::introspect(req).await,
    }
}

impl Database {
    pub fn kinds(&self, id: &str) -> Result<Value> {
        let conn = self.catalog.resolve(id, false)?;
        let kinds: &[&str] = match conn.endpoint.kind {
            Dbms::Postgres => &[
                "table",
                "view",
                "materialized-view",
                "foreign-table",
                "sequence",
                "index",
                "routine",
                "trigger",
            ],
            Dbms::MySql => &["table", "view", "index", "routine", "trigger"],
            Dbms::Oracle => &[
                "table",
                "view",
                "materialized-view",
                "index",
                "sequence",
                "routine",
                "package",
                "trigger",
            ],
            Dbms::Mongo => &["collection", "view"],
            Dbms::Redis => &["key"],
        };
        Ok(
            json!({"objectKinds":kinds.iter().map(|code|json!({"code":code,"name":code.replace('-'," ")})).collect::<Vec<_>>()}),
        )
    }

    pub async fn inspect(&self, scope: Scope, op: Inspect, budget: &Budget) -> Result<Value> {
        if let Inspect::Preview(_, n) = &op {
            ensure!((1..=1000).contains(n), "maxRowCount must be in 1..=1000");
        }
        let conn = self.catalog.resolve(&scope.connection_id, false)?;
        let result = tokio::select! {
            r=self.inspect_inner(&conn,&scope,op,budget)=>r,
            _=budget.cancel.cancelled()=>bail!("Request cancelled"),
            _=tokio::time::sleep(budget.remaining())=>bail!("Metadata request timed out"),
        };
        result.map_err(|e| anyhow::anyhow!("{}", conn.login.redact(&format!("{e:#}"))))
    }

    async fn inspect_inner(
        &self,
        conn: &Connection,
        scope: &Scope,
        op: Inspect,
        budget: &Budget,
    ) -> Result<Value> {
        let permit = self.permits.acquire().await?;
        let ns = scope.namespace();
        let nosql = matches!(conn.endpoint.kind, Dbms::Redis | Dbms::Mongo);
        let data = self.metadata.get(conn, &ns);
        if data.is_none() || matches!(op, Inspect::List | Inspect::Load) {
            let list = Request {
                endpoint: conn.endpoint.clone(),
                login: conn.login.clone(),
                schema: String::new(),
                text: String::new(),
                read_only: true,
                budget: budget.clone(),
            };
            let available = namespaces(&list).await?;
            if matches!(op, Inspect::List) {
                return Ok(
                    json!({"schemas":available.iter().map(|ns|info(ns,self.metadata.get(conn,ns).is_some())).collect::<Vec<_>>()}),
                );
            }
            ensure!(
                available.contains(&ns),
                "Schema {}.{} is not found",
                ns.database_name,
                ns.schema_name
            );
        }
        let req = scope
            .query("metadata".into())
            .request(conn, budget.clone())?;
        match op {
            Inspect::List => unreachable!(),
            Inspect::Load => {
                // Explicit introspection refreshes external DDL, even when a
                // previous snapshot is still usable by other readers.
                let schema = introspect(&req).await?;
                budget.check()?;
                self.metadata.save(conn, ns.clone(), schema);
                Ok(info(&ns, true))
            }
            Inspect::Objects(filter) => {
                let objects = data
                    .iter()
                    .flat_map(|d| &d.objects)
                    .filter(|obj| filter.as_ref().is_none_or(|kind| kind == &obj.kind))
                    .map(|obj| json!({"kind":obj.kind,"name":obj.name}))
                    .collect::<Vec<_>>();
                Ok(json!({"schemaInfo":info(&ns,data.is_some()),"schemaObjects":objects}))
            }
            Inspect::Definition(kind, name) => {
                let mut definitions = Vec::new();
                let mut bytes = 0;
                if let Some(data) = &data {
                    for obj in data
                        .objects
                        .iter()
                        .filter(|o| o.name == name && o.kind == kind)
                    {
                        let text = if nosql {
                            rivo_db_nosql::catalog::describe(&req, obj).await?
                        } else {
                            obj.definition()
                        };
                        bytes += text.len();
                        ensure!(bytes <= 2 * 1024 * 1024, "Object description too large");
                        definitions.push(text);
                    }
                }
                Ok(json!({"schemaInfo":info(&ns,data.is_some()),"definitions":definitions}))
            }
            Inspect::Preview(name, max) => {
                let data = data.context("Schema must be introspected before preview")?;
                let obj = data
                    .objects
                    .iter()
                    .find(|obj| obj.name == name && obj.tabular())
                    .context("No such table in the selected schema")?;
                let text = if nosql {
                    rivo_db_nosql::catalog::preview(&req, &obj.name).await?
                } else {
                    let kind = conn.endpoint.kind;
                    let quote = if kind == Dbms::MySql { '\u{60}' } else { '"' };
                    let table = identifier(&obj.name, quote)?;
                    let schema = identifier(&ns.schema_name, quote)?;
                    let limit = if kind == Dbms::Oracle {
                        "FETCH FIRST 10000 ROWS ONLY"
                    } else {
                        "LIMIT 10000"
                    };
                    format!("SELECT * FROM {schema}.{table} {limit}")
                };
                drop(permit);
                self.run(scope.query(text), false, max, budget).await
            }
        }
    }
}
