use super::{Batch, Outcome, Request, Result};
use crate::postgres::{Mode, transact};
use bytes::BytesMut;
use rivo_db_core::identifier;
use tokio_postgres::Transaction;
use tokio_postgres::types::{Format, IsNull, ToSql, Type, to_sql_checked};

/// PostgreSQL assigns the column type to each placeholder. Send UTF-8 in
/// text format so that the server applies its own type's input function.
#[derive(Debug)]
struct Text<'a>(Option<&'a str>);
impl ToSql for Text<'_> {
    fn to_sql(
        &self,
        _: &Type,
        out: &mut BytesMut,
    ) -> std::result::Result<IsNull, Box<dyn std::error::Error + Send + Sync>> {
        if let Some(value) = self.0 {
            out.extend_from_slice(value.as_bytes());
            Ok(IsNull::No)
        } else {
            Ok(IsNull::Yes)
        }
    }
    fn accepts(_: &Type) -> bool {
        true
    }
    fn encode_format(&self, _: &Type) -> Format {
        Format::Text
    }
    to_sql_checked!();
}

pub(super) async fn run(req: &Request, batch: Batch, sql: &str) -> Result<Outcome> {
    transact(req, Mode::Import, async |tx| {
        if batch.locked {
            let target = batch.target(req)?;
            let triggers = suspend_foreign_keys(tx, &target, req).await?;
            let result = write_rows(tx, req, &batch, sql).await?;
            for (trigger, mode) in triggers {
                req.budget.check()?;
                tx.batch_execute(&format!(
                    "ALTER TABLE ONLY {target} ENABLE {mode}TRIGGER {trigger}"
                ))
                .await?;
            }
            Ok(result)
        } else {
            write_rows(tx, req, &batch, sql).await
        }
    })
    .await
}

// Keep every change inside one transaction. The exclusive lock makes
// trigger state unobservable until it has been restored. Never change
// non-constraint triggers, disabled triggers or other tables' settings.
async fn suspend_foreign_keys(
    tx: &Transaction<'_>,
    target: &str,
    req: &Request,
) -> Result<Vec<(String, &'static str)>> {
    tx.batch_execute(&format!(
        "LOCK TABLE ONLY {target} IN ACCESS EXCLUSIVE MODE"
    ))
    .await?;
    let ordinary: bool = tx
        .query_one(
            "SELECT relkind='r' FROM pg_catalog.pg_class WHERE oid=pg_catalog.to_regclass($1)",
            &[&target],
        )
        .await?
        .try_get(0)?;
    anyhow::ensure!(
        ordinary,
        "Locked PostgreSQL import requires a regular table"
    );
    let triggers = tx
        .query(
            "SELECT t.tgname, t.tgenabled::text FROM pg_catalog.pg_trigger t
         JOIN pg_catalog.pg_constraint c ON c.oid=t.tgconstraint
         WHERE t.tgrelid=pg_catalog.to_regclass($1) AND c.contype='f'
           AND (t.tgtype & 4)<>0 AND t.tgenabled IN ('O','A') ORDER BY t.oid LIMIT 1025",
            &[&target],
        )
        .await?;
    anyhow::ensure!(
        triggers.len() <= 1024,
        "Too many foreign key triggers for a locked import"
    );
    let mut restore = Vec::with_capacity(triggers.len());
    for t in triggers {
        req.budget.check()?;
        let trigger = identifier(t.try_get(0)?, '"')?;
        let mode = if t.try_get::<_, &str>(1)? == "A" {
            "ALWAYS "
        } else {
            ""
        };
        tx.batch_execute(&format!(
            "ALTER TABLE ONLY {target} DISABLE TRIGGER {trigger}"
        ))
        .await?;
        restore.push((trigger, mode));
    }
    Ok(restore)
}

async fn write_rows(
    tx: &Transaction<'_>,
    req: &Request,
    batch: &Batch,
    sql: &str,
) -> Result<Outcome> {
    let stmt = tx.prepare(sql).await?;
    let mut out = Outcome::default();
    for (i, row) in batch.rows.iter().enumerate() {
        req.budget.check()?;
        let line = i + batch.first_line;
        let values = row.iter().map(|v| Text(v.as_deref())).collect::<Vec<_>>();
        tx.batch_execute("SAVEPOINT rivo_row").await?;
        match tx.execute_raw(&stmt, values.iter()).await {
            Ok(1) => out.inserted += 1,
            Ok(_) => out.reject(line, "trigger", "No row inserted"),
            Err(e) => {
                let Some(code) = e.code() else {
                    return Err(e.into());
                };
                let reason = match code.code() {
                    "23505" => "Duplicate key",
                    "23502" => "Null in a required column",
                    "23503" => "Foreign key violation",
                    s if s.starts_with("22") => "Data conversion failed",
                    s if s.starts_with("23") => "Constraint violation",
                    _ => return Err(e.into()),
                };
                tx.batch_execute("ROLLBACK TO SAVEPOINT rivo_row").await?;
                out.reject(line, code.code(), reason);
            }
        }
        tx.batch_execute("RELEASE SAVEPOINT rivo_row").await?;
    }
    req.budget.check()?;
    Ok(out)
}
