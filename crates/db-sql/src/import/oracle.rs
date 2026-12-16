use super::{Batch, Outcome, Request, Result};
use crate::oracle::connect;
use oracledb::ToDbValue;

pub(super) fn run(req: &Request, batch: Batch, sql: &str) -> Result<Outcome> {
    req.budget.check()?;
    let db = connect(&req.endpoint, &req.login, req.budget.remaining())?;
    db.execute("ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY-MM-DD'", &[])?;
    db.execute("ALTER SESSION SET NLS_NUMERIC_CHARACTERS = '.,'", &[])?;
    let mut out = Outcome::default();
    for (i, row) in batch.rows.iter().enumerate() {
        req.budget.check()?;
        let params = row.iter().map(|v| v as &dyn ToDbValue).collect::<Vec<_>>();
        match db.execute(sql, &params) {
            Ok(r) if r.rows_affected() == 1 => out.inserted += 1,
            Ok(_) => out.reject(i + batch.first_line, "trigger", "No row inserted"),
            Err(e) => {
                let Some(code) = e.db_error_code() else {
                    return Err(e.into());
                };
                let reason = match code {
                    1 => "Duplicate key",
                    1400 => "Null in a required column",
                    2290..=2292 => "Constraint violation",
                    1438 | 1722 | 1800..=1899 | 12899 => "Data conversion failed",
                    _ => return Err(e.into()),
                };
                out.reject(i + batch.first_line, format!("ORA-{code:05}"), reason);
            }
        }
    }
    req.budget.check()?;
    db.commit()?;
    Ok(out)
}
