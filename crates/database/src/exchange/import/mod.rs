//! Import already inspected results. Check the destination and the whole
//! mapping before opening a writer. References to file ids never reopen files.
mod conversion;
mod mapping;

use crate::{
    Database, Dbms, Scope, queries,
    results::{Origin, ResultSet},
};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::Budget;
use rivo_db_sql::import::{self, Outcome};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Import {
    result_set_id: String,
    target: Target,
    column_mappings: Vec<Mapping>,
    #[serde(default)]
    excluded_source_columns: Vec<String>,
    #[serde(default)]
    options: Options,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    connection_id: String,
    database_name: String,
    schema_name: String,
    table_name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mapping {
    source_column: Option<String>,
    target_column: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    insert_inconvertible_as_null: bool,
    disable_constraints_and_lock_table: bool,
}

impl Database {
    pub async fn import(&self, args: Import, write: bool, budget: &Budget) -> Result<Value> {
        ensure!(write, "Import requires --allow-database-write");
        let t = &args.target;
        let conn = self.catalog.resolve(&t.connection_id, true)?;
        ensure!(!conn.read_only, "This connection is read-only");
        let locked = args.options.disable_constraints_and_lock_table;
        ensure!(
            !locked || matches!(conn.endpoint.kind, Dbms::Postgres | Dbms::MySql),
            "This database cannot temporarily suspend foreign key checks under a transaction-scoped lock"
        );
        ensure!(
            matches!(
                conn.endpoint.kind,
                Dbms::Postgres | Dbms::MySql | Dbms::Oracle
            ),
            "Import requires an SQL destination"
        );
        let scope = Scope {
            connection_id: t.connection_id.clone(),
            database_name: t.database_name.clone(),
            schema_name: t.schema_name.clone(),
        };
        let schema = self
            .metadata
            .get(&conn, &scope.namespace())
            .context("Call introspect_schema on the target first")?;
        let object = schema
            .objects
            .iter()
            .find(|o| o.kind == "table" && o.name == t.table_name)
            .context("Target table was not found in the introspected schema")?;
        let set = self.results.get(&args.result_set_id)?;
        ensure!(
            set.table.read_only,
            "Expected a file inspection or read-only query"
        );
        if let Origin::File(info) = &set.origin {
            ensure!(
                info.skipped_records == 0,
                "{} row(s) had a different column count and were omitted from the preview. Correct the input or review the complete data in enhanced mode before importing.",
                info.skipped_records
            );
        }
        let mut warnings = Vec::new();
        let mut columns = set.table.columns.clone();
        rivo_data::input::repair(&mut columns, &mut warnings);
        let plan = mapping::Plan::new(&args, &columns, object, conn.endpoint.kind)?;
        let _permit = tokio::select! {
            p=self.permits.acquire()=>p?,
            _=budget.cancel.cancelled()=>bail!("Import cancelled"),
            _=tokio::time::sleep(budget.remaining())=>bail!("Import timed out"),
        };
        let batch = match &set.origin {
            Origin::File(info) => {
                warnings.extend(info.warnings.iter().cloned());
                plan.batch(
                    &set.table,
                    1 + usize::from(info.first_row_is_header),
                    budget,
                )?
            }
            Origin::Query { query, revision } => {
                let source = self.catalog.resolve(&query.connection_id, false)?;
                ensure!(
                    &source.revision == revision,
                    "The source connection changed. Run and inspect the query again"
                );
                let req = query.request(&source, budget.clone())?;
                let data = queries::driver(req)
                    .await
                    .map_err(|e| anyhow::anyhow!("{}", source.login.redact(&format!("{e:#}"))))?;
                check_columns(&set, &data)?;
                plan.batch(&data, 1, budget)?
            }
            _ => bail!("Expected a file inspection or a single-connection read-only query"),
        };
        budget.check()?;
        let current = self.catalog.resolve(&t.connection_id, true)?;
        ensure!(
            current.revision == conn.revision && !current.read_only,
            "Target connection changed"
        );
        let req = scope
            .query("import".into())
            .request(&current, budget.clone())?;
        if locked {
            warnings.push("Foreign key checks were suspended for this import. Existing rows are not revalidated automatically. Check referential integrity before using the data.".into());
        }
        let out = import::insert(req, batch)
            .await
            .map_err(|e| anyhow::anyhow!("{}", current.login.redact(&format!("{e:#}"))))?;
        Ok(self.import_report(&object.name, plan.report, out, warnings, budget))
    }

    fn import_report(
        &self,
        table: &str,
        mapping: Vec<Value>,
        out: Outcome,
        mut warnings: Vec<String>,
        budget: &Budget,
    ) -> Value {
        let mut extra = None;
        if !out.failures.is_empty() {
            let data = out.failures.join("\n");
            match self
                .project
                .create_export("rivo_import_errors", "txt", data.as_bytes(), budget)
            {
                Ok(path) => extra = Some(path),
                Err(_) => warnings.push(
                    "Could not save the error file. Do not repeat a committed import.".to_owned(),
                ),
            }
        }
        let mut report = json!({"targetTable":table,"mapping":mapping,"rowsInserted":out.inserted,
            "rowsFailed":out.failures.len(),"errorSampleMessages":out.failures.iter().take(20).collect::<Vec<_>>(),
            "warnings":warnings});
        if let Some(path) = extra {
            report["errorFilePath"] = json!(path);
        }
        report
    }
}

fn check_columns(previous: &ResultSet, next: &rivo_db_core::Table) -> Result<()> {
    ensure!(
        next.read_only
            && previous
                .table
                .columns
                .iter()
                .map(|c| (&c.name, &c.type_name))
                .eq(next.columns.iter().map(|c| (&c.name, &c.type_name))),
        "Query columns changed. Inspect the result again"
    );
    Ok(())
}
