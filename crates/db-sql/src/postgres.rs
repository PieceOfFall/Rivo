use anyhow::Result;
use rivo_db_core::{Endpoint, Login};
use std::time::Duration;
use tokio_postgres::{Client, Config, NoTls, config::SslMode};
use tokio_postgres_rustls::MakeRustlsConnect;

fn tls_connector() -> Result<MakeRustlsConnect> {
    let (tls, _) = MakeRustlsConnect::with_native_certs()
        .map_err(|_| anyhow::anyhow!("No trusted certificates in the native certificate store"))?;
    Ok(tls)
}

pub(super) async fn connect(e: &Endpoint, l: &Login) -> Result<Client> {
    let mut config = Config::new();
    config
        .host(&e.host)
        .port(e.port)
        .application_name("Rivo")
        .connect_timeout(Duration::from_secs(8));
    if !e.database.is_empty() {
        config.dbname(&e.database);
    }
    if !l.user().is_empty() {
        config.user(l.user());
    }
    if !l.password().is_empty() {
        config.password(l.password());
    }
    if e.tls {
        let (client, connection) = config
            .ssl_mode(SslMode::Require)
            .connect(tls_connector()?)
            .await?;
        tokio::spawn(connection);
        Ok(client)
    } else {
        let (client, connection) = config.ssl_mode(SslMode::Disable).connect(NoTls).await?;
        tokio::spawn(connection);
        Ok(client)
    }
}

pub(super) async fn version(e: &Endpoint, l: &Login) -> Result<String> {
    let db = connect(e, l).await?;
    Ok(db.query_one("SHOW server_version", &[]).await?.try_get(0)?)
}

use futures_util::TryStreamExt;
use rivo_core::Budget;
use rivo_db_core::{Column, Request, Table};
use tokio_postgres::{IsolationLevel, SimpleQueryMessage, Transaction};

pub(super) async fn execute(req: &Request, read: bool) -> Result<Table> {
    let mode = if read { Mode::Read } else { Mode::Write };
    transact(req, mode, async |tx| {
        fetch(tx, &req.text, &req.budget).await
    })
    .await
}

pub(super) enum Mode {
    Read,
    Write,
    // Imports qualify their target and preserve role-level defaults for triggers.
    Import,
    Catalog,
}

/// All statements of a catalog scan share the snapshot and cancellation
/// token. Only the single-statement entry point accepts user-supplied SQL.
pub(super) async fn transact<T>(
    req: &Request,
    mode: Mode,
    operation: impl AsyncFnOnce(&Transaction<'_>) -> Result<T>,
) -> Result<T> {
    req.budget.check()?;
    let mut db = tokio::select! {
        _=req.budget.cancel.cancelled()=>anyhow::bail!("Query cancelled"),
        _=tokio::time::sleep(req.budget.remaining())=>anyhow::bail!("Query timed out"),
        result=connect(&req.endpoint,&req.login)=>result?
    };
    let cancel = db.cancel_token();
    let deadline = tokio::time::sleep(req.budget.remaining());
    tokio::select! {
        result=query(&mut db,req,mode,operation)=>return result,
        _=req.budget.cancel.cancelled()=>(),
        _=deadline=>(),
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        if req.endpoint.tls {
            cancel.cancel_query(tls_connector()?).await?;
        } else {
            cancel.cancel_query(NoTls).await?;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await;
    if req.budget.cancel.is_cancelled() {
        anyhow::bail!("Query cancelled")
    }
    anyhow::bail!("Query timed out")
}

async fn query<T>(
    db: &mut Client,
    req: &Request,
    mode: Mode,
    operation: impl AsyncFnOnce(&Transaction<'_>) -> Result<T>,
) -> Result<T> {
    let read = matches!(mode, Mode::Read | Mode::Catalog);
    let mut builder = db.build_transaction().read_only(read);
    if matches!(mode, Mode::Catalog) {
        builder = builder.isolation_level(IsolationLevel::RepeatableRead);
    }
    let txn = builder.start().await?;
    let ms = req.budget.remaining().as_millis().clamp(1, 3_600_000);
    txn.batch_execute(&format!("SET LOCAL statement_timeout = {ms}"))
        .await?;
    if !req.schema.is_empty() && !matches!(mode, Mode::Import) {
        let set = "SELECT set_config('search_path',quote_ident($1),true)";
        txn.query_one(set, &[&req.schema]).await?;
    }
    let value = operation(&txn).await?;
    req.budget.check()?;
    if read {
        txn.rollback().await?
    } else {
        txn.commit().await?
    }
    Ok(value)
}

pub(super) async fn fetch(txn: &Transaction<'_>, sql: &str, budget: &Budget) -> Result<Table> {
    budget.check()?;
    // The server's Parse step enforces one statement and supplies column OIDs.
    // Text protocol then preserves arbitrary SQL types and precise numerics.
    let stmt = txn.prepare(sql).await?;
    let columns = stmt
        .columns()
        .iter()
        .map(|c| Column::new(c.name(), c.type_().name()))
        .collect();
    let mut table = Table::new(columns)?;
    let rows = txn.client().simple_query_raw(sql).await?;
    tokio::pin!(rows);
    while let Some(message) = rows.try_next().await? {
        budget.check()?;
        match message {
            SimpleQueryMessage::Row(row) => {
                let mut cells = Vec::with_capacity(table.columns.len());
                for (i, c) in table.columns.iter().enumerate() {
                    let value = row.try_get(i)?.map(|s| match (c.type_name.as_str(), s) {
                        ("bool", "t") => "true".into(),
                        ("bool", "f") => "false".into(),
                        _ => s.to_owned(),
                    });
                    cells.push(value);
                }
                table.push(cells)?;
            }
            SimpleQueryMessage::CommandComplete(n) if table.columns.is_empty() => {
                table.affected = Some(n)
            }
            _ => {}
        }
    }
    budget.check()?;
    Ok(table)
}
