use super::{Batch, Outcome, Request, Result};
use crate::mysql::cancellable;
use anyhow::ensure;
use mysql_async::{Conn, Error, Params, Value, prelude::Queryable};

pub(super) async fn run(req: &Request, batch: Batch, sql: &str) -> Result<Outcome> {
    cancellable(req, async |db| {
        prepare(db, req, &batch).await?;
        let result = write_rows(db, req, batch, sql).await;
        match result {
            Ok(out) => {
                req.budget.check()?;
                db.query_drop("COMMIT").await?;
                Ok(out)
            }
            Err(err) => {
                let _ = db.query_drop("ROLLBACK").await;
                Err(err)
            }
        }
    })
    .await
}

async fn prepare(db: &mut Conn, req: &Request, batch: &Batch) -> Result<()> {
    db.query_drop("SET SESSION sql_mode=CONCAT_WS(',',NULLIF(@@sql_mode,''),'STRICT_ALL_TABLES')")
        .await?;
    if batch.locked {
        // LOCK TABLES commits any existing transaction. Starting another
        // explicitly would discard the lock. InnoDB starts it on first DML.
        // The unpooled connection owns both the lock and foreign_key_checks.
        let wait = req.budget.remaining().as_secs().clamp(1, 3600);
        db.query_drop(format!("SET SESSION lock_wait_timeout={wait}"))
            .await?;
        db.query_drop("SET SESSION autocommit=0, SESSION foreign_key_checks=0")
            .await?;
        db.query_drop(format!("LOCK TABLES {} WRITE", batch.target(req)?))
            .await?;
    } else {
        db.query_drop("START TRANSACTION").await?;
    }
    // Recheck the engine with the target locked. A previous catalog
    // snapshot or a check before LOCK TABLES can describe a replaced table.
    let engine: Option<String> = db
        .exec_first(
            "SELECT engine FROM information_schema.tables WHERE table_schema=? AND table_name=?",
            (&req.schema, &batch.table),
        )
        .await?;
    ensure!(
        engine.as_deref() == Some("InnoDB"),
        "Import requires a transactional InnoDB table"
    );
    Ok(())
}

async fn write_rows(tx: &mut Conn, req: &Request, batch: Batch, sql: &str) -> Result<Outcome> {
    let stmt = tx.prep(sql).await?;
    let mut out = Outcome::default();
    for (i, row) in batch.rows.into_iter().enumerate() {
        req.budget.check()?;
        let values = Params::Positional(row.into_iter().map(Value::from).collect());
        match tx.exec_drop(&stmt, values).await {
            Ok(()) => out.inserted += 1,
            Err(Error::Server(e)) => {
                let reason = match e.code {
                    1062 => "Duplicate key",
                    1048 => "Null in a required column",
                    1451 | 1452 | 3819 => "Constraint violation",
                    1264 | 1265 | 1292 | 1366 | 1406 => "Data conversion failed",
                    _ => return Err(e.into()),
                };
                out.reject(i + batch.first_line, e.code, reason);
            }
            Err(e) => return Err(e.into()),
        }
    }
    req.budget.check()?;
    Ok(out)
}
