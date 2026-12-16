//! One prepared insert per destination, bound values only. The transaction
//! commits at the end, after recoverable row errors have been collected.
mod mysql;
mod oracle;
mod postgres;

use anyhow::{Context, Result, bail, ensure};
use rivo_db_core::{Dbms, MAX_COLUMNS, MAX_ROWS, Request, Row, identifier};

pub struct Batch {
    pub table: String,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
    pub first_line: usize,
    /// Explicit opt-in. Only dedicated sessions can own a bulk import lock.
    pub locked: bool,
}

#[derive(Default)]
pub struct Outcome {
    pub inserted: usize,
    pub failures: Vec<String>,
}

impl Outcome {
    // Never copy a driver's message into a file: it may contain row values.
    fn reject(&mut self, line: usize, code: impl std::fmt::Display, reason: &str) {
        self.failures.push(format!("{line}: {reason} ({code})"));
    }
}

impl Batch {
    fn target(&self, req: &Request) -> Result<String> {
        let quote = if req.endpoint.kind == Dbms::MySql {
            '\u{60}'
        } else {
            '"'
        };
        let schema = identifier(&req.schema, quote)?;
        let table = identifier(&self.table, quote)?;
        Ok(format!("{schema}.{table}"))
    }
    fn statement(&self, req: &Request) -> Result<String> {
        ensure!(!req.read_only, "This connection is read-only");
        ensure!(
            (1..=MAX_COLUMNS).contains(&self.columns.len())
                && self.rows.len() <= MAX_ROWS
                && self.rows.iter().all(|r| r.len() == self.columns.len()),
            "Invalid data grid"
        );
        let kind = req.endpoint.kind;
        let quote = if kind == Dbms::MySql { '\u{60}' } else { '"' };
        let target = self.target(req)?;
        let cols = self
            .columns
            .iter()
            .map(|s| identifier(s, quote))
            .collect::<Result<Vec<_>>>()?;
        let params = (1..=cols.len())
            .map(|n| match kind {
                Dbms::Postgres => format!("${n}"),
                Dbms::MySql => "?".to_string(),
                Dbms::Oracle => format!(":{n}"),
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();
        Ok(format!(
            "INSERT INTO {target} ({}) VALUES ({})",
            cols.join(","),
            params.join(",")
        ))
    }
}

pub async fn insert(req: Request, batch: Batch) -> Result<Outcome> {
    req.validate()?;
    ensure!(
        matches!(
            req.endpoint.kind,
            Dbms::Postgres | Dbms::MySql | Dbms::Oracle
        ),
        "Expected an SQL target"
    );
    let sql = batch.statement(&req)?;
    // PostgreSQL and MySQL own cancellation through the session, so a
    // deadline can interrupt a statement already running on the server.
    match req.endpoint.kind {
        Dbms::Postgres => return postgres::run(&req, batch, &sql).await,
        Dbms::MySql => return mysql::run(&req, batch, &sql).await,
        Dbms::Oracle => ensure!(
            !batch.locked,
            "Oracle cannot suspend constraints transactionally"
        ),
        _ => unreachable!(),
    }
    let budget = req.budget.clone();
    let run = async move {
        tokio::task::spawn_blocking(move || oracle::run(&req, batch, &sql))
            .await
            .context("Oracle worker failed")?
    };
    tokio::select! {
        result=run=>result,
        _=budget.cancel.cancelled()=>bail!("Import cancelled. Check the destination before retrying."),
        _=tokio::time::sleep(budget.remaining())=>bail!("Import timed out. Check the destination before retrying."),
    }
}
