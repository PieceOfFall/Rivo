use super::Statements;

pub(super) const SQL:Statements=Statements{
    schemas:"SELECT current_database(), nspname FROM pg_namespace
             WHERE has_schema_privilege(oid,'USAGE') AND nspname NOT LIKE 'pg_temp_%'
               AND nspname NOT LIKE 'pg_toast%' ORDER BY nspname",
    objects:"SELECT c.relname, CASE c.relkind
                WHEN 'v' THEN 'view' WHEN 'm' THEN 'materialized-view'
                WHEN 'f' THEN 'foreign-table' WHEN 'S' THEN 'sequence'
                WHEN 'i' THEN 'index' WHEN 'I' THEN 'index' ELSE 'table' END,
                obj_description(c.oid,'pg_class')
             FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
             WHERE n.nspname=current_schema() AND c.relkind IN ('r','p','v','m','f','S','i','I')
             UNION ALL
             SELECT p.proname, 'routine', pg_get_function_identity_arguments(p.oid)
             FROM pg_proc p JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname=current_schema()
             UNION ALL
             SELECT trigger_name, 'trigger', event_object_table FROM information_schema.triggers
             WHERE trigger_schema=current_schema()",
    columns:"SELECT c.relname,a.attname,format_type(a.atttypid,a.atttypmod),
                CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END,
                pg_get_expr(d.adbin,d.adrelid),
                CASE WHEN a.attgenerated <> '' OR a.attidentity <> '' THEN 'YES' ELSE 'NO' END
             FROM pg_attribute a JOIN pg_class c ON c.oid=a.attrelid
             JOIN pg_namespace n ON n.oid=c.relnamespace
             LEFT JOIN pg_attrdef d ON d.adrelid=c.oid AND d.adnum=a.attnum
             WHERE n.nspname=current_schema() AND a.attnum>0 AND NOT a.attisdropped
               AND c.relkind IN ('r','p','v','m','f') ORDER BY c.relname, a.attnum",
    constraints:"SELECT c.relname, k.conname || ' ' || pg_get_constraintdef(k.oid)
             FROM pg_constraint k JOIN pg_class c ON c.oid=k.conrelid
             JOIN pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname=current_schema() ORDER BY k.conname",
    indexes:"SELECT tablename, indexdef FROM pg_indexes WHERE schemaname=current_schema() ORDER BY indexname",
};

use super::{MissingField, Request, Result, Schema, assemble};
use crate::postgres::{Mode, fetch, transact};

/// Catalog functions such as pg_get_indexdef consult the live relation
/// cache even in a repeatable-read transaction. A concurrent DROP can
/// therefore return NULL or an obsolete OID error. Discard the entire
/// scan, never just a row. Retry only these fixed read-only statements.
pub(super) async fn discover(req: &Request) -> Result<Schema> {
    let mut scan = req.clone();
    scan.text = SQL.objects.into();
    scan.read_only = true;
    scan.validate()?;
    // A migration may replace several objects back-to-back. Each retry
    // uses a fresh read-only transaction and the original request deadline.
    // Five waits cost at most 155 ms in total, excluding the scans.
    let mut delays = [5, 10, 20, 40, 80].into_iter();
    loop {
        let error = match snapshot(&scan).await {
            Err(error) if changed(&error) => error,
            result => return result,
        };
        let Some(ms) = delays.next() else {
            return Err(error);
        };
        scan.budget.check()?;
        let wait = std::time::Duration::from_millis(ms).min(scan.budget.remaining());
        tokio::select! {
            _=scan.budget.cancel.cancelled()=>scan.budget.check()?,
            _=tokio::time::sleep(wait)=>{}
        }
    }
}

fn changed(error: &anyhow::Error) -> bool {
    if error.is::<MissingField>() {
        return true;
    }
    let Some(db) = error
        .downcast_ref::<tokio_postgres::Error>()
        .and_then(tokio_postgres::Error::as_db_error)
    else {
        return false;
    };
    match db.code().code() {
        "42P01" | "42704" | "40001" => true,
        "XX000" => {
            db.routine() == Some("relation_open")
                || db
                    .message()
                    .starts_with("could not open relation with OID ")
                || db.message().starts_with("cache lookup failed for ")
        }
        _ => false,
    }
}

async fn snapshot(req: &Request) -> Result<Schema> {
    transact(req, Mode::Catalog, async |txn| {
        assemble(&SQL, |stmt| fetch(txn, stmt, &req.budget)).await
    })
    .await
}
