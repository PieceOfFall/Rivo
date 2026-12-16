//! Short-lived relational database sessions. The server does not keep a
//! connection pool or a helper JVM running for an idle project.
mod mysql;
mod oracle;
mod postgres;

use anyhow::{Result, bail};
use rivo_db_core::{Dbms, Endpoint, Login};

pub async fn version(endpoint: &Endpoint, login: &Login) -> Result<String> {
    match endpoint.kind {
        Dbms::Postgres => postgres::version(endpoint, login).await,
        Dbms::MySql => mysql::version(endpoint, login).await,
        Dbms::Oracle => oracle::version(endpoint, login).await,
        _ => bail!("Expected an SQL database"),
    }
}

mod policy;
use rivo_db_core::{Request, Table};

pub async fn execute(req: Request) -> Result<Table> {
    req.validate()?;
    let (req, read) = tokio::task::spawn_blocking(move || {
        let read = policy::is_read(req.endpoint.kind, &req.text, req.read_only)?;
        Ok::<_, anyhow::Error>((req, read))
    })
    .await??;
    req.budget.check()?;
    let mut result = match req.endpoint.kind {
        Dbms::Postgres => postgres::execute(&req, read).await?,
        Dbms::MySql => mysql::execute(&req, read).await?,
        Dbms::Oracle => oracle::execute(req, read).await?,
        _ => bail!("Expected an SQL database"),
    };
    result.read_only = read;
    Ok(result)
}
pub mod catalog;
pub mod cross;
pub mod import;
