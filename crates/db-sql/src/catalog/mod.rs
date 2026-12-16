//! Driver-specific metadata queries return the same ordered columns. All SQL
//! comes from fixed literals. The namespace is set by the connection adapter.
mod mysql;
mod oracle;
mod postgres;

use crate::{Dbms, Request, Table};
use anyhow::{Context, Result, bail};
use rivo_db_core::{Field, Namespace, Object, Row, Schema};
use std::collections::HashMap;

struct Statements {
    schemas: &'static str,
    objects: &'static str,
    columns: &'static str,
    constraints: &'static str,
    indexes: &'static str,
}

fn statements(db: Dbms) -> Result<&'static Statements> {
    Ok(match db {
        Dbms::Postgres => &postgres::SQL,
        Dbms::MySql => &mysql::SQL,
        Dbms::Oracle => &oracle::SQL,
        _ => bail!("Expected a relational database"),
    })
}

async fn query(req: &Request, sql: &'static str) -> Result<Table> {
    let mut req = req.clone();
    req.text = sql.to_owned();
    req.read_only = true;
    req.validate()?;
    match req.endpoint.kind {
        Dbms::Postgres => super::postgres::execute(&req, true).await,
        Dbms::MySql => super::mysql::execute(&req, true).await,
        Dbms::Oracle => super::oracle::execute(req, true).await,
        _ => bail!("Unsupported database"),
    }
}

#[derive(Debug)]
struct MissingField(usize);

impl std::fmt::Display for MissingField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Missing required metadata field {}", self.0)
    }
}
impl std::error::Error for MissingField {}

fn text(row: &Row, i: usize) -> Result<&str> {
    row.get(i)
        .and_then(|cell| cell.as_deref())
        .context(MissingField(i + 1))
}

pub async fn namespaces(req: &Request) -> Result<Vec<Namespace>> {
    let data = query(req, statements(req.endpoint.kind)?.schemas).await?;
    data.rows
        .iter()
        .map(|row| {
            Ok(Namespace::new(
                row[0].as_deref().unwrap_or_default(),
                text(row, 1)?,
            ))
        })
        .collect()
}

pub async fn introspect(req: &Request) -> Result<Schema> {
    let sql = statements(req.endpoint.kind)?;
    if req.endpoint.kind == Dbms::Postgres {
        return postgres::discover(req).await;
    }
    assemble(sql, |text| query(req, text)).await
}

async fn assemble<F: Future<Output = Result<Table>>>(
    sql: &Statements,
    mut fetch: impl FnMut(&'static str) -> F,
) -> Result<Schema> {
    let mut objects = Vec::new();
    let mut tables = HashMap::new();
    for row in fetch(sql.objects).await?.rows {
        let mut obj = Object::named(text(&row, 1)?, text(&row, 0)?);
        obj.notes = row.get(2).and_then(Clone::clone).unwrap_or_default();
        if obj.tabular() {
            tables.insert(obj.name.clone(), objects.len());
        }
        objects.push(obj);
    }
    let cols = fetch(sql.columns).await?;
    for row in cols.rows {
        if let Some(&i) = tables.get(text(&row, 0)?) {
            objects[i].fields.push(Field {
                name: text(&row, 1)?.to_owned(),
                sql_type: text(&row, 2)?.replace("character varying", "varchar"),
                nullable: text(&row, 3)? == "YES",
                default: row.get(4).and_then(Clone::clone),
                generated: text(&row, 5)? == "YES",
            });
        }
    }
    for row in fetch(sql.constraints).await?.rows {
        if let Some(&i) = tables.get(text(&row, 0)?) {
            objects[i].constraints.push(text(&row, 1)?.to_owned());
        }
    }
    for row in fetch(sql.indexes).await?.rows {
        if let Some(&i) = tables.get(text(&row, 0)?) {
            objects[i].indexes.push(text(&row, 1)?.to_owned());
        }
    }
    Schema::new(objects)
}
