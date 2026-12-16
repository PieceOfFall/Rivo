//! The thin driver implements Oracle Net directly. The driver is synchronous,
//! so run each operation off the async executor with a finite call timeout.
use anyhow::{Result, ensure};
use oracledb::{Config, Connection};
use rivo_db_core::{Endpoint, Login};
use std::time::Duration;

pub(super) fn connect(e: &Endpoint, l: &Login, deadline: Duration) -> Result<Connection> {
    ensure!(
        !l.user().is_empty(),
        "Oracle authentication requires a configured username"
    );
    let service = if e.sid {
        format!(
            "(DESCRIPTION=(ADDRESS=(PROTOCOL=TCP)(HOST={})(PORT={}))(CONNECT_DATA=(SID={})))",
            e.host, e.port, e.database
        )
    } else {
        format!("{}/{}", e.server(), e.database)
    };
    let config = Config::default()
        .set_credentials(l.user(), l.password())
        .set_transport_connect_timeout(Some(deadline.min(Duration::from_secs(8))))
        .set_connect_string(&service)?;
    let conn = oracledb::connect(config)?;
    conn.set_call_timeout(Some(deadline))?;
    Ok(conn)
}

pub(super) async fn version(e: &Endpoint, l: &Login) -> Result<String> {
    let (e, l) = (e.clone(), l.clone());
    tokio::task::spawn_blocking(move || {
        let db = connect(&e, &l, Duration::from_secs(8))?;
        Ok(db.version()?.to_string())
    })
    .await?
}

use oracledb::{OracleTimestamp, Row};
use rivo_db_core::{Column, Request, Table, identifier};

pub(super) async fn execute(req: Request, read: bool) -> Result<Table> {
    let budget = req.budget.clone();
    let query = async move {
        // Oracle can reject a READ ONLY snapshot shortly after DDL with
        // ORA-01466. Only this code warrants a fresh snapshot. The caller's
        // cancellation and deadline cover both backoffs and every attempt.
        let req = std::sync::Arc::new(req);
        let mut backoffs = [Duration::from_secs(1), Duration::from_secs(2)].into_iter();
        loop {
            req.budget.check()?;
            let attempt = req.clone();
            let result = tokio::task::spawn_blocking(move || run(&attempt, read)).await?;
            let stale = read
                && result.as_ref().is_err_and(|err| {
                    err.downcast_ref::<oracledb::Error>()
                        .is_some_and(|db| db.db_error_code() == Some(1466))
                });
            if !stale {
                return result;
            }
            let Some(delay) = backoffs.next().filter(|d| *d < req.budget.remaining()) else {
                return result;
            };
            tokio::time::sleep(delay).await;
        }
    };
    tokio::select! {
        outcome=query=>outcome,
        _=budget.cancel.cancelled()=>anyhow::bail!("Query cancelled"),
        _=tokio::time::sleep(budget.remaining())=>anyhow::bail!("Query timed out"),
    }
}

fn run(req: &Request, read: bool) -> Result<Table> {
    req.budget.check()?;
    let db = connect(&req.endpoint, &req.login, req.budget.remaining())?;
    let sql = req.text.trim().trim_end_matches(';');
    if !req.schema.is_empty() {
        db.execute(
            &format!(
                "ALTER SESSION SET CURRENT_SCHEMA = {}",
                identifier(&req.schema, '"')?
            ),
            &[],
        )?;
    }
    req.budget.check()?;
    if read {
        db.execute("SET TRANSACTION READ ONLY", &[])?;
        let cursor = db.query(sql, &[])?;
        let mut table = Table::new(
            cursor
                .columns()
                .iter()
                .map(|c| Column::new(c.name(), c.data_type()))
                .collect(),
        )?;
        for row in cursor {
            req.budget.check()?;
            let row = row?;
            let cells = (0..table.columns.len())
                .map(|i| cell(&row, i))
                .collect::<Result<_>>()?;
            table.push(cells)?;
        }
        db.rollback()?;
        Ok(table)
    } else {
        let result = db.execute(sql, &[])?;
        req.budget.check()?;
        db.commit()?;
        Ok(Table::changed(result.rows_affected()))
    }
}

fn cell(row: &Row, i: usize) -> Result<Option<String>> {
    let ty = row.columns()[i].db_type();
    if ty.is_date_type() {
        return Ok(row
            .get::<Option<OracleTimestamp>>(i)?
            .map(|t| t.to_string()));
    }
    if ty.is_binary_type() {
        return Ok(row.get::<Option<Vec<u8>>>(i)?.map(|b| Table::text(&b)));
    }
    match ty.name() {
        "BOOLEAN" => Ok(row.get::<Option<bool>>(i)?.map(|v| v.to_string())),
        "BINARY_FLOAT" | "BINARY_DOUBLE" => Ok(row.get::<Option<f64>>(i)?.map(|v| v.to_string())),
        _ => Ok(row.get::<Option<String>>(i)?),
    }
}
