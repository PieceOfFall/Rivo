use anyhow::Result;
use mysql_async::{Conn, OptsBuilder, SslOpts};
use rivo_db_core::{Endpoint, Login};

pub(super) async fn connect(e: &Endpoint, l: &Login) -> Result<Conn> {
    let opts = OptsBuilder::default()
        .ip_or_hostname(&e.host)
        .tcp_port(e.port)
        .prefer_socket(false)
        .user((!l.user().is_empty()).then(|| l.user()))
        .pass((!l.password().is_empty()).then(|| l.password()))
        .db_name((!e.database.is_empty()).then_some(&e.database))
        .ssl_opts(e.tls.then(SslOpts::default));
    Ok(Conn::new(opts).await?)
}

pub(super) async fn version(e: &Endpoint, l: &Login) -> Result<String> {
    let db = connect(e, l).await?;
    let (major, minor, patch) = db.server_version();
    db.disconnect().await?;
    Ok(format!("{major}.{minor}.{patch}"))
}

use mysql_async::{Value, prelude::Queryable};
use rivo_db_core::{Column, Request, Table, identifier};
use std::time::Duration;

pub(super) async fn execute(req: &Request, read: bool) -> Result<Table> {
    cancellable(req, async |db| query(db, req, read).await).await
}

/// A short-lived connection with a separate cancellation channel. Hold the
/// connection alive until KILL QUERY has been sent for its own server ID.
pub(super) async fn cancellable<T>(
    req: &Request,
    operation: impl AsyncFnOnce(&mut Conn) -> Result<T>,
) -> Result<T> {
    req.budget.check()?;
    let mut db = tokio::select! {
        _=req.budget.cancel.cancelled()=>anyhow::bail!("Query cancelled"),
        _=tokio::time::sleep(req.budget.remaining())=>anyhow::bail!("Query timed out"),
        res=connect(&req.endpoint,&req.login)=>res?,
    };
    let id = db.id();
    tokio::select! {
        result=operation(&mut db)=>return result,
        _=req.budget.cancel.cancelled()=>(),
        _=tokio::time::sleep(req.budget.remaining())=>(),
    }
    // MySQL allows an ordinary account to stop its own running statements.
    // Use the id returned by this connection. It never comes from an MCP argument.
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        let mut control = connect(&req.endpoint, &req.login).await?;
        control.query_drop(format!("KILL QUERY {id}")).await?;
        Ok::<_, anyhow::Error>(())
    })
    .await;
    if req.budget.cancel.is_cancelled() {
        anyhow::bail!("Query cancelled")
    }
    anyhow::bail!("Query timed out")
}

async fn query(db: &mut Conn, req: &Request, read: bool) -> Result<Table> {
    if !req.schema.is_empty() {
        db.query_drop(format!("USE {}", identifier(&req.schema, '`')?))
            .await?;
    }
    if read {
        let ms = req.budget.remaining().as_millis().clamp(1, 3_600_000);
        db.query_drop(format!("SET SESSION MAX_EXECUTION_TIME = {ms}"))
            .await?;
    }
    db.query_drop(if read {
        "START TRANSACTION READ ONLY"
    } else {
        "START TRANSACTION"
    })
    .await?;
    let mut result = db.query_iter(&req.text).await?;
    let cols = result
        .columns_ref()
        .iter()
        .map(|c| {
            Column::new(
                c.name_str().into_owned(),
                format!("{:?}", c.column_type()).trim_start_matches("MYSQL_TYPE_"),
            )
        })
        .collect();
    let mut table = Table::new(cols)?;
    if table.columns.is_empty() {
        table.affected = Some(result.affected_rows());
    }
    while let Some(row) = result.next().await? {
        req.budget.check()?;
        let cells = row
            .unwrap()
            .into_iter()
            .map(|value| match value {
                Value::NULL => None,
                Value::Bytes(bytes) => Some(Table::text(&bytes)),
                _ => Some(value.as_sql(true).trim_matches('\'').to_owned()),
            })
            .collect();
        table.push(cells)?;
    }
    result.drop_result().await?;
    req.budget.check()?;
    db.query_drop(if read { "ROLLBACK" } else { "COMMIT" })
        .await?;
    Ok(table)
}
