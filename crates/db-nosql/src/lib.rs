//! Native document and key-value sessions for Rivo.
pub mod catalog;
mod document;
mod keyspace;

use anyhow::{Result, bail};
use rivo_db_core::{Dbms, Endpoint, Login};

pub async fn version(endpoint: &Endpoint, login: &Login) -> Result<String> {
    match endpoint.kind {
        Dbms::Redis => keyspace::version(endpoint, login).await,
        Dbms::Mongo => document::version(endpoint, login).await,
        _ => bail!("Expected a Redis or MongoDB endpoint"),
    }
}

use rivo_db_core::{Request, Table};

pub async fn execute(req: &Request) -> Result<Table> {
    req.validate()?;
    let query = async {
        match req.endpoint.kind {
            Dbms::Redis => keyspace::execute(req).await,
            Dbms::Mongo => document::execute(req).await,
            _ => bail!("Expected a Redis or MongoDB endpoint"),
        }
    };
    tokio::select! {
        r=query=>r,
        _=req.budget.cancel.cancelled()=>bail!("Query cancelled"),
        _=tokio::time::sleep(req.budget.remaining())=>bail!("Query timed out"),
    }
}
